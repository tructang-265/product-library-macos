//! So hai tài liệu theo đoạn: chia đoạn, xếp đoạn khớp từ khoá, đánh dấu đoạn Mới / Đã đổi so với bản cũ, gợi ý bản cũ.
//! Chuyển nguyên từ ui/app.js (0.8.9) để giao diện không cần giữ văn bản của tài liệu nào; kết quả phải giống bản JS cũ.
use crate::headings;
use crate::model::{fold, Document};
use serde::Serialize;
use std::collections::HashSet;

/// Đoạn ngắn hơn ngưỡng này (ký tự) bị bỏ.
const MIN_LEN: usize = 15;
/// Số tài liệu ứng viên tối đa khi tự chọn bản cũ.
pub const BASE_CANDIDATES: usize = 40;
/// Đoạn giống bản cũ từ mức này (cùng bộ số) là không đổi; dưới `NEW` là đoạn mới.
const SAME: f64 = 0.9;
const NEW: f64 = 0.35;
/// Số đoạn tối đa trả về khi có / không có bản cũ.
const LIMIT_WITH_BASE: usize = 60;
const LIMIT_PLAIN: usize = 20;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub n: usize,
    pub text: String,
    pub score: usize,
    /// "new" hoặc "edit"; không có nghĩa là đoạn không đổi (hoặc chưa so với bản cũ).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<&'static str>,
    /// Đoạn gần nhất của bản cũ, chỉ có khi `change` là "edit".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    /// Mục của tài liệu chứa đoạn này (theo tiêu đề), nếu nhận được.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    /// Id bản cũ đang dùng, "" khi không so.
    pub base: String,
    /// Số đoạn khác bản cũ, trước khi lọc "chỉ hiện đoạn thay đổi".
    pub changed: usize,
    pub passages: Vec<Passage>,
}

/// Bản cũ để so: để module tự chọn trong danh sách, không so, hoặc một tài liệu cụ thể.
pub enum Base<'a> { Auto(&'a [Document]), None, Doc(&'a Document) }

/// Đặt xuống dòng sau chỗ hết câu: ký tự không phải số / khoảng trắng + . ! ? rồi khoảng trắng và chữ hoa.
fn break_sentences(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut broken = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        broken.push(c);
        i += 1;
        if matches!(c, '.' | '!' | '?') && i >= 2 && !chars[i - 2].is_ascii_digit() && !chars[i - 2].is_whitespace() {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() { j += 1; }
            if j > i && j < chars.len() && chars[j].is_uppercase() { broken.push('\n'); i = j; }
        }
    }
    broken
}

/// Tách tài liệu thành đoạn (dòng hoặc câu), bỏ đoạn ngắn và đoạn trùng; mỗi đoạn kèm mục (tiêu đề gần nhất phía trên) nếu nhận được.
fn split_sections(d: &Document) -> Vec<(String, Option<String>)> {
    let text = format!("{}\n{}", d.notes, d.indexed_text);
    let heads = headings::detect(&text);
    // Dòng tiêu đề mục là nhãn, không phải nội dung để trích.
    let labels: HashSet<usize> = heads.iter().map(|h| h.line).collect();
    let mut seen = HashSet::new();
    let mut out = vec![];
    for (n, line) in text.lines().enumerate() {
        if labels.contains(&n) { continue; }
        // Dòng tiêu đề Markdown / Word ("## Tên"): bỏ dấu # để đoạn đọc như chữ thường.
        let line = line.trim_start();
        let hashes = line.chars().take_while(|c| *c == '#').count();
        let line = if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') { line[hashes..].trim_start() } else { line };
        let section = headings::section_at(&heads, n);
        for piece in break_sentences(line).split('\n').map(str::trim) {
            if piece.chars().count() >= MIN_LEN && seen.insert(piece.to_string()) { out.push((piece.to_string(), section.map(String::from))); }
        }
    }
    out
}

fn split(d: &Document) -> Vec<String> { split_sections(d).into_iter().map(|p| p.0).collect() }

fn tokens(s: &str) -> HashSet<String> {
    fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    let n = a.iter().filter(|x| b.contains(*x)).count();
    n as f64 / ((a.len() + b.len() - n).max(1)) as f64
}

/// Bộ số trong đoạn (đã sắp xếp), để "6 kỳ" và "12 kỳ" không bị coi là giống nhau.
fn numbers(t: &HashSet<String>) -> String {
    let mut nums: Vec<&str> = t.iter().map(String::as_str).filter(|w| w.chars().all(|c| c.is_ascii_digit())).collect();
    nums.sort_unstable();
    nums.join(",")
}

/// Bản cũ gợi ý: tài liệu có nhiều đoạn giống tài liệu nguồn nhất (ít nhất 30%), None nếu không có.
fn pick_base<'a>(source: &Document, candidates: &'a [Document]) -> Option<&'a Document> {
    let mine: Vec<_> = split(source).iter().map(|p| tokens(p)).collect();
    let (mut best, mut most) = (None, 0);
    for c in candidates.iter().take(BASE_CANDIDATES) {
        let old: Vec<_> = split(c).iter().map(|p| tokens(p)).collect();
        let n = mine.iter().filter(|t| old.iter().any(|o| jaccard(t, o) >= SAME)).count();
        if n > most { most = n; best = Some(c); }
    }
    if most as f64 >= (mine.len() as f64 * 0.3).max(1.0) { best } else { None }
}

/// Đoạn không có đoạn nào bên bản cũ giống ≥ 90% (cùng bộ số) là "new" hoặc "edit".
// shortcut: so trùng từ từng đoạn, không nhận đoạn bị chuyển chỗ hay tách đôi; dùng AI nếu cần chính xác hơn.
fn mark(list: &mut [Passage], base: &Document) {
    let old: Vec<(String, HashSet<String>, String)> = split(base).into_iter().map(|text| { let t = tokens(&text); let nums = numbers(&t); (text, t, nums) }).collect();
    for p in list {
        let t = tokens(&p.text);
        let (mut best, mut top) = (None, 0.0);
        for o in &old {
            let s = jaccard(&t, &o.1);
            if s > top { top = s; best = Some(o); }
        }
        if best.is_some_and(|b| top >= SAME && b.2 == numbers(&t)) { continue; }
        p.change = Some(if top < NEW { "new" } else { "edit" });
        p.old = best.filter(|_| top >= NEW).map(|b| b.0.clone());
    }
}

/// Đoạn của `source` xếp theo mức khớp `query`; có bản cũ thì đánh dấu đoạn đổi và đưa lên đầu.
// shortcut: so trùng từ, không hiểu đồng nghĩa; dùng AI chọn đoạn nếu gợi ý hay trượt.
pub fn compare(source: &Document, base: Base, query: &str, only_changed: bool) -> Comparison {
    let base = match base { Base::Auto(list) => pick_base(source, list), Base::None => None, Base::Doc(d) => Some(d) };
    let wanted: HashSet<String> = tokens(query).into_iter().filter(|w| w.chars().count() > 1).collect();
    let mut list: Vec<Passage> = split_sections(source).into_iter().enumerate().map(|(i, (text, section))| {
        let has = tokens(&text);
        Passage { n: i + 1, score: wanted.iter().filter(|w| has.contains(*w)).count(), text, change: None, old: None, section }
    }).collect();
    list.sort_by(|a, b| b.score.cmp(&a.score).then(a.n.cmp(&b.n)));
    let mut changed = 0;
    if let Some(b) = base {
        mark(&mut list, b);
        changed = list.iter().filter(|p| p.change.is_some()).count();
        if only_changed { list.retain(|p| p.change.is_some()); }
        list.sort_by_key(|p| p.change.is_none()); // ổn định: đoạn đổi lên trước, giữ thứ tự cũ
    }
    list.truncate(if base.is_some() { LIMIT_WITH_BASE } else { LIMIT_PLAIN });
    Comparison { base: base.map(|b| b.id.to_string()).unwrap_or_default(), changed, passages: list }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;

    fn doc(title: &str, text: &str) -> Document {
        let mut d = Document::new(title, Kind::Reference, "");
        d.indexed_text = text.into();
        d
    }

    const V1: &str = "Khách hàng được hoàn tiền trong vòng 6 kỳ thanh toán.\nPhí phạt tất toán sớm là 3% số dư gốc.\n\
        Hệ thống gửi thông báo qua email khi hồ sơ được duyệt.\nHồ sơ phải có chữ ký của hai bên.\nDòng ngắn.\n\
        Đối soát chạy mỗi ngày lúc 23 giờ với NAPAS.\nHồ sơ phải có chữ ký của hai bên.";
    const V2: &str = "Khách hàng được hoàn tiền trong vòng 12 kỳ thanh toán.\nPhí phạt tất toán sớm là 2% số dư gốc.\n\
        Hệ thống gửi thông báo qua email khi hồ sơ được duyệt.\nHồ sơ phải có chữ ký của hai bên.\n\
        Đối soát chạy mỗi ngày lúc 23 giờ với NAPAS.\nBổ sung kênh thông báo qua Zalo OA cho khách hàng.";

    #[test]
    fn chia_doan_bo_doan_ngan_va_trung_va_tach_cau() {
        let d = doc("a", "Câu một đủ dài để giữ lại. Câu hai cũng đủ dài. 3.5 điểm không tách. ok.\nDòng ngắn\nCâu một đủ dài để giữ lại.");
        let parts = split(&d);
        // "3.5 điểm" có chữ số trước dấu chấm nên không tách; "ok." quá ngắn; dòng lặp bị bỏ.
        assert_eq!(parts, ["Câu một đủ dài để giữ lại.", "Câu hai cũng đủ dài. 3.5 điểm không tách. ok."]);
    }

    #[test]
    fn danh_dau_doan_moi_va_da_doi_dung_so() {
        let (v1, v2) = (doc("v1", V1), doc("v2", V2));
        let c = compare(&v2, Base::Doc(&v1), "", false);
        // 6 đoạn của v2: 3 đoạn khác bản cũ (kỳ 6→12, 3%→2%, đoạn mới); 3 đoạn không đổi.
        assert_eq!(c.passages.len(), 6);
        assert_eq!(c.changed, 3);
        assert_eq!(c.base, v1.id.to_string());
        let edits: Vec<_> = c.passages.iter().filter(|p| p.change == Some("edit")).collect();
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().any(|p| p.old.as_deref().is_some_and(|o| o.contains("6 kỳ"))));
        assert!(edits.iter().any(|p| p.old.as_deref().is_some_and(|o| o.contains("3%"))));
        assert_eq!(c.passages.iter().filter(|p| p.change == Some("new")).count(), 1);
        // Đoạn đổi nằm trên, giữ thứ tự cũ trong từng nhóm.
        assert!(c.passages[..3].iter().all(|p| p.change.is_some()) && c.passages[3..].iter().all(|p| p.change.is_none()));
        // Chỉ hiện đoạn thay đổi.
        assert_eq!(compare(&v2, Base::Doc(&v1), "", true).passages.len(), 3);
        // Không so: không có nhãn.
        assert!(compare(&v2, Base::None, "", false).passages.iter().all(|p| p.change.is_none()));
    }

    #[test]
    fn tu_chon_ban_cu_va_bo_qua_tai_lieu_khong_lien_quan() {
        let (v1, v2) = (doc("v1", V1), doc("v2", V2));
        let other = doc("khác", "Quy trình đặt phòng họp gồm ba bước và cần xác nhận của lễ tân.\nPhòng họp lớn phải đặt trước hai ngày làm việc.");
        let list = vec![other.clone(), v1.clone()];
        assert_eq!(compare(&v2, Base::Auto(&list), "", true).base, v1.id.to_string());
        assert_eq!(compare(&v2, Base::Auto(&[other]), "", true).base, "");
    }

    #[test]
    fn doan_duoc_gan_muc_theo_tieu_de_gan_nhat() {
        let d = doc("brd", "# BRD Tất toán\n## Mục tiêu\nKhách hàng được tất toán sớm bất kỳ lúc nào.\n## Phạm vi\nÁp dụng cho khoản vay tiêu dùng không thế chấp.\n## Ghi chú cuối cùng\nKhông có đoạn ngắn nào ở đây cả nhé.");
        let c = compare(&d, Base::None, "", false);
        let by_section: Vec<_> = c.passages.iter().map(|p| (p.section.as_deref(), p.text.as_str())).collect();
        // Dòng tiêu đề mục không thành đoạn (kể cả khi dài hơn 15 ký tự); đoạn nội dung mang mục gần nhất phía trên.
        assert_eq!(by_section, [
            (Some("Mục tiêu"), "Khách hàng được tất toán sớm bất kỳ lúc nào."),
            (Some("Phạm vi"), "Áp dụng cho khoản vay tiêu dùng không thế chấp."),
            (Some("Ghi chú cuối cùng"), "Không có đoạn ngắn nào ở đây cả nhé."),
        ]);
        // Tài liệu không có tiêu đề thì không có mục.
        assert!(compare(&doc("x", V2), Base::None, "", false).passages.iter().all(|p| p.section.is_none()));
    }

    #[test]
    fn xep_doan_theo_tu_khoa_khong_dau() {
        let d = doc("a", V2);
        let c = compare(&d, Base::None, "THONG BAO zalo", false);
        assert!(c.passages[0].text.contains("Zalo OA"));
        assert_eq!(c.passages[0].score, 3);
    }
}
