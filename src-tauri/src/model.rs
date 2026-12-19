//! Dữ liệu và luật nghiệp vụ. Định dạng JSON giữ nguyên bản Swift (0.6) để mở được dữ liệu cũ.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use uuid::Uuid;

pub type Res<T> = Result<T, String>;

/// Ngày lưu như Swift `JSONEncoder` mặc định: số giây kể từ 2001-01-01 UTC.
pub type Stamp = f64;
pub const SWIFT_EPOCH: f64 = 978_307_200.0;

pub fn now() -> Stamp {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0 - SWIFT_EPOCH
}

pub fn reviewer_name() -> String {
    let name = whoami::realname();
    if name.trim().is_empty() { whoami::username() } else { name }
}

/// So khớp không phân biệt hoa thường và dấu, như `localizedStandardContains`.
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .map(|c| match c { 'đ' | 'Đ' => 'd', _ => c })
        .collect::<String>()
        .to_lowercase()
}

pub fn contains_folded(haystack: &str, needle: &str) -> bool {
    fold(haystack).contains(&fold(needle))
}

fn clean(text: &str) -> String { text.trim().to_string() }

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    #[serde(rename = "Biên bản họp")] Minutes,
    #[serde(rename = "Tài liệu tham chiếu")] Reference,
    #[serde(rename = "Bài phân tích")] Analysis,
    #[serde(rename = "Nghiên cứu thị trường")] Research,
    #[serde(rename = "Email")] Email,
    #[serde(rename = "Ghi nhận lời nói")] Verbal,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Minutes, Kind::Reference, Kind::Analysis, Kind::Research, Kind::Email, Kind::Verbal];
    pub fn label(self) -> String { serde_json::to_value(self).unwrap().as_str().unwrap().to_string() }
    pub fn from_label(label: &str) -> Option<Kind> { Kind::ALL.into_iter().find(|k| k.label() == label) }
}


/// Bản tóm tắt AI: đoạn tổng quan và cây ý chính → chi tiết để vẽ sơ đồ.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Outline { pub overview: String, #[serde(default)] pub points: Vec<Point> }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Point { pub title: String, #[serde(default)] pub details: Vec<String> }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(default, skip_serializing_if = "Option::is_none")] pub outline: Option<Outline>,
    pub id: Uuid,
    pub title: String,
    pub kind: Kind,
    #[serde(default)] pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub file: Option<String>,
    #[serde(default)] pub indexed_text: String,
    #[serde(default = "now")] pub added: Stamp,
    #[serde(default)] pub archived: bool,
    /// Tag chữ của bản cũ; normalize() chuyển sang `tag_ids` rồi bỏ.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tag_ids: Option<Vec<u32>>,
    /// ID nguồn (correspondent) trong danh mục.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub correspondent: Option<u32>,
    /// Mã REQ của Project mà tài liệu này làm căn cứ; chỉ trỏ tới REQ, không chép nội dung.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub requirements: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub inbox: Option<bool>,
    /// Có giá trị nghĩa là đang theo dõi chuỗi trao đổi: số ký tự ghi chú đã xem ở lần quyết định trước.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub seen: Option<usize>,
    /// Câu cần hỏi lại, chưa vào BRD. Người dùng xoá khi đã rõ.
    // shortcut: AI không đọc lại câu cũ khi phân tích thư trả lời; đưa vào prompt khi cần tự đóng câu hỏi.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub questions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub ocr_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub source_documents: Option<Vec<Uuid>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub project: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub sender: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub received_at: Option<Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub speaker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub recorded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub source_key: Option<String>,
    /// Tóm tắt do PO nhận từ gợi ý AI.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub summary: Option<String>,
    /// Kênh nhận: Tệp, Ghi chú, hoặc tên kênh agent gửi qua MCP (Email, MoM a-Sir...).
    #[serde(default, skip_serializing_if = "Option::is_none")] pub channel: Option<String>,
    /// Kết quả lần AI tự phân loại khi nhập; có giá trị thì không chạy lại.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub ai_note: Option<String>,
    /// Liên kết tới bài viết, email web hay bản ghi âm nằm ngoài app; chỉ http(s).
    #[serde(default, skip_serializing_if = "Option::is_none")] pub link: Option<String>,
}

/// Liên kết hợp lệ: http hoặc https, không khoảng trắng, tối đa 2.000 ký tự. Rỗng thì không có liên kết.
pub fn clean_link(text: &str) -> Res<Option<String>> {
    let link = text.trim();
    if link.is_empty() { return Ok(None); }
    let lower = link.to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) || link.len() > 2000 || link.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Liên kết phải bắt đầu bằng http:// hoặc https://, không có khoảng trắng.".into());
    }
    Ok(Some(link.to_string()))
}

impl Document {
    /// Trao đổi có thêm nội dung: quay lại hàng chờ. Đã quyết định rồi thì nhớ chỗ đã xem để chỉ phân tích phần mới.
    fn grow(&mut self, notes: String) {
        if self.inbox != Some(true) { self.seen.get_or_insert(self.notes.chars().count()); }
        self.notes = notes;
        self.inbox = Some(true);
    }

    /// Rời hàng chờ sau một quyết định. Trao đổi (không phải tệp tham chiếu) thì được theo dõi tiếp.
    pub fn decided(&mut self) {
        self.inbox = Some(false);
        if self.file.is_none() || self.kind != Kind::Reference { self.seen = Some(self.notes.chars().count()); }
    }

    pub fn new(title: &str, kind: Kind, notes: &str) -> Self {
        Document {
            id: Uuid::new_v4(), title: title.into(), kind, notes: notes.into(), file: None, indexed_text: String::new(),
            added: now(), archived: false, tags: None, tag_ids: None, correspondent: None, requirements: None, inbox: None, ocr_status: None, source_documents: None,
            project: None, sender: None, received_at: None, speaker: None, recorded_by: None, source_key: None, summary: None, channel: None, outline: None, ai_note: None, link: None, seen: None, questions: None,
        }
    }

    /// `labels`: tên tag, nguồn, mã REQ lấy từ `Library::labels`.
    pub fn matches(&self, query: &str, kind: Option<Kind>, labels: &[String]) -> bool {
        if kind.is_some_and(|k| k != self.kind) { return false; }
        if query.is_empty() { return true; }
        let (id, kind, empty) = (self.id.to_string(), self.kind.label(), String::new());
        let fields = [&self.title, &self.notes, &kind, &self.indexed_text, &id, self.sender.as_ref().unwrap_or(&empty),
                      self.speaker.as_ref().unwrap_or(&empty), self.summary.as_ref().unwrap_or(&empty)];
        fields.iter().any(|f| contains_folded(f, query)) || labels.iter().any(|t| contains_folded(t, query))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: Uuid,
    pub number: usize,
    /// Rỗng khi CR đến từ MCP và PO chưa chọn REQ đích.
    pub requirement: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub previous: Option<String>,
    pub proposed: String,
    pub reason: String,
    pub source: Uuid,
    pub source_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub approved_revision: Option<usize>,
    #[serde(default)] pub rejected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub project: Option<Uuid>,
    /// REQ agent gợi ý: mã có sẵn hoặc "new".
    #[serde(default, skip_serializing_if = "Option::is_none")] pub suggested: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub section: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub approved_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub approved_at: Option<Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub source_key: Option<String>,
}

impl Change {
    pub fn approved(&self) -> bool { self.approved_revision.is_some() }
    pub fn assigned(&self) -> bool { !self.requirement.is_empty() }
    pub fn code(&self) -> String { format!("CR-{:03}", self.number) }
    pub fn pending(project: Uuid, source: Uuid, proposed: &str, reason: &str, note: &str) -> Self {
        Change {
            id: Uuid::new_v4(), number: 0, requirement: String::new(), previous: None, proposed: proposed.into(),
            reason: reason.into(), source, source_note: note.into(), approved_revision: None, rejected: false,
            project: Some(project), suggested: None, origin: None, section: None, approved_by: None, approved_at: None,
            source_key: None,
        }
    }
}

/// Một thay đổi người dùng đã chọn trên bảng phân tích. `previous` là nội dung REQ họ đang thấy.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Applied { pub code: String, pub previous: Option<String>, pub content: String, pub reason: String, pub quote: String, pub section: String }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub id: usize,
    #[serde(default = "now")] pub date: Stamp,
    pub markdown: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub project: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub structural: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub by: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    pub sections: Vec<String>,
    #[serde(default)] pub requirements: BTreeMap<String, String>,
    #[serde(default)] pub placement: BTreeMap<String, String>,
    #[serde(default = "one")] pub next_number: usize,
}

fn one() -> usize { 1 }

pub fn default_sections() -> Vec<String> {
    ["Mục tiêu", "Phạm vi", "Yêu cầu chức năng", "Quy tắc nghiệp vụ", "Ràng buộc"].map(String::from).to_vec()
}

impl Project {
    pub fn new(id: Uuid, name: &str) -> Self {
        Project { id, name: name.into(), sections: default_sections(), requirements: BTreeMap::new(),
                  placement: BTreeMap::new(), next_number: 1 }
    }
    pub fn section_of(&self, code: &str) -> String {
        self.placement.get(code).cloned().or_else(|| self.sections.first().cloned()).unwrap_or_else(|| "Yêu cầu".into())
    }
}

pub const DEFAULT_PROJECT_NAME: &str = "Dự án chung";
/// Tên cũ (0.6–0.8) của Project mặc định; normalize() đổi sang tên mới, MCP vẫn nhận tên cũ.
pub const LEGACY_DEFAULT_PROJECT_NAME: &str = "Không gian chung";
/// ID cố định để app và MCP server (chuyển đổi file v0.5 trong bộ nhớ) cùng trỏ một Project.
pub const DEFAULT_PROJECT_ID: Uuid = Uuid::from_u128(0x0000_0000_0000_0000_0000_0000_0000_D0C5);

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    #[serde(default)] pub documents: Vec<Document>,
    #[serde(default)] pub changes: Vec<Change>,
    /// Chỉ còn ý nghĩa với file v0.5; migrate() chuyển sang Project mặc định.
    #[serde(default)] pub requirements: BTreeMap<String, String>,
    #[serde(default)] pub revisions: Vec<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub projects: Option<Vec<Project>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub active_project: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub catalog: Option<crate::catalog::Catalog>,
    /// Bộ lọc đã lưu, hiện ở thanh bên (saved views của Paperless-ngx).
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub views: Vec<SavedView>,
    /// Tự phân loại bằng AI khi tài liệu vào Hộp thư đến; chưa đặt nghĩa là bật.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub ai_auto: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedView {
    pub id: Uuid,
    pub name: String,
    /// "inbox" hoặc "library".
    pub screen: String,
    #[serde(default)] pub query: String,
    #[serde(default)] pub kind: String,
    #[serde(default)] pub tag: String,
    #[serde(default)] pub source: String,
}

impl Default for Library {
    fn default() -> Self {
        Library { documents: vec![], changes: vec![], requirements: BTreeMap::new(), revisions: vec![],
                  projects: Some(vec![Project::new(DEFAULT_PROJECT_ID, DEFAULT_PROJECT_NAME)]),
                  active_project: Some(DEFAULT_PROJECT_ID), catalog: None, views: vec![], ai_auto: None }
    }
}

impl Library {
    pub fn needs_migration(&self) -> bool { self.projects.is_none() }

    /// BR-MIG-002: dữ liệu v0.5 vào Project mặc định, CR đã duyệt được điền bù người duyệt.
    pub fn migrate(&mut self, reviewer: &str) {
        if self.projects.is_some() { return; }
        let mut project = Project::new(DEFAULT_PROJECT_ID, DEFAULT_PROJECT_NAME);
        project.requirements = std::mem::take(&mut self.requirements);
        let section = project.sections[2].clone();
        for code in project.requirements.keys() { project.placement.insert(code.clone(), section.clone()); }
        project.next_number = project.requirements.keys().filter_map(|c| c.get(4..)?.parse::<usize>().ok()).max().unwrap_or(0) + 1;
        for d in &mut self.documents { d.project = Some(project.id); }
        for r in &mut self.revisions { r.project = Some(project.id); }
        let dates: Vec<(usize, Stamp)> = self.revisions.iter().map(|r| (r.id, r.date)).collect();
        for c in &mut self.changes {
            c.project = Some(project.id);
            c.origin.get_or_insert_with(|| "ui".into());
            if let Some(version) = c.approved_revision {
                c.approved_by = Some(reviewer.into());
                c.approved_at = dates.iter().find(|(id, _)| *id == version).map(|(_, d)| *d);
                c.origin = Some("migration".into());
                c.section = Some(section.clone());
            }
        }
        self.projects = Some(vec![project]);
        self.active_project = Some(DEFAULT_PROJECT_ID);
    }

    // Project đang chọn

    pub fn active_index(&self) -> Option<usize> {
        let projects = self.projects.as_ref()?;
        projects.iter().position(|p| Some(p.id) == self.active_project).or(if projects.is_empty() { None } else { Some(0) })
    }
    pub fn active(&self) -> Option<&Project> { self.active_index().map(|i| &self.projects.as_ref().unwrap()[i]) }
    pub fn active_id(&self) -> Option<Uuid> { self.active().map(|p| p.id) }
    pub fn current(&self) -> BTreeMap<String, String> { self.active().map(|p| p.requirements.clone()).unwrap_or_default() }
    pub fn brd(&self) -> Vec<&Revision> { self.revisions.iter().filter(|r| r.project == self.active_id()).collect() }
    /// Tài liệu đã gán vào Project đang chọn. Tài liệu chưa gán chỉ hiện ở Hộp thư đến và phạm vi Tất cả Project.
    pub fn project_documents(&self) -> Vec<&Document> {
        let active = self.active_id();
        self.documents.iter().filter(|d| d.project.is_some() && d.project == active).collect()
    }

    /// Tài liệu Hỏi AI xét: cùng phạm vi với ô tìm kiếm. Tất cả Project gồm cả tài liệu chưa gán Project.
    pub fn ask_documents(&self, all_projects: bool) -> Vec<&Document> {
        if all_projects { self.documents.iter().collect() } else { self.project_documents() }
    }

    pub fn project_named(&self, key: &str) -> Option<&Project> {
        let key = key.trim();
        let legacy = fold(key) == fold(LEGACY_DEFAULT_PROJECT_NAME);
        self.projects.as_ref()?.iter().find(|p| p.id.to_string().eq_ignore_ascii_case(key) || fold(&p.name) == fold(key)
            || (legacy && p.id == DEFAULT_PROJECT_ID))
    }

    pub fn add_project(&mut self, name: &str) -> Res<()> {
        let name = clean(name);
        if name.is_empty() { return Err("Nhập tên Project.".into()); }
        if self.project_named(&name).is_some() { return Err("ERR-PRJ-001 · Đã có Project tên này.".into()); }
        let project = Project::new(Uuid::new_v4(), &name);
        self.active_project = Some(project.id);
        self.projects.get_or_insert_with(Vec::new).push(project);
        Ok(())
    }

    // Đề xuất và duyệt

    /// Số REQ kế tiếp của Project đang chọn: bỏ qua mã đã có hiệu lực hoặc đang nằm trong một đề xuất.
    fn next_requirement_number(&self) -> Option<usize> {
        let p = self.active()?;
        let mut n = p.next_number;
        loop {
            let code = format!("REQ-{n:03}");
            if !p.requirements.contains_key(&code) && !self.changes.iter().any(|c| c.project == Some(p.id) && c.requirement == code) { return Some(n); }
            n += 1;
        }
    }
    pub fn next_requirement_code(&self) -> Option<String> { self.next_requirement_number().map(|n| format!("REQ-{n:03}")) }

    /// `requirement` để trống là yêu cầu mới: app cấp mã tăng dần.
    pub fn propose(&mut self, requirement: &str, proposed: &str, reason: &str, source: Option<Uuid>, note: &str, origin: &str) -> Res<()> {
        let mut code = requirement.trim().to_uppercase();
        let fresh = if code.is_empty() { self.next_requirement_number() } else { None };
        if let Some(n) = fresh { code = format!("REQ-{n:03}"); }
        let valid_code = code.strip_prefix("REQ-").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let source_ok = source.is_some_and(|s| self.documents.iter().any(|d| d.id == s && !d.archived));
        if !valid_code || proposed.trim().is_empty() || reason.trim().is_empty() || note.trim().is_empty() || !source_ok {
            return Err("Chọn tài liệu nguồn và đoạn trích, nhập nội dung mới và lý do.".into());
        }
        let project = self.active().ok_or("Chưa chọn Project.")?;
        let mut change = Change::pending(project.id, source.unwrap(), proposed.trim(), reason, note);
        change.previous = project.requirements.get(&code).cloned();
        change.requirement = code;
        change.number = self.changes.len() + 1;
        change.origin = Some(origin.into());
        let (pid, source) = (project.id, change.source);
        self.changes.push(change);
        if let (Some(n), Some(i)) = (fresh, self.active_index()) { self.projects.as_mut().unwrap()[i].next_number = n + 1; }
        // Tài liệu lấy thẳng từ Hộp thư đến, chưa có Project: gán theo đề xuất để dẫn nguồn hiện trong Project.
        if let Some(d) = self.documents.iter_mut().find(|d| d.id == source && d.project.is_none()) { d.project = Some(pid); }
        // Tạo đề xuất trên giao diện là một quyết định: tài liệu rời hàng chờ. Đề xuất từ kênh khác thì vẫn chờ người xem.
        if origin == "ui" { if let Some(d) = self.documents.iter_mut().find(|d| d.id == source && d.inbox == Some(true)) { d.decided(); } }
        Ok(())
    }

    /// Áp nhiều thay đổi từ một tài liệu vào BRD: mỗi thay đổi là một CR đã duyệt, giữ đủ lịch sử.
    /// Gọi trong `AppState::update` nên lỗi ở mục nào thì không ghi gì.
    pub fn apply_findings(&mut self, source: Uuid, items: &[Applied], questions: &[String], reviewer: &str) -> Res<()> {
        let project = self.documents.iter().find(|d| d.id == source).ok_or("Không tìm thấy tài liệu.")?.project;
        if project.is_none() || project != self.active_id() { return Err("Mở đúng Project của tài liệu trước khi áp dụng.".into()); }
        if items.is_empty() && questions.is_empty() { return Err("Chọn ít nhất một thay đổi hoặc câu cần hỏi.".into()); }
        for item in items {
            // Người dùng đã xem bản hiện hành trên bảng; khác đi thì dừng.
            if !item.code.is_empty() && self.current().get(&item.code) != item.previous.as_ref() {
                return Err(format!("{} vừa thay đổi. Phân tích lại rồi áp dụng.", item.code));
            }
            let reason = if item.reason.trim().is_empty() { "Theo tài liệu nguồn" } else { &item.reason };
            self.propose(&item.code, &item.content, reason, Some(source), &item.quote, "ui")?;
            let id = self.changes[self.changes.len() - 1].id;
            let section = Some(item.section.as_str()).filter(|s| !s.is_empty());
            self.approve(id, None, section, None, reviewer)?;
        }
        if !questions.is_empty() {
            let d = self.documents.iter_mut().find(|d| d.id == source).ok_or("Không tìm thấy tài liệu.")?;
            let mut list = d.questions.take().unwrap_or_default();
            for q in questions { if !list.contains(q) { list.push(q.clone()); } }
            d.questions = Some(list);
            // Còn câu chưa rõ thì luôn theo dõi tiếp, kể cả tệp tham chiếu.
            if d.inbox == Some(true) { d.decided(); }
            d.seen = Some(d.notes.chars().count());
        }
        Ok(())
    }

    pub fn drop_question(&mut self, id: Uuid, text: &str) -> Res<()> {
        let d = self.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
        d.questions = d.questions.take().map(|mut q| { q.retain(|x| x != text); q }).filter(|q| !q.is_empty());
        Ok(())
    }

    /// Thư trả lời mới trong chuỗi: nối vào tài liệu và đưa lại Hộp thư đến.
    pub fn append_reply(&mut self, id: Uuid, text: &str) -> Res<()> {
        let text = text.trim();
        if text.is_empty() { return Err("Dán nội dung thư trả lời.".into()); }
        let d = self.documents.iter_mut().find(|d| d.id == id && !d.archived).ok_or("Không tìm thấy tài liệu.")?;
        let longer = format!("{}\n\n---\n\n{text}", d.notes);
        d.grow(longer);
        Ok(())
    }

    /// Chuỗi Gmail đã nhập nay có thêm thư. Chỉ nhận khi nội dung cũ còn nguyên ở đầu, để không đè chữ người dùng đã sửa.
    // shortcut: ghi chú đã sửa tay thì bỏ qua thư mới; so theo từng thư khi có người cần.
    pub fn update_thread(&mut self, source_key: &str, content: &str) -> bool {
        let Some(d) = self.documents.iter_mut().find(|d| !d.archived && d.source_key.as_deref() == Some(source_key)) else { return false };
        if content.len() <= d.notes.len() || !content.starts_with(&d.notes) { return false; }
        d.grow(content.to_string());
        true
    }

    /// Duyệt CR. CR chưa gán REQ (từ MCP) cần `target`: mã REQ có sẵn, hoặc None để app cấp mã mới.
    /// `expected` là nội dung REQ đích PO đang thấy khi bấm duyệt (BR-CR-004).
    pub fn approve(&mut self, id: Uuid, target: Option<&str>, section: Option<&str>, expected: Option<&str>, reviewer: &str) -> Res<()> {
        let Some(index) = self.changes.iter().position(|c| c.id == id && !c.approved() && !c.rejected) else { return Ok(()) };
        let mut change = self.changes[index].clone();
        let pid = change.project.or(self.active_project);
        let projects = self.projects.as_mut().ok_or("Không tìm thấy Project của đề xuất.")?;
        let pindex = projects.iter().position(|p| Some(p.id) == pid).ok_or("Không tìm thấy Project của đề xuất.")?;
        let mut project = projects[pindex].clone();
        if change.assigned() {
            if project.requirements.get(&change.requirement) != change.previous.as_ref() {
                return Err("Yêu cầu đã thay đổi sau khi tạo đề xuất. Hãy đối chiếu BRD hiện hành và tạo đề xuất mới.".into());
            }
        } else if let Some(target) = target.filter(|t| !t.is_empty()) {
            let existing = project.requirements.get(target)
                .ok_or(format!("{target} không có trong Project {}.", project.name))?.clone();
            if Some(existing.as_str()) != expected {
                return Err(format!("ERR-CR-001 · {target} vừa được cập nhật. Xem nội dung mới trước khi duyệt."));
            }
            change.requirement = target.into();
            change.previous = Some(existing);
        } else {
            let mut code;
            loop {
                code = format!("REQ-{:03}", project.next_number);
                project.next_number += 1;
                if !project.requirements.contains_key(&code) { break; }
            }
            change.requirement = code;
            change.previous = None;
        }
        let placed = section.map(String::from).or_else(|| project.placement.get(&change.requirement).cloned())
            .or_else(|| project.sections.first().cloned());
        let placed = placed.filter(|s| project.sections.contains(s)).ok_or(format!("Chọn mục BRD cho {}.", change.requirement))?;
        project.requirements.insert(change.requirement.clone(), change.proposed.clone());
        project.placement.insert(change.requirement.clone(), placed.clone());
        let version = self.revisions.iter().filter(|r| r.project == Some(project.id)).count() + 1;
        change.section = Some(placed);
        change.approved_revision = Some(version);
        change.approved_by = Some(reviewer.into());
        change.approved_at = Some(now());
        let header = vec![format!("Thay đổi • {} · {}", change.code(), change.requirement),
                          format!("Lý do • {}", change.reason), format!("Duyệt • {reviewer}")];
        self.changes[index] = change;
        self.projects.as_mut().unwrap()[pindex] = project.clone();
        let markdown = self.render(&project, version, &header);
        self.revisions.push(Revision { id: version, date: now(), markdown, project: Some(project.id),
                                       structural: Some(false), by: Some(reviewer.into()) });
        Ok(())
    }

    pub fn reject(&mut self, id: Uuid) {
        if let Some(c) = self.changes.iter_mut().find(|c| c.id == id && !c.approved()) { c.rejected = true; }
    }

    // Cấu trúc BRD (BR-BRD-001)

    pub fn set_sections(&mut self, names: &[String], reviewer: &str) -> Res<()> {
        let mut seen = HashSet::new();
        let clean: Vec<String> = names.iter().map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty() && seen.insert(n.to_lowercase())).collect();
        if clean.is_empty() { return Err("BRD cần ít nhất một mục.".into()); }
        let index = self.active_index().ok_or("Chưa chọn Project.")?;
        let mut project = self.projects.as_ref().unwrap()[index].clone();
        if clean == project.sections { return Ok(()); }
        for removed in project.sections.iter().filter(|s| !clean.contains(s)) {
            let count = project.requirements.keys().filter(|c| &project.section_of(c) == removed).count();
            if count > 0 {
                return Err(format!("ERR-BRD-001 · Mục {removed} còn {count} REQ. Chuyển REQ sang mục khác trước."));
            }
        }
        project.sections = clean;
        self.projects.as_mut().unwrap()[index] = project.clone();
        self.append_structural(&project, "Cập nhật danh sách mục", reviewer);
        Ok(())
    }

    pub fn move_requirement(&mut self, code: &str, section: &str, reviewer: &str) -> Res<()> {
        let index = self.active_index().ok_or("Chưa chọn Project.")?;
        let mut project = self.projects.as_ref().unwrap()[index].clone();
        if !project.requirements.contains_key(code) || !project.sections.iter().any(|s| s == section) {
            return Err(format!("Không chuyển được {code} sang {section}."));
        }
        if project.section_of(code) == section { return Ok(()); }
        project.placement.insert(code.into(), section.into());
        self.projects.as_mut().unwrap()[index] = project.clone();
        self.append_structural(&project, &format!("{code} chuyển sang mục {section}"), reviewer);
        Ok(())
    }

    fn append_structural(&mut self, project: &Project, note: &str, reviewer: &str) {
        let version = self.revisions.iter().filter(|r| r.project == Some(project.id)).count() + 1;
        let header = vec![format!("Đổi cấu trúc • {note}"), format!("Duyệt • {reviewer}")];
        let markdown = self.render(project, version, &header);
        self.revisions.push(Revision { id: version, date: now(), markdown, project: Some(project.id),
                                       structural: Some(true), by: Some(reviewer.into()) });
    }

    // Render

    pub fn latest_decision(&self, requirement: &str, project: Option<Uuid>) -> Option<&Change> {
        let pid = project.or(self.active_id());
        self.changes.iter().filter(|c| c.project == pid && c.requirement == requirement && c.approved())
            .max_by_key(|c| c.approved_revision.unwrap_or(0))
    }

    pub fn render(&self, project: &Project, version: usize, header: &[String]) -> String {
        let mut parts = vec![format!("# {} · BRD v{version}", project.name)];
        parts.extend(header.iter().cloned());
        for section in &project.sections {
            let codes: Vec<&String> = project.requirements.keys().filter(|c| &project.section_of(c) == section).collect();
            if codes.is_empty() { parts.push(format!("## {section}\n\nChưa có yêu cầu.")); continue; }
            let items: Vec<String> = codes.iter().map(|code| {
                let text = &project.requirements[*code];
                let Some(decision) = self.latest_decision(code, Some(project.id)) else { return format!("### {code}\n\n{text}") };
                let source = self.documents.iter().find(|d| d.id == decision.source)
                    .map(|d| if d.archived { format!("{} (đã lưu trữ)", d.title) } else { d.title.clone() })
                    .unwrap_or_else(|| decision.source.to_string());
                let by = decision.approved_by.as_ref().map(|b| format!(" · Duyệt bởi {b}")).unwrap_or_default();
                format!("### {code}\n\n{text}\n\nNguồn • {} · {source} · {}{by}", decision.code(), decision.source_note)
            }).collect();
            parts.push(format!("## {section}\n\n{}", items.join("\n\n")));
        }
        parts.join("\n\n")
    }

    pub fn sample() -> Res<Library> {
        let mut library = Library::default();
        let pid = library.active_project;
        let mut minutes = Document::new("Biên bản họp về chính sách hoàn tiền", Kind::Minutes,
            "Mục 1. Duyệt mốc 7 ngày kể từ khi nhận hàng.\nMục 2. Đề xuất tăng lên 14 ngày sau khi có phản hồi từ bộ phận hỗ trợ.");
        minutes.project = pid;
        let mut research = Document::new("Phân tích yêu cầu hỗ trợ sau mua", Kind::Analysis,
            "Nhóm hỗ trợ đề xuất hiển thị ngày hết hạn ngay trên chi tiết đơn hàng.");
        research.project = pid;
        let (m, r) = (minutes.id, research.id);
        library.documents = vec![minutes, research];
        library.propose("REQ-042", "Khách có thể yêu cầu hoàn tiền trong 7 ngày kể từ khi nhận hàng.", "Chốt chính sách ban đầu.", Some(m), "Mục 1", "ui")?;
        let first = library.changes[0].id;
        library.approve(first, None, None, None, "Dữ liệu mẫu")?;
        library.propose("REQ-042", "Khách có thể yêu cầu hoàn tiền trong 14 ngày kể từ khi nhận hàng.",
                        "Bộ phận hỗ trợ ghi nhận nhiều yêu cầu đến sau ngày thứ 7.", Some(m), "Mục 2", "ui")?;
        library.propose("REQ-043", "Hiển thị ngày hết hạn hoàn tiền trên chi tiết đơn hàng.",
                        "Khách cần biết hạn cuối trước khi liên hệ hỗ trợ.", Some(r), "Đề xuất của nhóm hỗ trợ", "ui")?;
        Ok(library)
    }

    pub fn cleanup(&self) -> Vec<&Document> {
        let cited: HashSet<Uuid> = self.changes.iter().filter(|c| !c.rejected).map(|c| c.source)
            .chain(self.documents.iter().flat_map(|d| d.source_documents.clone().unwrap_or_default())).collect();
        let cutoff = chrono::Utc::now().checked_sub_months(chrono::Months::new(6))
            .map(|d| d.timestamp() as f64 - SWIFT_EPOCH).unwrap_or(f64::MIN);
        self.documents.iter().filter(|d| !d.archived && d.added < cutoff && !cited.contains(&d.id)).collect()
    }

    /// Xoá hẳn tài liệu đã nhập. Đề xuất thay đổi và quyết định trỏ tới tài liệu bằng ID nên không xoá được nếu còn dẫn nguồn.
    /// Trả đường dẫn tệp đã chép vào thư viện để gọi nơi xoá nốt.
    pub fn delete_document(&mut self, id: Uuid) -> Res<Option<String>> {
        if self.changes.iter().any(|c| c.source == id) {
            return Err("Tài liệu đang là nguồn của một đề xuất thay đổi nên không xoá được. Chuyển vào lưu trữ nếu không cần dùng nữa.".into());
        }
        let at = self.documents.iter().position(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
        let removed = self.documents.remove(at);
        for d in &mut self.documents {
            if let Some(v) = d.source_documents.as_mut() { v.retain(|x| *x != id); }
            if d.source_documents.as_ref().is_some_and(Vec::is_empty) { d.source_documents = None; }
        }
        Ok(removed.file)
    }
}

// Chốt quyết định (bản 0.8.0 trở về trước gọi là Grill with Docs)

pub const DECISION_TAG: &str = "Chốt quyết định";
pub const LEGACY_DECISION_TAG: &str = "Grill with Docs";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GrillRound { pub id: usize, pub question: String, pub answer: String }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GrillDraft {
    pub topic: String,
    pub requirement: String,
    pub source: Uuid,
    pub rounds: Vec<GrillRound>,
    pub decision: String,
    pub rationale: String,
    pub term: String,
    pub definition: String,
}

pub const GRILL_PROMPTS: [&str; 4] = [
    "Phạm vi và thuật ngữ nào cần thống nhất?\n\nĐề xuất: ghi rõ đối tượng, hành động và điều kiện áp dụng bằng thuật ngữ đã có trong tài liệu.",
    "Luồng chính và trường hợp biên nào có thể làm thay đổi quyết định?\n\nĐề xuất: ghi một ví dụ được áp dụng và một ngoại lệ, rồi đối chiếu chúng với nguồn.",
    "Yêu cầu hiện hành hoặc quyết định trước đây có mâu thuẫn với đề xuất không?\n\nĐề xuất: nêu đoạn nguồn hỗ trợ, điểm cần sửa và cách kiểm tra kết quả.",
    "Quyết định cuối cùng là gì và vì sao?\n\nĐề xuất: ghi lại phương án đã chọn, lý do và hệ quả để có thể đọc lại khi rà soát BRD.",
];

impl GrillDraft {
    pub fn make_record(&self, source: &Document) -> Res<Document> {
        let (term, definition) = (clean(&self.term), clean(&self.definition));
        let complete = !clean(&self.topic).is_empty() && !clean(&self.decision).is_empty() && !clean(&self.rationale).is_empty()
            && self.rounds.len() >= GRILL_PROMPTS.len()
            && self.rounds.iter().all(|r| !r.question.trim().is_empty() && !r.answer.trim().is_empty())
            && term.is_empty() == definition.is_empty();
        if !complete {
            return Err("Hoàn thành các vòng rà soát, ghi quyết định và lý do. Nếu thêm thuật ngữ, hãy nhập cả định nghĩa.".into());
        }
        let discussion = self.rounds.iter().map(|r| format!("Vòng {}\n{}\n\nTrả lời\n{}", r.id, r.question, r.answer))
            .collect::<Vec<_>>().join("\n\n");
        let glossary = if term.is_empty() { String::new() } else { format!("\n\nThuật ngữ\n{term} — {definition}") };
        let body = format!("Nguồn được rà soát\n{}\n\nQuyết định\n{}\n\nLý do\n{}{glossary}\n\nBiên bản rà soát\n{discussion}",
                           source.title, clean(&self.decision), clean(&self.rationale));
        let mut record = Document::new(&clean(&self.topic), Kind::Analysis, &body);
        record.tags = Some(if term.is_empty() { vec![DECISION_TAG.into()] } else { vec![DECISION_TAG.into(), "Thuật ngữ".into()] });
        record.source_documents = Some(vec![source.id]);
        Ok(record)
    }
}

impl Library {
    pub fn record_review(&mut self, draft: &GrillDraft, create_proposal: bool) -> Res<()> {
        let source = self.documents.iter().find(|d| d.id == draft.source && !d.archived)
            .ok_or("Tài liệu nguồn không còn trong thư viện hoạt động.")?;
        let mut record = draft.make_record(source)?;
        record.project = self.active_project;
        let mut next = self.clone();
        let rid = record.id;
        next.documents.push(record);
        if create_proposal {
            next.propose(&draft.requirement, &draft.decision, &draft.rationale, Some(rid), "Quyết định", "grill")?;
        }
        *self = next;
        Ok(())
    }
}

// Bàn giao

pub fn redact(text: &str) -> String {
    const PATTERNS: [&str; 4] = [
        r"(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b",
        r"(?i)\bBearer[ \t]+[A-Z0-9._~+/-]+=*",
        r#"(?i)\b(?:api[-_ ]?key|access[-_ ]?token|password|secret)[ \t]*[:=][ \t]*(?:"[^"\n]+"|'[^'\n]+'|[^\s,;]+)"#,
        r"\b(?:sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,})\b",
    ];
    PATTERNS.iter().fold(text.to_string(), |acc, p| regex::Regex::new(p).unwrap().replace_all(&acc, "[đã ẩn]").into_owned())
}

pub fn render_handoff(library: &Library, focus: &str, notes: &str, documents: &[Uuid], changes: &[Uuid], at: chrono::DateTime<chrono::Local>) -> Res<String> {
    let purpose = focus.trim();
    if purpose.is_empty() { return Err("Nhập mục tiêu của phiên tiếp theo.".into()); }
    let mut lines = vec![
        format!("Bản bàn giao · {}", at.to_rfc3339_opts(chrono::SecondsFormat::Secs, false)), String::new(),
        "Thông tin phản ánh thời điểm lập bản bàn giao. Kiểm tra lại phiên bản BRD, trạng thái đề xuất và tài liệu nguồn trước khi tiếp tục.".into(),
        String::new(), "## Mục tiêu phiên tiếp theo".into(), String::new(), redact(purpose),
    ];
    if !notes.trim().is_empty() {
        lines.extend([String::new(), "## Việc tiếp theo và điểm còn mở".into(), String::new(), redact(notes.trim())]);
    }
    lines.extend([String::new(), "## Nguồn tra cứu".into(), String::new()]);
    let brd = library.brd();
    if let Some(current) = brd.last() {
        lines.push(format!("- BRD v{} · Mở mục Phiên bản BRD trong Product Library và kiểm tra bản hiện hành.", current.id));
    }
    let picked: Vec<&Change> = library.changes.iter().filter(|c| changes.contains(&c.id)).collect();
    for c in &picked {
        let status = if c.approved() { "Đã duyệt" } else if c.rejected { "Đã từ chối" } else { "Chờ duyệt" };
        let version = c.approved_revision.map(|v| format!(" · BRD v{v}")).unwrap_or_default();
        lines.push(format!("- {} · {} · {status}{version}", c.code(), c.requirement));
    }
    let sources: HashSet<Uuid> = documents.iter().copied().chain(picked.iter().map(|c| c.source)).collect();
    for d in library.documents.iter().filter(|d| sources.contains(&d.id)) {
        lines.push(format!("- {} · Mã tài liệu `{}`", redact(&d.title.replace('\n', " ")), d.id));
    }
    if brd.is_empty() && picked.is_empty() && sources.is_empty() { lines.push("- Chưa chọn nguồn trong thư viện.".into()); }
    lines.extend([
        String::new(), "Dán mã tài liệu vào ô tìm kiếm của Thư viện để mở nguồn. Khi cần đọc sổ cục bộ, tra mã trong `library.json` ở thư mục dữ liệu của Product Library.".into(),
        String::new(), "## Skill gợi ý".into(), String::new(),
        "- `grill-with-docs` nếu còn giả định hoặc thuật ngữ cần thống nhất.".into(),
        "- `handoff` khi cần bàn giao lại phần việc sau phiên tiếp theo.".into(), String::new(),
    ]);
    Ok(lines.join("\n"))
}

pub fn write_handoff(markdown: &str, directory: &std::path::Path) -> Res<std::path::PathBuf> {
    let path = directory.join(format!("Product-Library-handoff-{}.md", Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    use std::io::Write;
    options.open(&path).and_then(|mut f| f.write_all(redact(markdown).as_bytes()))
        .map_err(|e| format!("Không ghi được bản bàn giao vào thư mục tạm. ({e})"))?;
    Ok(path)
}
