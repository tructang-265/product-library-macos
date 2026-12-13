//! Rút mục lục (tên các mục) từ văn bản tài liệu để gợi ý "Mục BRD" và nhóm đoạn trích theo mục.
//! Nhận dòng Markdown / kiểu Heading của Word (đã thành `#`), và dòng đánh số: "1. Tên", "2.1 Tên", "I. Tên".
//! Không gọi AI; khi quy tắc không ra mục nào thì app gọi `ai::section_titles`.
use crate::model::Project;
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

/// Một dòng tiêu đề: tên đã bỏ `#` và số thứ tự, cấp (1 = lớn nhất), số dòng trong văn bản.
#[derive(Debug, PartialEq, Clone)]
pub struct Heading { pub title: String, pub level: usize, pub line: usize }

/// Số mục tối đa gợi ý, và độ dài tối đa của tên mục.
pub const MAX_SECTIONS: usize = 30;
const MAX_TITLE: usize = 80;
const MAX_WORDS: usize = 12;

static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,2}(?:\.\d{1,2})*)[.)]?\s+(.+)$").unwrap());
static ROMAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[IVX]{1,4}[.)]\s+(.+)$").unwrap());
/// Dòng trong mục lục: tên, dấu chấm dẫn hoặc tab, số trang.
static CONTENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\.{3,}|\t)\s*\d+\s*$").unwrap());

fn clean(title: &str) -> Option<String> {
    let t = title.trim().trim_end_matches('#').trim().trim_end_matches(':').trim();
    let ok = !t.is_empty() && t.chars().count() <= MAX_TITLE && t.split_whitespace().count() <= MAX_WORDS
        && !t.ends_with(['.', ',', ';']);
    ok.then(|| t.to_string())
}

/// Tiêu đề của một dòng, hoặc None nếu dòng là câu thường, dòng trong mục lục hay trống.
fn parse(line: &str) -> Option<(usize, String)> {
    let line = line.trim();
    if line.is_empty() || CONTENTS.is_match(line) { return None; }
    if let Some(rest) = line.strip_prefix('#') {
        let more = rest.chars().take_while(|c| *c == '#').count();
        let text = rest[more..].strip_prefix(' ')?;
        // Tên mục có số thứ tự ("# 1. Mục tiêu") thì bỏ số.
        let text = NUMBERED.captures(text.trim()).map_or(text, |c| c.get(2).map_or(text, |m| m.as_str()));
        return clean(text).map(|t| (more + 1, t));
    }
    if let Some(c) = NUMBERED.captures(line) {
        let title = c.get(2)?.as_str();
        // Tiêu đề bắt đầu bằng chữ hoa; "3 điểm chính" hay "2026 tăng 5%" là câu thường.
        if !title.chars().next()?.is_uppercase() { return None; }
        return clean(title).map(|t| (c[1].split('.').count(), t));
    }
    let c = ROMAN.captures(line)?;
    let title = c.get(1)?.as_str();
    if !title.chars().next()?.is_uppercase() { return None; }
    clean(title).map(|t| (1, t))
}

/// Các dòng tiêu đề ở cấp được chọn làm "mục": cấp nhỏ nhất, trừ khi cấp đó chỉ có đúng một dòng (tên tài liệu)
/// và còn cấp sâu hơn, thì lấy cấp sâu hơn kế tiếp. Có thể trùng tên (mục lục đầu tài liệu rồi nội dung).
pub fn detect(text: &str) -> Vec<Heading> {
    let all: Vec<Heading> = text.lines().enumerate().filter_map(|(line, l)| parse(l).map(|(level, title)| Heading { title, level, line })).collect();
    let mut levels: Vec<usize> = all.iter().map(|h| h.level).collect();
    levels.sort_unstable();
    levels.dedup();
    let Some(&top) = levels.first() else { return vec![] };
    let chosen = if all.iter().filter(|h| h.level == top).count() == 1 { levels.get(1).copied().unwrap_or(top) } else { top };
    all.into_iter().filter(|h| h.level == chosen).collect()
}

/// Tên mục theo thứ tự xuất hiện, bỏ tên trùng (không phân biệt hoa thường), tối đa `MAX_SECTIONS`.
pub fn titles(headings: &[Heading]) -> Vec<String> {
    let mut seen = HashSet::new();
    headings.iter().filter(|h| seen.insert(h.title.to_lowercase())).map(|h| h.title.clone()).take(MAX_SECTIONS).collect()
}

/// Mục chứa dòng `line`: tiêu đề gần nhất phía trên.
pub fn section_at(headings: &[Heading], line: usize) -> Option<&str> {
    headings.iter().rev().find(|h| h.line <= line).map(|h| h.title.as_str())
}

/// Danh sách mục để điền vào hộp "Mục BRD": các mục gợi ý theo thứ tự tài liệu, giữ thêm (ở cuối) mọi mục hiện có
/// còn chứa REQ, vì mục còn REQ không xoá được. Mục hiện có mà trống và không có trong gợi ý thì bỏ.
// shortcut: REQ chưa có placement rơi về mục đầu của Project; hiếm vì duyệt đề xuất luôn ghi placement. Nếu gặp, mục đầu đổi sẽ kéo REQ đó theo.
pub fn merge(suggested: &[String], project: &Project) -> Vec<String> {
    let mut out = suggested.to_vec();
    let have: HashSet<String> = out.iter().map(|s| s.to_lowercase()).collect();
    for section in &project.sections {
        let used = project.requirements.keys().any(|code| &project.section_of(code) == section);
        if used && !have.contains(&section.to_lowercase()) { out.push(section.clone()); }
    }
    if out.is_empty() { project.sections.clone() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn names(text: &str) -> Vec<String> { titles(&detect(text)) }

    #[test]
    fn markdown_va_word_lay_cap_nho_nhat_hoac_cap_sau_ten_tai_lieu() {
        assert_eq!(names("# 1. Mục tiêu\nNội dung\n# 2. Phạm vi\nNội dung\n## 2.1 Chi tiết"), ["Mục tiêu", "Phạm vi"]);
        // Một tiêu đề cấp 1 duy nhất là tên tài liệu: mục là cấp 2.
        assert_eq!(names("# BRD Tất toán\n## Mục tiêu\n## Phạm vi\n### Ghi chú"), ["Mục tiêu", "Phạm vi"]);
    }

    #[test]
    fn dong_danh_so_va_so_la_ma() {
        assert_eq!(names("1. Mục tiêu\nMô tả mục tiêu.\n1.1 Bối cảnh\n2. Phạm vi\n3. Yêu cầu chức năng:\n"), ["Mục tiêu", "Phạm vi", "Yêu cầu chức năng"]);
        assert_eq!(names("I. Tổng quan\nII. Yêu cầu\nIII. Ràng buộc"), ["Tổng quan", "Yêu cầu", "Ràng buộc"]);
    }

    #[test]
    fn bo_cau_thuong_dong_muc_luc_va_ten_trung() {
        // Câu có số đầu dòng, câu dài, chữ thường, và mục lục có dấu chấm dẫn + số trang đều không phải mục.
        let text = "1. Mục tiêu .......... 3\n2. Phạm vi .......... 4\n\n3 điểm chính của dự án\n2026 tăng trưởng mạnh\n\
                    1. Mục tiêu\nNội dung\n2. Phạm vi\n3. Khách hàng được hoàn tiền trong vòng 14 ngày kể từ ngày giao dịch thành công và đã đối soát\n";
        assert_eq!(names(text), ["Mục tiêu", "Phạm vi"]);
        assert!(names("Không có mục nào ở đây.\nChỉ là văn bản thường.").is_empty());
    }

    #[test]
    fn mot_muc_xuat_hien_hai_lan_van_nhom_dung_doan() {
        let hs = detect("1. Mục tiêu\nA\n2. Phạm vi\nB\n1. Mục tiêu\nC");
        assert_eq!(titles(&hs), ["Mục tiêu", "Phạm vi"]);
        assert_eq!(section_at(&hs, 1), Some("Mục tiêu"));
        assert_eq!(section_at(&hs, 3), Some("Phạm vi"));
        assert_eq!(section_at(&hs, 5), Some("Mục tiêu"));
        assert_eq!(section_at(&hs, 0), Some("Mục tiêu"));
    }

    #[test]
    fn gop_giu_muc_con_req_va_bo_muc_trong() {
        let mut p = Project::new(Uuid::new_v4(), "P");
        p.sections = vec!["Mục tiêu".into(), "Quy tắc".into(), "Cũ trống".into()];
        p.requirements.insert("REQ-001".into(), "x".into());
        p.placement.insert("REQ-001".into(), "Quy tắc".into());
        // "Quy tắc" còn REQ nên được giữ ở cuối; "Cũ trống" bị bỏ; "mục tiêu" khớp không phân biệt hoa thường.
        assert_eq!(merge(&["mục tiêu".into(), "Phạm vi".into()], &p), ["mục tiêu", "Phạm vi", "Quy tắc"]);
        assert_eq!(merge(&[], &p), ["Quy tắc"]);
    }
}
