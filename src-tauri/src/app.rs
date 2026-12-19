//! Lớp Tauri: giữ thư viện trong bộ nhớ, mọi thay đổi đi qua `update` (lưu trước, đổi trạng thái sau).
use crate::model::*;
use crate::store::Store;
use crate::{ai, index, web};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

pub struct AppState {
    store: Store,
    library: Library,
    /// Có giá trị khi đang ở chế độ dữ liệu mẫu: thư viện thật được giữ lại, không ghi xuống đĩa.
    personal: Option<Library>,
    queue_status: String,
    load_error: Option<String>,
    /// Chỉ mục tìm kiếm và `index_revision` lúc dựng nó.
    search: Option<(u64, crate::search::Search)>,
    /// Tăng mỗi khi dữ liệu hiện trên giao diện đổi (thư viện, hàng chờ, chế độ mẫu). Là nguồn duy nhất của `stamp`.
    revision: u64,
    /// Tăng khi tài liệu hoặc danh mục đổi, tức là khi chỉ mục tìm kiếm cần dựng lại.
    index_revision: u64,
}

type Shared<'a> = State<'a, Mutex<AppState>>;

/// Đoạn trích hiện trên thẻ: ghi chú, không có thì văn bản trích xuất, không có thì tóm tắt; 600 ký tự đầu.
const CARD_EXCERPT: usize = 600;
fn card_excerpt(d: &Document) -> String {
    [d.notes.as_str(), d.indexed_text.as_str(), d.summary.as_deref().unwrap_or("")].into_iter()
        .find(|s| !s.is_empty()).unwrap_or("").chars().take(CARD_EXCERPT).collect()
}

impl AppState {
    fn update(&mut self, mutate: impl FnOnce(&mut Library) -> Res<()>) -> Res<()> {
        let mut next = self.library.clone();
        mutate(&mut next)?;
        next.normalize();
        // Luật tự gán chạy một lần khi tài liệu vào thư viện (UI, nhập tệp, hàng chờ MCP).
        let fresh: Vec<Uuid> = next.documents.iter().filter(|d| !self.library.documents.iter().any(|o| o.id == d.id)).map(|d| d.id).collect();
        for id in fresh { next.auto_assign(id); }
        if self.personal.is_none() { self.store.save_library(&next)?; }
        // shortcut: cập nhật không đổi gì vẫn tăng revision (giao diện vẽ lại một lần thừa); so cả Library cần thêm PartialEq cho nhiều kiểu.
        if next.documents != self.library.documents || next.catalog != self.library.catalog { self.index_revision += 1; }
        self.revision += 1;
        self.library = next;
        Ok(())
    }

    /// Mọi chỗ ghi vào `library`, `queue_status` hay `personal` ngoài `update` phải gọi hàm này.
    fn touch(&mut self, index: bool) {
        self.revision += 1;
        if index { self.index_revision += 1; }
    }

    fn set_queue_status(&mut self, status: String) {
        if self.queue_status != status { self.queue_status = status; self.touch(false); }
    }

    /// Đổi khi dữ liệu hiện trên giao diện đổi; lượt hỏi 3 giây dùng để khỏi gửi lại cả thư viện.
    fn stamp(&self) -> String { format!("{:x}", self.revision) }

    /// Văn bản trích xuất của tài liệu có thể dài hàng trăm KB nên không đi sang giao diện: thẻ nhận `excerpt` và `hasText`,
    /// văn bản đầy đủ lấy theo yêu cầu qua `document_text`. Văn bản được lấy tạm ra khỏi tài liệu (không sao chép), rồi trả lại ngay.
    fn snapshot(&mut self) -> Value {
        let cards: Vec<(String, bool)> = self.library.documents.iter().map(|d| (card_excerpt(d), !d.indexed_text.is_empty())).collect();
        let texts: Vec<String> = self.library.documents.iter_mut().map(|d| std::mem::take(&mut d.indexed_text)).collect();
        let mut library = serde_json::to_value(&self.library).unwrap_or_default();
        for (d, text) in self.library.documents.iter_mut().zip(texts) { d.indexed_text = text; }
        for (doc, (excerpt, has_text)) in library["documents"].as_array_mut().into_iter().flatten().zip(cards) {
            if let Some(o) = doc.as_object_mut() {
                o.remove("indexedText");
                o.insert("excerpt".into(), json!(excerpt));
                o.insert("hasText".into(), json!(has_text));
            }
        }
        let l = &self.library;
        let ids = |docs: Vec<&Document>| docs.iter().map(|d| d.id).collect::<Vec<_>>();
        json!({
            "library": library, "active": l.active(), "cleanup": ids(l.cleanup()),
            "sample": self.personal.is_some(), "queueStatus": self.queue_status, "loadError": self.load_error,
            "kinds": Kind::ALL.iter().map(|k| k.label()).collect::<Vec<_>>(), "reviewer": reviewer_name(),
            "grillPrompts": GRILL_PROMPTS, "folder": self.store.folder, "tagColors": crate::catalog::TAG_COLORS,
            "aiAuto": l.ai_auto != Some(false), "aiHost": ai::base_url(), "aiOnDevice": ai::on_device(), "version": env!("CARGO_PKG_VERSION"), "nextCode": l.next_requirement_code(),
            "stamp": self.stamp(),
        })
    }

    /// Nhập hàng chờ do MCP server ghi. Lưu library.json trước, chuyển mục sang processed sau.
    fn import_queue(&mut self) -> Vec<Uuid> {
        if self.load_error.is_some() { return vec![]; }
        let (items, broken) = self.store.items(&self.store.pending());
        if self.personal.is_some() {
            self.set_queue_status(if items.is_empty() { String::new() } else { format!("{} mục đang chờ, thoát chế độ mẫu để nhập", items.len()) });
            return vec![];
        }
        let mut result = crate::store::ImportResult::default();
        let mut errors = vec![];
        if !items.is_empty() {
            let store = self.store.clone();
            if let Err(e) = self.update(|l| { result = store.apply(&items, l); Ok(()) }) { errors.push(e); }
            else { self.store.mark_processed(&result.done, &items); }
        }
        let waiting = items.len() - result.done.iter().collect::<std::collections::HashSet<_>>().len();
        let mut parts: Vec<String> = if waiting > 0 { vec![format!("{waiting} mục chờ nhập")] } else { vec![] };
        parts.extend(broken.iter().map(|b| format!("ERR-ING-001 · Không đọc được mục {b}. Mục được giữ lại.")));
        parts.extend(result.failed);
        parts.extend(errors);
        self.set_queue_status(parts.join(" · "));
        result.done
    }
}

pub fn load() -> AppState {
    let store = Store::standard();
    let mut state = AppState { store: store.clone(), library: Library::default(), personal: None, queue_status: String::new(), load_error: None, search: None, revision: 0, index_revision: 0 };
    let loaded = store.open(&reviewer_name());
    match loaded { Ok(l) => state.library = l, Err(e) => state.load_error = Some(e) }
    state
}

/// Đọc nội dung tệp ở luồng nền rồi ghi kết quả; UI thấy qua lần làm mới kế tiếp.
fn start_indexing(app: &AppHandle, ids: Vec<Uuid>) {
    let app = app.clone();
    std::thread::spawn(move || {
        for &id in &ids {
            let shared = app.state::<Mutex<AppState>>();
            // Tệp thì đọc nội dung tệp; tài liệu chỉ có liên kết thì đọc chữ của trang.
            let source = {
                let s = shared.lock().unwrap();
                s.library.documents.iter().find(|d| d.id == id && d.ocr_status.as_deref() == Some(index::WAITING))
                    .and_then(|d| d.file.as_ref().map(|f| Ok(s.store.resolve(f))).or_else(|| d.link.clone().map(Err)))
            };
            let Some(source) = source else { continue };
            let (text, status) = match source {
                // Lỗi bên trong thư viện đọc PDF / OCR không được làm kẹt tài liệu ở "Đang chờ đọc" và chặn các tệp sau.
                Ok(path) => std::panic::catch_unwind(|| index::read(&path))
                    .unwrap_or_else(|_| (String::new(), "Không đọc được tệp: lỗi khi đọc nội dung".into())),
                Err(url) => match web::fetch(&url) {
                    Ok(text) => (text, web::DONE.into()),
                    Err(e) => (String::new(), format!("{} · {e}", web::FAILED)),
                },
            };
            let mut s = shared.lock().unwrap();
            let failed = status.starts_with("Không") || status.contains("chưa đọc được");
            crate::log::write(&s.store.folder, "index", Some(&id.to_string()), failed.then_some("lỗi"));
            let _ = s.update(|l| {
                if let Some(d) = l.documents.iter_mut().find(|d| d.id == id) { d.indexed_text = text; d.ocr_status = Some(status); }
                l.auto_assign(id); // có nội dung tệp rồi mới khớp được luật theo nội dung
                Ok(())
            });
        }
        auto_classify(&app, &ids);
    });
}

/// `known` là dấu của lần nhận trước; dữ liệu chưa đổi thì trả null.
// `(async)`: chạy ngoài luồng chính, để lúc đọc ghi hay học tag cửa sổ không bị đứng.
#[tauri::command(async)]
pub fn snapshot(app: AppHandle, state: Shared, known: Option<String>) -> Value {
    let mut s = state.lock().unwrap();
    let done = s.import_queue();
    if !done.is_empty() { start_indexing(&app, done); }
    if known.is_some_and(|k| k == s.stamp()) { return Value::Null; }
    s.snapshot()
}

#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    SelectProject { id: Uuid },
    AddProject { name: String },
    SetSections { text: String },
    MoveRequirement { code: String, section: String },
    Propose { code: String, content: String, reason: String, source: Option<Uuid>, note: String },
    Approve { id: Uuid, target: Option<String>, section: Option<String>, expected: Option<String> },
    Reject { id: Uuid },
    SaveDocument { id: Option<Uuid>, title: String, kind: String, notes: String, tag_ids: Vec<u32>,
                   correspondent: Option<u32>, requirements: Vec<String>,
                   speaker: Option<String>, recorded_by: Option<String>, received_at: Option<f64>, file: Option<String>,
                   #[serde(default)] project: Option<Uuid>, #[serde(default)] link: Option<String> },
    MarkClassified { id: Uuid },
    SetTags { id: Uuid, tag_ids: Vec<u32>, #[serde(default)] new_tag: Option<String> },
    TagMany { ids: Vec<Uuid>, #[serde(default)] tag_id: Option<u32>, #[serde(default)] new_tag: Option<String> },
    ClassifyMany { ids: Vec<Uuid> },
    SetProject { id: Uuid, project: Option<Uuid> },
    ApplyFindings { source: Uuid, items: Vec<crate::model::Applied>, #[serde(default)] questions: Vec<String> },
    DropQuestion { id: Uuid, text: String },
    AppendReply { id: Uuid, text: String },
    Unfollow { id: Uuid },
    ToggleArchive { id: Uuid },
    DeleteDocument { id: Uuid },
    Reindex { id: Uuid },
    AcceptSuggestion { id: Uuid, tag_ids: Vec<u32>, correspondent: Option<u32>, kind: Option<String>, requirements: Vec<String>, summary: String,
                       #[serde(default)] project: Option<Uuid>, #[serde(default)] new_tags: Vec<String> },
    SetAiAuto { on: bool },
    SaveTag { id: Option<u32>, name: String, parent: Option<u32>, rule: crate::catalog::Rule, #[serde(default)] color: Option<String> },
    SaveView { view: SavedView },
    DeleteView { id: Uuid },
    DeleteTag { id: u32 },
    SaveCorrespondent { id: Option<u32>, name: String, rule: crate::catalog::Rule },
    DeleteCorrespondent { id: u32 },
    SetKindRule { kind: String, rule: crate::catalog::Rule },
    RecordReview { draft: GrillDraft, propose: bool },
    ShowSample,
    ExitSample,
}

/// AI tự chạy (người dùng chưa xem gợi ý): không đổi loại tài liệu người dùng đã chọn.
pub(crate) fn accept_auto(l: &mut Library, id: Uuid, mut x: ai::Suggestion) -> Res<()> {
    if l.documents.iter().any(|d| d.id == id && d.kind != Kind::Reference) { x.kind = None; }
    accept(l, id, x)
}

/// Nhận gợi ý AI vào tài liệu: thêm tag và REQ, điền nguồn, loại, tóm tắt; gán Project nếu tài liệu chưa có.
pub(crate) fn accept(l: &mut Library, id: Uuid, x: ai::Suggestion) -> Res<()> {
    let current = l.documents.iter().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?.project;
    let project = current.or(x.project.filter(|p| l.projects.iter().flatten().any(|q| q.id == *p)));
    let requirements = known_requirements(l, project, x.requirements);
    let d = l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
    d.project = project;
    merge(&mut d.tag_ids, x.tag_ids); // tag lệch Project bị normalize() bỏ
    let added = add_ai_tags(l, project, &x.new_tags);
    let d = l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
    merge(&mut d.tag_ids, added);
    merge(&mut d.requirements, requirements);
    if x.correspondent.is_some() { d.correspondent = x.correspondent; }
    if let Some(k) = x.kind.as_deref().and_then(Kind::from_label) { d.kind = k; }
    d.summary = Some(x.summary).filter(|s| !s.is_empty()).or(d.summary.take());
    Ok(())
}

/// Tạo tag AI đề xuất: con của tag gốc Project (tag chung nếu tài liệu chưa có Project), luật Auto để học dần,
/// đánh dấu "AI tạo". Tên đã có trong phạm vi Project thì dùng lại tag đó.
fn add_ai_tags(l: &mut Library, project: Option<Uuid>, names: &[String]) -> Vec<u32> {
    use crate::catalog::{Algorithm, Rule};
    let mut c = l.catalog();
    let root = c.tags.iter().find(|t| project.is_some() && t.project == project).map(|t| t.id);
    let mut ids = vec![];
    for name in names.iter().take(ai::MAX_NEW_TAGS) {
        let found = c.in_scope(project).iter().find(|t| t.name.to_lowercase() == name.to_lowercase()).map(|t| t.id);
        let id = match found {
            Some(id) => id,
            None => match c.save_tag(None, name, root, Rule { algorithm: Algorithm::Auto, ..Rule::default() }) {
                Ok(id) => { if let Some(t) = c.tags.iter_mut().find(|t| t.id == id) { t.ai = true; } id }
                Err(_) => continue,
            },
        };
        ids.push(id);
    }
    l.catalog = Some(c);
    ids
}

/// Danh mục cho AI chọn. Tài liệu chưa gán Project: mọi tag và danh sách Project để AI gợi ý luôn Project.
fn choices(l: &Library, doc: &Document) -> ai::Choices {
    let c = l.catalog();
    let requirements = l.projects.iter().flatten().find(|p| Some(p.id) == doc.project)
        .map(|p| p.requirements.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    let tags = if doc.project.is_some() { c.in_scope(doc.project) } else { c.tags.iter().collect() };
    ai::Choices {
        tags: tags.iter().map(|t| (t.id, c.path(t.id))).collect(),
        correspondents: c.correspondents.iter().map(|x| (x.id, x.name.clone())).collect(),
        requirements,
        projects: if doc.project.is_some() { vec![] } else { l.projects.iter().flatten().map(|p| (p.id, p.name.clone())).collect() },
    }
}

/// AI tự phân loại tài liệu mới ở Hộp thư đến (bật mặc định, tắt ở Danh mục). Chạy sau khi đọc xong nội dung,
/// mỗi tài liệu một lần; kết quả và lỗi ghi vào `ai_note`. Không giữ khoá trong lúc gọi AI.
fn auto_classify(app: &AppHandle, ids: &[Uuid]) {
    let shared = app.state::<Mutex<AppState>>();
    let wanted = |s: &AppState, id: Uuid| s.personal.is_none() && s.library.ai_auto != Some(false)
        && s.library.documents.iter().any(|d| d.id == id && d.inbox == Some(true) && d.ai_note.is_none() && d.ocr_status.as_deref() != Some(index::WAITING));
    let ids: Vec<Uuid> = { let s = shared.lock().unwrap(); ids.iter().copied().filter(|&id| wanted(&s, id)).collect() };
    if ids.is_empty() || !ai::available() { return; }
    for id in ids {
        read_with_ai(app, &[id], AI_READ_TIMEOUT);
        let job = {
            let s = shared.lock().unwrap();
            s.library.documents.iter().find(|d| d.id == id && wanted(&s, id)).map(|d| (d.clone(), choices(&s.library, d)))
        };
        let Some((doc, choices)) = job else { continue };
        let result = ai::suggest(&doc, &choices);
        let mut s = shared.lock().unwrap();
        if !wanted(&s, id) { continue; }
        let _ = s.update(|l| {
            let note = match result {
                Ok(x) => { accept_auto(l, id, x)?; "Đã phân loại bằng AI. Kiểm lại trước khi đánh dấu đã phân loại.".to_string() }
                Err(e) => format!("AI chưa phân loại được: {e}"),
            };
            if let Some(d) = l.documents.iter_mut().find(|d| d.id == id) { d.ai_note = Some(note); }
            Ok(())
        });
    }
}

/// Chỉ giữ mã REQ có trong Project của tài liệu.
fn known_requirements(l: &Library, project: Option<Uuid>, codes: Vec<String>) -> Vec<String> {
    let reqs = l.projects.iter().flatten().find(|p| Some(p.id) == project).map(|p| &p.requirements);
    let mut out: Vec<String> = codes.into_iter().map(|c| c.trim().to_uppercase()).filter(|c| reqs.is_some_and(|r| r.contains_key(c))).collect();
    out.dedup();
    out
}

fn merge<T: PartialEq>(cur: &mut Option<Vec<T>>, add: Vec<T>) {
    let mut all = cur.take().unwrap_or_default();
    for x in add { if !all.contains(&x) { all.push(x); } }
    *cur = Some(all).filter(|v| !v.is_empty());
}

fn copy_into_library(store: &Store, id: Uuid, source: &str) -> Res<String> {
    let path = std::path::PathBuf::from(source);
    if !path.is_file() { return Err("Chọn tệp thường để nhập vào thư viện.".into()); }
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    std::fs::create_dir_all(store.files()).map_err(|e| e.to_string())?;
    let name = format!("{}{ext}", id.to_string().to_uppercase());
    std::fs::copy(&path, store.files().join(&name)).map_err(|e| e.to_string())?;
    Ok(format!("Files/{name}"))
}

#[tauri::command(async)]
pub fn act(app: AppHandle, state: Shared, action: Action) -> Result<Value, String> {
    let (op, id) = crate::log::describe(&action);
    let folder = state.lock().unwrap().store.folder.clone();
    let result = act_inner(app, state, action);
    crate::log::write(&folder, &op, id.as_deref(), result.as_ref().err().map(String::as_str));
    result
}

fn act_inner(app: AppHandle, state: Shared, action: Action) -> Result<Value, String> {
    let mut s = state.lock().unwrap();
    let reviewer = reviewer_name();
    let store = s.store.clone();
    let mut index_ids = vec![];
    match action {
        Action::SelectProject { id } => {
            if s.personal.is_some() { s.library.active_project = Some(id); s.touch(false); }
            else { s.update(|l| { l.active_project = Some(id); Ok(()) })?; }
        }
        Action::AddProject { name } => s.update(|l| l.add_project(&name))?,
        Action::SetSections { text } => s.update(|l| l.set_sections(&text.lines().map(String::from).collect::<Vec<_>>(), &reviewer))?,
        Action::MoveRequirement { code, section } => s.update(|l| l.move_requirement(&code, &section, &reviewer))?,
        Action::Propose { code, content, reason, source, note } => s.update(|l| l.propose(&code, &content, &reason, source, &note, "ui"))?,
        Action::Approve { id, target, section, expected } =>
            s.update(|l| l.approve(id, target.as_deref(), section.as_deref(), expected.as_deref(), &reviewer))?,
        Action::Reject { id } => s.update(|l| { l.reject(id); Ok(()) })?,
        Action::SaveDocument { id, title, kind, notes, tag_ids, correspondent, requirements, speaker, recorded_by, received_at, file, project, link } => {
            if title.trim().is_empty() { return Err("Nhập tên tài liệu.".into()); }
            let link = crate::model::clean_link(link.as_deref().unwrap_or(""))?;
            if project.is_some_and(|p| !s.library.projects.iter().flatten().any(|x| x.id == p)) { return Err("Không tìm thấy Project.".into()); }
            let kind = Kind::from_label(&kind).ok_or("Loại tài liệu không hợp lệ.")?;
            if kind == Kind::Verbal && speaker.as_deref().unwrap_or("").trim().is_empty() {
                return Err("Nhập người nói cho ghi nhận lời nói.".into());
            }
            let verbal = |d: &mut Document| if kind == Kind::Verbal {
                d.speaker = speaker.as_ref().map(|x| x.trim().to_string());
                d.recorded_by = recorded_by.as_ref().map(|x| x.trim().to_string());
                d.received_at = received_at; // receivedAt dùng chung cho ngày nhận email và thời điểm nói
            };
            if let Some(id) = id {
                let mut refetch = false;
                let s_personal_off = s.personal.is_none();
                s.update(|l| {
                    // Đổi Project: REQ của Project cũ bị bỏ ở đây, tag của Project cũ bị bỏ ở normalize().
                    let requirements = Some(known_requirements(l, project, requirements)).filter(|r| !r.is_empty());
                    let d = l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
                    let link_changed = d.link != link;
                    d.title = title.trim().into(); d.kind = kind; d.notes = notes; verbal(d); d.project = project; d.link = link;
                    // Tài liệu không có tệp: chữ trích ra chỉ đến từ trang liên kết, nên đổi liên kết thì đọc lại hoặc bỏ chữ cũ.
                    if link_changed && d.file.is_none() && s_personal_off {
                        if d.link.is_some() { d.ocr_status = Some(index::WAITING.into()); refetch = true; }
                        else if d.ocr_status.as_deref().is_some_and(|x| x.starts_with(web::DONE) || x.starts_with(web::FAILED)) { d.indexed_text.clear(); d.ocr_status = None; }
                    }
                    d.tag_ids = Some(tag_ids); d.correspondent = correspondent; d.requirements = requirements;
                    Ok(())
                })?;
                if refetch { index_ids.push(id); }
            } else {
                if s.personal.is_some() && file.is_some() { return Err("Thoát dữ liệu mẫu trước khi nhập tệp.".into()); }
                let mut doc = Document::new(title.trim(), kind, &notes);
                doc.inbox = Some(true);
                doc.project = project;
                doc.link = link;
                doc.channel = Some(if file.is_some() { "Tệp" } else { "Ghi chú" }.into());
                doc.tag_ids = Some(tag_ids);
                doc.correspondent = correspondent;
                doc.requirements = Some(known_requirements(&s.library, doc.project, requirements)).filter(|r| !r.is_empty());
                verbal(&mut doc);
                if let Some(file) = file {
                    doc.file = Some(copy_into_library(&store, doc.id, &file)?);
                    doc.ocr_status = Some(index::WAITING.into());
                }
                if doc.file.is_none() && doc.link.is_some() && s.personal.is_none() { doc.ocr_status = Some(index::WAITING.into()); }
                index_ids.push(doc.id); // ghi chú không có tệp: start_indexing bỏ qua bước đọc, chỉ chạy AI tự phân loại
                let saved = doc.file.clone();
                if let Err(e) = s.update(|l| { l.documents.push(doc); Ok(()) }) {
                    if let Some(f) = saved { let _ = std::fs::remove_file(store.resolve(&f)); }
                    return Err(e);
                }
            }
        }
        Action::MarkClassified { id } => s.update(|l| l.mark_classified(id))?,
        Action::SetTags { id, tag_ids, new_tag } => s.update(|l| l.set_tags(id, tag_ids, new_tag.as_deref()))?,
        Action::TagMany { ids, tag_id, new_tag } => s.update(|l| l.tag_many(&ids, tag_id, new_tag.as_deref()))?,
        Action::SetProject { id, project } => s.update(|l| {
            if project.is_some_and(|p| !l.projects.iter().flatten().any(|x| x.id == p)) { return Err("Không tìm thấy Project.".into()); }
            // REQ của Project cũ bị bỏ ở đây, tag của Project cũ bị bỏ ở normalize().
            let codes = l.documents.iter().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?.requirements.clone().unwrap_or_default();
            let codes = Some(known_requirements(l, project, codes)).filter(|r| !r.is_empty());
            let d = l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
            d.project = project; d.requirements = codes;
            Ok(())
        })?,
        Action::ApplyFindings { source, items, questions } => s.update(|l| l.apply_findings(source, &items, &questions, &reviewer))?,
        Action::DropQuestion { id, text } => s.update(|l| l.drop_question(id, &text))?,
        Action::AppendReply { id, text } => s.update(|l| l.append_reply(id, &text))?,
        Action::Unfollow { id } => s.update(|l| {
            l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?.seen = None;
            Ok(())
        })?,
        Action::ClassifyMany { ids } => s.update(|l| ids.iter().try_for_each(|&id| l.mark_classified(id)))?,
        Action::ToggleArchive { id } => s.update(|l| {
            let cited = l.changes.iter().any(|c| c.source == id && !c.rejected);
            let d = l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
            if !d.archived && cited { return Err("Tài liệu đang được dẫn nguồn trong sổ thay đổi.".into()); }
            d.archived = !d.archived;
            Ok(())
        })?,
        Action::DeleteDocument { id } => {
            let mut file = None;
            s.update(|l| { file = l.delete_document(id)?; Ok(()) })?;
            // Tệp đã chép vào thư viện thì xoá theo; tệp gốc của người dùng không bị đụng tới.
            if let Some(f) = file { let _ = std::fs::remove_file(s.store.resolve(&f)); }
        }
        Action::Reindex { id } => {
            s.update(|l| {
                if let Some(d) = l.documents.iter_mut().find(|d| d.id == id) { d.ocr_status = Some(index::WAITING.into()); }
                Ok(())
            })?;
            index_ids.push(id);
        }
        Action::AcceptSuggestion { id, tag_ids, correspondent, kind, requirements, summary, project, new_tags } => s.update(|l| {
            accept(l, id, ai::Suggestion { tag_ids, tags: vec![], correspondent, correspondent_name: None, kind, requirements, summary, project, project_name: None, new_tags })
        })?,
        Action::SetAiAuto { on } => s.update(|l| { l.ai_auto = Some(on); Ok(()) })?,
        Action::SaveTag { id, name, parent, rule, color } => s.update(|l| {
            if color.as_deref().is_some_and(|c| !crate::catalog::TAG_COLORS.contains(&c)) { return Err("Màu tag không hợp lệ.".into()); }
            let mut c = l.catalog();
            let id = c.save_tag(id, &name, parent, rule)?;
            if let Some(t) = c.tags.iter_mut().find(|t| t.id == id) { t.color = color; }
            l.catalog = Some(c);
            Ok(())
        })?,
        Action::SaveView { mut view } => s.update(|l| {
            view.name = view.name.trim().to_string();
            if view.name.is_empty() { return Err("Nhập tên bộ lọc.".into()); }
            if !["inbox", "library"].contains(&view.screen.as_str()) { return Err("Bộ lọc chỉ lưu cho Hộp thư đến hoặc Thư viện.".into()); }
            if l.views.iter().any(|v| v.id != view.id && v.name.to_lowercase() == view.name.to_lowercase()) { return Err(format!("Đã có bộ lọc {}.", view.name)); }
            match l.views.iter_mut().find(|v| v.id == view.id) { Some(v) => *v = view, None => l.views.push(view) }
            Ok(())
        })?,
        Action::DeleteView { id } => s.update(|l| { l.views.retain(|v| v.id != id); Ok(()) })?,
        Action::DeleteTag { id } => s.update(|l| l.delete_tag(id))?,
        Action::SaveCorrespondent { id, name, rule } => s.update(|l| {
            let mut c = l.catalog(); c.save_correspondent(id, &name, rule)?; l.catalog = Some(c); Ok(())
        })?,
        Action::DeleteCorrespondent { id } => s.update(|l| { l.delete_correspondent(id); Ok(()) })?,
        Action::SetKindRule { kind, rule } => s.update(|l| {
            let kind = Kind::from_label(&kind).ok_or("Loại tài liệu không hợp lệ.")?;
            let mut c = l.catalog(); c.set_kind_rule(kind, rule)?; l.catalog = Some(c); Ok(())
        })?,
        Action::RecordReview { draft, propose } => s.update(|l| l.record_review(&draft, propose))?,
        Action::ShowSample => {
            let mut sample = Library::sample()?;
            sample.normalize();
            let real = std::mem::replace(&mut s.library, sample);
            s.personal.get_or_insert(real);
            s.touch(true);
        }
        Action::ExitSample => if let Some(real) = s.personal.take() { s.library = real; s.touch(true); },
    }
    if !index_ids.is_empty() { start_indexing(&app, index_ids); }
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn import_files(app: AppHandle, project: Option<Uuid>, to_library: Option<bool>) -> Result<Value, String> {
    let picked = app.dialog().file().blocking_pick_files().unwrap_or_default();
    import_paths(app, picked.into_iter().filter_map(|f| f.into_path().ok()).collect(), project, None, to_library == Some(true))
}

/// Đường dẫn của lần kéo thả gần nhất. Chỉ cửa sổ ghi vào đây, nên giao diện không tự chọn được tệp bất kỳ để nhập.
#[derive(Default)]
pub struct Dropped(Mutex<Vec<std::path::PathBuf>>);

#[tauri::command]
pub async fn import_dropped(app: AppHandle, project: Option<Uuid>, tag: Option<String>, to_library: Option<bool>) -> Result<Value, String> {
    let paths = std::mem::take(&mut *app.state::<Dropped>().0.lock().unwrap());
    import_paths(app, paths, project, tag, to_library == Some(true))
}

/// Chọn thư mục để nhập. Đường dẫn giữ ở Rust như khi kéo thả; giao diện chỉ nhận tên để đề xuất làm tag.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    let path = app.dialog().file().blocking_pick_folder()?.into_path().ok()?;
    let name = path.file_name()?.to_string_lossy().to_string();
    *app.state::<Dropped>().0.lock().unwrap() = vec![path];
    Some(name)
}

/// Chặn chọn nhầm cả ổ đĩa hay thư mục nhà.
const MAX_FOLDER_FILES: usize = 500;

/// Mọi tệp trong thư mục, kèm tên các thư mục con dẫn tới nó. Bỏ tệp ẩn, tệp khoá của Office và liên kết tượng trưng (tránh vòng lặp).
// shortcut: gói dạng thư mục của macOS (.pages, .app) bị duyệt như thư mục thường; bỏ qua theo đuôi nếu gặp.
fn walk(root: &std::path::Path) -> Result<Vec<(std::path::PathBuf, Vec<String>)>, String> {
    let (mut out, mut queue) = (vec![], vec![(root.to_path_buf(), Vec::<String>::new())]);
    while let Some((dir, names)) = queue.pop() {
        let fail = |e: std::io::Error| format!("{} · {e}", dir.display());
        for entry in std::fs::read_dir(&dir).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.starts_with("~$") { continue; }
            let kind = entry.file_type().map_err(fail)?;
            if kind.is_dir() {
                queue.push((entry.path(), [names.clone(), vec![name]].concat()));
            } else if kind.is_file() {
                if out.len() == MAX_FOLDER_FILES { return Err(format!("Thư mục có hơn {MAX_FOLDER_FILES} tệp, chọn thư mục nhỏ hơn.")); }
                out.push((entry.path(), names.clone()));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Thư mục trong `paths` được nhập cả cây: tag gốc là `tag` (mặc định tên thư mục), thư mục con thành tag con.
/// Tệp từ thư mục, hoặc nhập khi đang ở Thư viện, vào thẳng Thư viện; tệp lẻ còn lại chờ quyết định ở Hộp thư đến.
fn import_paths(app: AppHandle, paths: Vec<std::path::PathBuf>, project: Option<Uuid>, tag: Option<String>, to_library: bool) -> Result<Value, String> {
    let state = app.state::<Mutex<AppState>>();
    let mut s = state.lock().unwrap();
    if s.personal.is_some() { return Err("Thoát dữ liệu mẫu trước khi nhập tệp.".into()); }
    let project = project.filter(|p| s.library.projects.iter().flatten().any(|x| x.id == *p));
    let (mut ids, mut failures, mut files, mut docs) = (vec![], vec![], vec![], vec![]);
    for path in paths {
        if !path.is_dir() { files.push((path, None)); continue; }
        let root = tag.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(String::from)
            .unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().to_string());
        match walk(&path) {
            Ok(found) if found.is_empty() => failures.push(format!("{root} · Thư mục không có tệp nào.")),
            Ok(found) => files.extend(found.into_iter().map(|(p, sub)| (p, Some([vec![root.clone()], sub].concat())))),
            Err(e) => failures.push(e),
        }
    }
    let room = crate::catalog::MAX_DEPTH - usize::from(project.is_some());
    let deep = files.iter().filter(|(_, f)| f.as_ref().is_some_and(|f| f.len() > room)).count();
    for (path, folders) in files {
        let title = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let mut doc = Document::new(&title, Kind::Reference, "");
        doc.inbox = Some(folders.is_none() && !to_library);
        doc.project = project;
        doc.channel = Some("Tệp".into());
        // Tệp ghi âm là ghi nhận lời nói: loại và kênh đặt sẵn, nội dung chép lời ở nền.
        if path.extension().is_some_and(|e| ai::AUDIO_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str())) {
            doc.kind = Kind::Verbal;
            doc.channel = Some("Ghi âm".into());
        }
        match copy_into_library(&s.store, doc.id, &path.to_string_lossy()) {
            Ok(f) => {
                doc.file = Some(f);
                doc.ocr_status = Some(index::WAITING.into());
                docs.push((doc, folders));
            }
            Err(e) => failures.push(format!("{title} · {e}")),
        }
    }
    // Lưu một lần cho cả đợt: thư mục vài trăm tệp không ghi library.json vài trăm lần.
    if !docs.is_empty() {
        let added: Vec<Uuid> = docs.iter().map(|(d, _)| d.id).collect();
        match s.update(|l| {
            for (mut doc, folders) in docs {
                if let Some(names) = folders { doc.tag_ids = Some(l.folder_tags(project, &names)).filter(|v| !v.is_empty()); }
                l.documents.push(doc);
            }
            Ok(())
        }) {
            Ok(()) => ids = added,
            Err(e) => failures.push(e),
        }
    }
    if deep > 0 && !ids.is_empty() { failures.push(format!("{deep} tệp nằm sâu hơn {room} tầng thư mục, được gắn tag của tầng thứ {room}.")); }
    start_indexing(&app, ids.clone());
    let mut snap = s.snapshot();
    snap["imported"] = json!(ids);
    if !failures.is_empty() { snap["error"] = json!(failures.join("\n")); }
    Ok(snap)
}

/// Bản ghi âm từ micro: giao diện gửi nguyên byte (header `ext`, `project`); lưu tạm rồi nhập như tệp ghi âm thường.
#[tauri::command]
pub async fn import_recording(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Value, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("Không nhận được bản ghi âm.".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ext = header("ext");
    if !["mp4", "webm", "ogg", "m4a", "wav"].contains(&ext.as_str()) { return Err("Định dạng ghi âm không được hỗ trợ.".into()); }
    if bytes.is_empty() { return Err("Bản ghi âm trống.".into()); }
    if bytes.len() as u64 > ai::MAX_AUDIO_BYTES { return Err("Bản ghi âm lớn hơn 25 MB, API chép lời không nhận. Ghi ngắn hơn.".into()); }
    let dir = std::env::temp_dir().join(format!("product-library-recording-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("Ghi âm {}.{ext}", chrono::Local::now().format("%Y-%m-%d %H.%M")));
    let result = std::fs::write(&path, bytes).map_err(|e| e.to_string())
        .and_then(|_| import_paths(app, vec![path], Uuid::parse_str(&header("project")).ok(), None, false));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[tauri::command]
pub async fn pick_file(app: AppHandle) -> Option<String> {
    app.dialog().file().blocking_pick_file().and_then(|f| f.into_path().ok()).map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn export_markdown(app: AppHandle, name: String, markdown: String) -> Result<bool, String> {
    let Some(path) = app.dialog().file().set_file_name(&name).blocking_save_file().and_then(|f| f.into_path().ok()) else { return Ok(false) };
    std::fs::write(path, markdown).map_err(|e| e.to_string())?;
    Ok(true)
}

fn document_path(state: &Shared, id: Uuid) -> Res<std::path::PathBuf> {
    let s = state.lock().unwrap();
    let d = s.library.documents.iter().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
    Ok(s.store.resolve(d.file.as_ref().ok_or("Tài liệu không có tệp gốc.")?))
}

#[tauri::command]
pub fn open_original(state: Shared, id: Uuid) -> Result<(), String> {
    tauri_plugin_opener::open_path(document_path(&state, id)?, None::<&str>).map_err(|_| "Không mở được tệp gốc.".into())
}

/// Tệp xem trước (PDF, ảnh) trả dạng byte; UI dựng blob URL. Bỏ qua tệp quá 25 MB.
#[tauri::command(async)]
pub fn preview_bytes(state: Shared, id: Uuid) -> Result<tauri::ipc::Response, String> {
    let path = document_path(&state, id)?;
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX) > 25_000_000 { return Err("Tệp quá lớn để xem trước.".into()); }
    Ok(tauri::ipc::Response::new(std::fs::read(path).map_err(|e| e.to_string())?))
}

/// Tìm toàn văn; chỉ mục dựng lại khi dữ liệu đổi. Trả id theo độ liên quan và gợi ý hoàn tất từ cuối.
#[tauri::command(async)]
pub fn search(state: Shared, query: String) -> Result<crate::search::Hits, String> {
    let mut s = state.lock().unwrap();
    if s.search.as_ref().map(|x| x.0) != Some(s.index_revision) {
        let index = crate::search::Search::build(&s.library).map_err(|e| format!("Không dựng được chỉ mục tìm kiếm: {e}"))?;
        s.search = Some((s.index_revision, index));
    }
    s.search.as_ref().unwrap().1.find(&query).map_err(|e| e.to_string())
}

/// Ảnh nhỏ trang đầu cho thẻ tài liệu (PDF, ảnh). Chạy nền vì dựng PDF mất vài trăm ms.
#[tauri::command]
pub async fn thumbnail(state: Shared<'_>, id: Uuid) -> Result<tauri::ipc::Response, String> {
    let path = document_path(&state, id)?;
    blocking(move || index::thumbnail(&path)).await.map(tauri::ipc::Response::new)
}

#[tauri::command]
pub fn handoff_preview(state: Shared, focus: String, notes: String, documents: Vec<Uuid>, changes: Vec<Uuid>) -> Result<String, String> {
    render_handoff(&state.lock().unwrap().library, &focus, &notes, &documents, &changes, chrono::Local::now())
}

#[tauri::command]
pub fn handoff_save(markdown: String) -> Result<String, String> {
    write_handoff(&markdown, &std::env::temp_dir()).map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn redact_text(text: String) -> String { redact(&text) }

// AI qua API OpenAI-compatible: chạy ở luồng blocking để không chặn UI.

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Văn bản trích xuất của một tài liệu (đủ, hoặc `limit` ký tự đầu), cho màn chi tiết và màn rà soát.
#[tauri::command]
pub fn document_text(state: Shared, id: Uuid, limit: Option<usize>) -> Result<String, String> {
    let s = state.lock().unwrap();
    let d = s.library.documents.iter().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
    Ok(match limit { Some(n) => d.indexed_text.chars().take(n).collect(), None => d.indexed_text.clone() })
}

/// So các đoạn của `source` với bản cũ. `base`: bỏ trống = tự chọn trong `candidates`, "" = không so, còn lại là id bản cũ.
/// Sao chép tài liệu cần dùng rồi tính ngoài khoá chung, nên so sánh tài liệu dài không làm giao diện đứng.
#[tauri::command]
pub async fn compare_passages(state: Shared<'_>, source: Uuid, candidates: Vec<Uuid>, query: String, base: Option<String>, only_changed: bool)
    -> Result<crate::passages::Comparison, String> {
    enum Pick { Auto(Vec<Document>), No, One(Document) }
    let (source, pick) = {
        let s = state.lock().unwrap();
        let find = |id: &Uuid| s.library.documents.iter().find(|d| d.id == *id).cloned();
        let source = find(&source).ok_or("Không tìm thấy tài liệu.")?;
        let pick = match base.as_deref() {
            None => Pick::Auto(candidates.iter().take(crate::passages::BASE_CANDIDATES).filter_map(find).collect()),
            Some(id) => id.parse().ok().and_then(|id: Uuid| find(&id)).map_or(Pick::No, Pick::One),
        };
        (source, pick)
    };
    blocking(move || {
        use crate::passages::{compare, Base};
        Ok(match &pick {
            Pick::Auto(list) => compare(&source, Base::Auto(list), &query, only_changed),
            Pick::One(d) => compare(&source, Base::Doc(d), &query, only_changed),
            Pick::No => compare(&source, Base::None, &query, only_changed),
        })
    }).await
}

#[derive(serde::Serialize)]
pub struct SectionSuggestion {
    /// Danh sách đầy đủ để điền vào hộp "Mục BRD" (đã gộp với mục hiện có còn REQ).
    sections: Vec<String>,
    /// Số mục nhận được từ tài liệu, và cách nhận: "quy tắc" (đọc tiêu đề) hoặc "AI".
    found: usize,
    method: &'static str,
}

/// Gợi ý các mục của BRD từ một tài liệu: đọc tiêu đề trước, chỉ gọi AI khi không nhận được từ 2 mục. Không ghi gì vào Project.
#[tauri::command]
pub async fn suggest_sections(state: Shared<'_>, id: Uuid) -> Result<SectionSuggestion, String> {
    let folder = state.lock().unwrap().store.folder.clone();
    let result = suggest_sections_inner(&state, id).await;
    crate::log::write(&folder, "suggestSections", Some(&id.to_string()), result.as_ref().err().map(String::as_str));
    result
}

async fn suggest_sections_inner(state: &Shared<'_>, id: Uuid) -> Result<SectionSuggestion, String> {
    let (doc, project) = {
        let s = state.lock().unwrap();
        (s.library.documents.iter().find(|d| d.id == id).cloned().ok_or("Không tìm thấy tài liệu.")?, s.library.active().cloned().ok_or("Chưa chọn Project.")?)
    };
    blocking(move || {
        let heads = crate::headings::detect(&format!("{}\n{}", doc.notes, doc.indexed_text));
        let (mut titles, mut method) = (crate::headings::titles(&heads), "quy tắc");
        if titles.len() < 2 {
            match ai::section_titles(&doc) {
                Ok(found) if found.len() >= 2 => { titles = found; method = "AI"; }
                Err(e) if titles.is_empty() => return Err(format!("Không nhận được mục nào từ tài liệu này. {e}")),
                _ => {}
            }
        }
        if titles.is_empty() { return Err("Không nhận được mục nào từ tài liệu này.".into()); }
        Ok(SectionSuggestion { found: titles.len(), sections: crate::headings::merge(&titles, &project), method })
    }).await
}

fn document(state: &Shared, id: Uuid) -> Res<Document> {
    state.lock().unwrap().library.documents.iter().find(|d| d.id == id).cloned().ok_or("Không tìm thấy tài liệu.".into())
}

/// Số trang tối đa gửi cho AI đọc mỗi tài liệu, và số tài liệu tối đa AI đọc trước một lần hỏi thư viện.
// shortcut: giới hạn để mỗi lần dùng AI không gửi quá nhiều ảnh; tăng nếu hay gặp hồ sơ scan dày.
const AI_PAGES: usize = 5;
const AI_DOCS_PER_ASK: usize = 5;
/// Thời gian chờ AI đọc một tài liệu, và tổng thời gian đọc trước khi trả lời câu hỏi thư viện.
const AI_READ_TIMEOUT: Duration = Duration::from_secs(180);
const AI_ASK_BUDGET: Duration = Duration::from_secs(60);

/// OCR bằng AI cho ảnh / PDF scan mà Tesseract không đọc được hoặc đọc với độ tin cậy thấp, ngay trước khi AI cần nội dung.
/// Lỗi được ghi vào trạng thái OCR để lần sau không gửi lại; AI vẫn chạy tiếp với nội dung đang có.
/// Dừng khi hết `budget`; tài liệu chưa kịp đọc hoặc bị hết giờ sẽ được thử lại lần sau.
fn read_with_ai(app: &AppHandle, ids: &[Uuid], budget: Duration) {
    let shared = app.state::<Mutex<AppState>>();
    let deadline = Instant::now() + budget;
    for &id in ids {
        let timeout = deadline.saturating_duration_since(Instant::now()).min(AI_READ_TIMEOUT);
        if timeout.is_zero() { break; }
        let path = {
            let s = shared.lock().unwrap();
            s.library.documents.iter().find(|d| d.id == id && index::needs_ai(d.ocr_status.as_deref()))
                .and_then(|d| d.file.as_ref()).map(|f| s.store.resolve(f))
        };
        let Some(path) = path else { continue };
        let started = Instant::now();
        let result = index::jpeg_pages(&path, AI_PAGES).and_then(|pages| ai::read_images(&pages, timeout));
        // Hết giờ là lỗi tạm (AI chậm, hết budget của lần hỏi): không ghi lỗi để lần sau đọc lại.
        if result.is_err() && started.elapsed() >= timeout { break; }
        let mut s = shared.lock().unwrap();
        let _ = s.update(|l| {
            if let Some(d) = l.documents.iter_mut().find(|d| d.id == id) {
                match result {
                    Ok(text) => { d.indexed_text = text; d.ocr_status = Some(index::AI_DONE.into()); }
                    Err(e) => d.ocr_status = Some(format!("{} · AI chưa đọc được: {e}", d.ocr_status.clone().unwrap_or_default())),
                }
            }
            l.auto_assign(id);
            Ok(())
        });
    }
}

async fn ai_read(app: &AppHandle, ids: Vec<Uuid>, budget: Duration) {
    let app = app.clone();
    let _ = blocking(move || { read_with_ai(&app, &ids, budget); Ok(()) }).await;
}

#[tauri::command]
pub async fn ai_status() -> bool { blocking(|| Ok(ai::available())).await.unwrap_or(false) }

/// Mở trang lấy API key trong trình duyệt. Địa chỉ cố định ở đây nên giao diện không mở được trang tuỳ ý.
#[tauri::command]
pub fn open_key_page(provider: String) -> Result<(), String> {
    let url = match provider.as_str() {
        "openai" => "https://platform.openai.com/api-keys",
        "gemini" => "https://aistudio.google.com/api-keys",
        "claude" => "https://platform.claude.com/keys/api-keys",
        "ollama" => "https://ollama.com/download",
        _ => return Err("Không có trang cho lựa chọn này.".into()),
    };
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|_| format!("Không mở được trình duyệt. Địa chỉ: {url}"))
}

/// Cài đặt AI cho màn Cài đặt. Key không bao giờ trả về giao diện.
#[tauri::command]
pub fn ai_config() -> Value {
    let c = ai::config();
    let backups: Vec<Value> = c.backups.iter().map(|b| json!({"url": b.url, "model": b.model})).collect();
    json!({"url": c.url, "model": c.model, "hasKey": !c.key.is_empty(), "backups": backups})
}

#[tauri::command]
pub fn ai_remove_backup(url: String) -> Result<(), String> {
    let mut c = ai::config();
    c.backups.retain(|b| b.url != url);
    ai::save_config(&c)
}

#[tauri::command]
pub fn ai_save(url: String, model: String, key: String) -> Result<(), String> {
    ai::save_config(&ai::updated(&ai::config(), &url, &model, &key)?)
}

#[tauri::command]
pub async fn ai_test() -> Result<String, String> { blocking(ai::test).await }

#[tauri::command]
pub async fn ai_models() -> Vec<String> { blocking(|| Ok(ai::models(Duration::from_secs(10)))).await.unwrap_or_default() }

#[tauri::command]
pub async fn ai_suggest(app: AppHandle, state: Shared<'_>, id: Uuid) -> Result<ai::Suggestion, String> {
    ai_read(&app, vec![id], AI_READ_TIMEOUT).await;
    let (doc, choices) = {
        let s = state.lock().unwrap();
        let doc = s.library.documents.iter().find(|d| d.id == id).cloned().ok_or("Không tìm thấy tài liệu.")?;
        let c = choices(&s.library, &doc);
        (doc, c)
    };
    blocking(move || ai::suggest(&doc, &choices)).await
}

/// Tóm tắt thành văn bản và sơ đồ, lưu vào tài liệu để xem lại không phải gọi AI.
#[tauri::command]
pub async fn ai_outline(app: AppHandle, state: Shared<'_>, id: Uuid) -> Result<Value, String> {
    let folder = state.lock().unwrap().store.folder.clone();
    let result = ai_outline_inner(&app, &state, id).await;
    crate::log::write(&folder, "aiOutline", Some(&id.to_string()), result.as_ref().err().map(String::as_str));
    result
}

async fn ai_outline_inner(app: &AppHandle, state: &Shared<'_>, id: Uuid) -> Result<Value, String> {
    ai_read(&app, vec![id], AI_READ_TIMEOUT).await;
    let doc = document(&state, id)?;
    let outline = blocking(move || ai::outline(&doc)).await?;
    let mut s = state.lock().unwrap();
    s.update(|l| {
        l.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?.outline = Some(outline);
        Ok(())
    })?;
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn ai_analyze(app: AppHandle, state: Shared<'_>, id: Uuid) -> Result<Vec<ai::Finding>, String> {
    ai_read(&app, vec![id], AI_READ_TIMEOUT).await;
    let mut doc = document(&state, id)?;
    // Chuỗi đang theo dõi: chỉ phân tích phần đến sau lần quyết định trước.
    if let Some(seen) = doc.seen.filter(|n| *n < doc.notes.chars().count()) {
        doc.notes = doc.notes.chars().skip(seen).collect();
        doc.indexed_text.clear();
    }
    // So với yêu cầu của Project chứa tài liệu, không phải Project đang mở: người dùng đi làm việc khác trong lúc chờ.
    let requirements: Vec<(String, String)> = {
        let s = state.lock().unwrap();
        s.library.projects.iter().flatten().find(|p| Some(p.id) == doc.project)
            .ok_or("Chọn Project cho tài liệu trước khi phân tích.")?.requirements.clone().into_iter().collect()
    };
    blocking(move || ai::analyze(&doc, &requirements)).await
}

#[tauri::command]
pub async fn ai_advise(app: AppHandle, state: Shared<'_>, id: Uuid) -> Result<ai::Advice, String> {
    ai_read(&app, vec![id], AI_READ_TIMEOUT).await;
    let doc = document(&state, id)?;
    blocking(move || ai::advise(&doc)).await
}

#[tauri::command]
pub async fn ai_ask(app: AppHandle, state: Shared<'_>, question: String, all_projects: bool) -> Result<Vec<ai::Hit>, String> {
    let unread: Vec<Uuid> = state.lock().unwrap().library.ask_documents(all_projects).into_iter()
        .filter(|d| index::needs_ai(d.ocr_status.as_deref())).take(AI_DOCS_PER_ASK).map(|d| d.id).collect();
    ai_read(&app, unread, AI_ASK_BUDGET).await;
    let docs: Vec<Document> = state.lock().unwrap().library.ask_documents(all_projects).into_iter().cloned().collect();
    blocking(move || ai::ask(&question, &docs.iter().collect::<Vec<_>>())).await
}

#[tauri::command]
pub async fn ai_grill(app: AppHandle, state: Shared<'_>, theme: String, topic: String, source: Uuid, requirement: String, history: String) -> Result<String, String> {
    ai_read(&app, vec![source], AI_READ_TIMEOUT).await;
    let (doc, existing, glossary) = {
        let s = state.lock().unwrap();
        let l = &s.library;
        let doc = l.documents.iter().find(|d| d.id == source).cloned().ok_or("Không tìm thấy tài liệu.")?;
        let glossary = l.documents.iter().rev().filter(|d| !d.archived && l.has_tag_named(d, "Thuật ngữ"))
            .take(3).map(|d| d.notes.chars().take(400).collect::<String>()).collect::<Vec<_>>().join("\n");
        (doc, l.current().get(&requirement.trim().to_uppercase()).cloned().unwrap_or_default(), glossary)
    };
    blocking(move || ai::grill_question(&theme, &topic, &doc, &existing, &glossary, &history)).await
}

/// Bản mới tìm thấy lúc mở app, giữ lại để `update_install` cài.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<tauri_plugin_updater::Update>>);

/// Kiểm tra bản mới (lúc mở app và khi bấm nút). Bản debug (cargo run) không tự cập nhật.
#[tauri::command]
pub async fn update_check(app: AppHandle, pending: State<'_, PendingUpdate>) -> Result<Option<String>, String> {
    use tauri_plugin_updater::UpdaterExt;
    if cfg!(debug_assertions) { return Ok(None); }
    // Kiểm tra chạy nền nên chờ được mạng chậm: tới GitHub có lúc mất hơn 6 giây.
    let updater = app.updater_builder().timeout(Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
    let mut update = updater.check().await.map_err(|e| e.to_string())?;
    if let Some(u) = update.as_mut() { u.timeout = None; } // tải bộ cài vài chục MB không bị cắt sau 30 giây
    let version = update.as_ref().map(|u| u.version.clone());
    *pending.0.lock().unwrap() = update;
    Ok(version)
}

/// Tải, kiểm chữ ký, cài bản mới rồi mở lại app. Trên Windows trình cài đặt tự đóng app.
#[tauri::command]
pub async fn update_install(app: AppHandle, pending: State<'_, PendingUpdate>) -> Result<(), String> {
    let update = pending.0.lock().unwrap().take().ok_or("Không có bản cập nhật đang chờ.")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    // macOS: mở lại qua LaunchServices như khi người dùng bấm vào app; app.restart() chạy thẳng file thực thi
    // nên cửa sổ nằm sau các app khác và không được vẽ cho tới khi được bấm vào.
    #[cfg(target_os = "macos")]
    if let Some(bundle) = std::env::current_exe().ok().and_then(|e| e.ancestors().nth(3).map(std::path::Path::to_path_buf))
        .filter(|b| b.extension().is_some_and(|x| x == "app")) {
        if std::process::Command::new("open").arg("-n").arg(&bundle).spawn().is_ok() { app.exit(0); return Ok(()); }
    }
    app.restart()
}

/// Cập nhật cây thư mục trong Documents mỗi khi dữ liệu đổi. Chép tệp ngoài khoá để giao diện không phải chờ.
fn start_mirror(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last = String::new();
        loop {
            let job = {
                let state = app.state::<Mutex<AppState>>();
                let s = state.lock().unwrap();
                // Dữ liệu mẫu không ghi ra Documents; đọc thư viện lỗi mà đồng bộ thì cả cây bị xoá.
                if s.personal.is_some() || s.load_error.is_some() { None }
                else { Some(s.stamp()).filter(|stamp| *stamp != last).map(|stamp| (stamp, s.store.clone(), s.library.clone())) }
            };
            if let Some((stamp, store, library)) = job {
                if let Err(e) = crate::mirror::sync(&store, &library, &crate::mirror::folder(&store)) { eprintln!("{e}"); }
                last = stamp;
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

/// Đồng bộ ngay rồi mở cây thư mục; lỗi (ví dụ chưa cho phép vào Documents) hiện cho người dùng.
#[tauri::command(async)]
pub fn open_mirror(state: Shared) -> Result<(), String> {
    let (store, library) = {
        let s = state.lock().unwrap();
        if s.personal.is_some() { return Err("Thoát dữ liệu mẫu để mở thư mục tài liệu của bạn.".into()); }
        if let Some(e) = &s.load_error { return Err(e.clone()); }
        (s.store.clone(), s.library.clone())
    };
    let root = crate::mirror::folder(&store);
    crate::mirror::sync(&store, &library, &root)?;
    tauri_plugin_opener::open_path(&root, None::<&str>).map_err(|e| format!("Không mở được {}: {e}", root.display()))
}

/// Danh sách connector MCP cho giao diện. Token, secret và refresh token không bao giờ trả về.
#[tauri::command]
pub fn connector_list() -> Value {
    json!(crate::connectors::load().iter().map(|c| json!({"id": c.id, "name": c.name, "url": c.url, "hasToken": !c.token.is_empty(),
        "oauth": c.oauth.as_ref().map(|o| json!({"clientId": o.client_id, "hasSecret": !o.client_secret.is_empty(),
            "signedIn": !o.refresh_token.is_empty(), "query": o.query}))})).collect::<Vec<_>>())
}

/// `client_id`: None giữ nguyên, Some("") chuyển về token Bearer, Some(id) dùng đăng nhập Google. `client_secret`: None giữ.
#[tauri::command]
pub fn connector_save(id: Option<String>, name: String, url: String, token: Option<String>, client_id: Option<String>, client_secret: Option<String>) -> Result<(), String> {
    let mut list = crate::connectors::load();
    let id = crate::connectors::upsert(&mut list, id.as_deref(), &name, &url, token.as_deref())?;
    // Sửa địa chỉ của connector đã đăng nhập Google sang máy chủ không phải Google: chặn, vì token sẽ bị gửi tới đó.
    if client_id.is_none() && list.iter().any(|c| c.id == id && c.oauth.is_some()) { crate::connectors::google_url(url.trim())?; }
    crate::connectors::apply_oauth(&mut list, &id, client_id.as_deref(), client_secret.as_deref())?;
    crate::connectors::save(&list)
}

#[tauri::command]
pub fn connector_delete(id: String) -> Result<(), String> {
    let mut list = crate::connectors::load();
    list.retain(|c| c.id != id);
    crate::connectors::save(&list)
}

/// Connector kèm token dùng được ngay. Với Google: làm mới access token khi hết hạn và lưu lại (token tạm không ghi vào `token`).
fn ready_connector(id: &str) -> Result<crate::connectors::Connector, String> {
    let mut list = crate::connectors::load();
    let at = list.iter().position(|c| c.id == id).ok_or("Không tìm thấy connector.")?;
    if list[at].oauth.is_none() { return Ok(list[at].clone()); }
    crate::connectors::google_url(&list[at].url)?;
    let (token, changed) = crate::google::bearer(&mut list[at], &crate::google::GOOGLE)?;
    if changed { crate::connectors::save(&list)?; }
    let mut c = list[at].clone();
    c.token = token;
    Ok(c)
}

fn logged<T>(op: &str, id: &str, result: Result<T, String>) -> Result<T, String> {
    crate::log::write(&Store::standard().folder, op, Some(id), result.as_ref().err().map(String::as_str));
    result
}

#[tauri::command]
pub async fn connector_test(id: String) -> Result<Value, String> {
    blocking(move || {
        let c = ready_connector(&id)?;
        Ok(json!(crate::connectors::probe(&c)?))
    }).await
}

/// Mở trình duyệt để người dùng đăng nhập Google, chờ tối đa 3 phút, lưu token vào connector.
/// Chạy ngoài luồng chính; trong lúc chờ không giữ khoá nào của app.
#[tauri::command]
pub async fn connector_google_login(id: String) -> Result<(), String> {
    blocking(move || {
        let result = (|| {
            let c = crate::connectors::load().into_iter().find(|c| c.id == id).ok_or("Không tìm thấy connector.")?;
            let o = c.oauth.clone().ok_or("Nhập Client ID của ứng dụng OAuth rồi lưu connector trước.")?;
            crate::connectors::google_url(&c.url)?;
            let open = |url: &str| tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| format!("Không mở được trình duyệt: {e}"));
            let t = crate::google::login(&o.client_id, &o.client_secret, &crate::google::GOOGLE, &open, Duration::from_secs(180))?;
            // Tải lại danh sách: người dùng có thể đã sửa hoặc xoá connector trong lúc chờ.
            let mut list = crate::connectors::load();
            let c = list.iter_mut().find(|c| c.id == id && c.oauth.as_ref().is_some_and(|x| x.client_id == o.client_id))
                .ok_or("Connector đã bị đổi trong lúc chờ đăng nhập. Hãy thử lại.")?;
            let oauth = c.oauth.as_mut().ok_or("Connector đã bị đổi trong lúc chờ đăng nhập. Hãy thử lại.")?;
            (oauth.refresh_token, oauth.access_token, oauth.expires_at) = (t.refresh, t.access, t.expires_at);
            crate::connectors::save(&list)
        })();
        logged("googleLogin", &id, result)
    }).await
}

/// Lấy email từ Gmail theo câu tìm kiếm vào Hộp thư đến. Email là dữ liệu bên ngoài nên không cho AI tự phân loại.
#[tauri::command]
pub async fn gmail_fetch(app: AppHandle, id: String, query: String) -> Result<Value, String> {
    blocking(move || {
        let result = (|| {
            let c = ready_connector(&id)?;
            if c.oauth.is_none() { return Err("Chỉ connector đăng nhập Google mới lấy được email.".to_string()); }
            let mut intake = crate::store::Intake::new(Store::standard(), "Gmail");
            intake.ai_note = Some("Từ Gmail: AI không tự phân loại email vì nội dung do bên ngoài gửi. Hãy phân loại thủ công.".into());
            let watched: Vec<String> = {
                let state = app.state::<Mutex<AppState>>();
                let s = state.lock().unwrap();
                s.library.documents.iter().filter(|d| !d.archived && (d.inbox == Some(true) || d.seen.is_some()))
                    .filter_map(|d| d.source_key.clone()).filter(|k| k.starts_with("gmail:") && s.personal.is_none()).collect()
            };
            let mut fetched = crate::google::fetch_emails(&c, &query, &intake, &watched)?;
            if !fetched.threads.is_empty() {
                let state = app.state::<Mutex<AppState>>();
                let mut s = state.lock().unwrap();
                let threads = std::mem::take(&mut fetched.threads);
                let mut updated = 0;
                s.update(|l| { updated = threads.iter().filter(|(k, c)| l.update_thread(k, c)).count(); Ok(()) })?;
                fetched.updated = updated;
            }
            // Nhớ câu tìm kiếm cho lần sau.
            let mut list = crate::connectors::load();
            if let Some(o) = list.iter_mut().find(|x| x.id == id).and_then(|x| x.oauth.as_mut()) {
                o.query = query.trim().to_string();
                let _ = crate::connectors::save(&list);
            }
            Ok(json!(fetched))
        })();
        logged("gmailFetch", &id, result)
    }).await
}

/// Mở liên kết của tài liệu bằng trình duyệt mặc định. Chỉ http(s): không mở được `file:` hay lệnh của hệ điều hành.
#[tauri::command(async)]
pub fn open_log(state: Shared) -> Result<(), String> {
    let path = state.lock().unwrap().store.folder.join(crate::log::FILE);
    if !path.exists() { return Err("Chưa có nhật ký thao tác.".into()); }
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| format!("Không mở được nhật ký: {e}"))
}

#[tauri::command]
pub fn open_link(url: String) -> Result<(), String> {
    let link = crate::model::clean_link(&url)?.ok_or("Tài liệu chưa có liên kết.")?;
    tauri_plugin_opener::open_url(&link, None::<&str>).map_err(|e| format!("Không mở được liên kết: {e}"))
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(PendingUpdate::default())
        .manage(Dropped::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                *window.state::<Dropped>().0.lock().unwrap() = paths.clone();
            }
        })
        .manage(Mutex::new(load()))
        .setup(|app| {
            let pending: Vec<Uuid> = {
                let state = app.state::<Mutex<AppState>>();
                let s = state.lock().unwrap();
                s.library.documents.iter().filter(|d| d.ocr_status.as_deref() == Some(index::WAITING)).map(|d| d.id).collect()
            };
            start_indexing(app.handle(), pending);
            start_mirror(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![snapshot, act, import_files, pick_folder, pick_file, export_markdown, open_original,
            preview_bytes, handoff_preview, handoff_save, redact_text, ai_status, ai_suggest, ai_analyze, ai_advise, ai_ask, ai_grill,
            update_check, update_install, search, thumbnail, document_text, compare_passages, suggest_sections, open_log, connector_list, connector_save, connector_delete, connector_test, connector_google_login, gmail_fetch, import_dropped, ai_outline, ai_config, open_key_page, ai_save, ai_remove_backup, ai_test, ai_models, open_mirror, open_link, import_recording])
        .run(tauri::generate_context!())
        .expect("Không khởi động được Product Library");
}

#[cfg(test)]
mod tests {
    #[test]
    fn nhap_thu_muc_giu_cay_va_bo_tep_an() {
        let root = std::env::temp_dir().join(format!("pl-walk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("Hợp đồng/Phụ lục")).unwrap();
        for f in ["a.pdf", "Hợp đồng/b.docx", "Hợp đồng/Phụ lục/c.xlsx", ".DS_Store", "~$b.docx"] { std::fs::write(root.join(f), "x").unwrap(); }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("vong")).unwrap();
        let found = super::walk(&root).unwrap();
        let mut got: Vec<String> = found.iter().map(|(p, names)| format!("{}|{}", names.join("/"), p.file_name().unwrap().to_string_lossy())).collect();
        got.sort();
        assert_eq!(got, ["Hợp đồng/Phụ lục|c.xlsx", "Hợp đồng|b.docx", "|a.pdf"]);

        let mut l = crate::model::Library::default();
        l.normalize();
        let names: Vec<String> = ["Đối tác X", "Hợp đồng", "Phụ lục"].map(String::from).to_vec();
        let ids = l.folder_tags(None, &names);
        assert_eq!(ids.len(), 3);
        assert_eq!(l.folder_tags(None, &names), ids, "nhập lại không tạo tag trùng");
        let deep: Vec<String> = (0..8).map(|i| format!("t{i}")).collect();
        assert_eq!(l.folder_tags(None, &deep).len(), crate::catalog::MAX_DEPTH);
        std::fs::remove_dir_all(&root).unwrap();
    }

    use super::*;

    #[test]
    fn dau_du_lieu_chi_doi_khi_du_lieu_doi() {
        let store = Store { folder: std::env::temp_dir().join("pl-test-stamp") };
        // personal: Some để update không ghi xuống đĩa.
        let mut s = AppState { store, library: Library::sample().unwrap(), personal: Some(Library::default()), queue_status: String::new(), load_error: None, search: None, revision: 0, index_revision: 0 };
        let first = s.stamp();
        assert_eq!(first, s.stamp());
        // Cập nhật lỗi không đổi gì.
        assert!(s.update(|_| Err("lỗi".into())).is_err());
        assert_eq!(first, s.stamp());
        // Đổi tài liệu: dấu giao diện và chỉ mục tìm kiếm đều đổi.
        s.update(|l| { l.documents[0].title.push('!'); Ok(()) }).unwrap();
        let (second, index) = (s.stamp(), s.index_revision);
        assert_ne!(first, second);
        assert_eq!(index, 1);
        // Đổi thứ không nằm trong chỉ mục (cài đặt AI tự phân loại): dấu giao diện đổi, chỉ mục thì không.
        s.update(|l| { l.ai_auto = Some(false); Ok(()) }).unwrap();
        assert_ne!(second, s.stamp());
        assert_eq!(s.index_revision, index);
        // Trạng thái hàng chờ: chỉ đổi dấu khi nội dung đổi.
        let third = s.stamp();
        s.set_queue_status(String::new());
        assert_eq!(third, s.stamp());
        s.set_queue_status("2 mục chờ nhập".into());
        assert_ne!(third, s.stamp());
        assert_eq!(s.index_revision, index);
    }

    #[test]
    fn snapshot_khong_mang_van_ban_trich_xuat() {
        let store = Store { folder: std::env::temp_dir().join("pl-test-snapshot") };
        let mut s = AppState { store, library: Library::sample().unwrap(), personal: None, queue_status: String::new(), load_error: None, search: None, revision: 0, index_revision: 0 };
        let text = "Nội dung rất dài ".repeat(200);
        s.library.documents[0].notes.clear();
        s.library.documents[0].indexed_text = text.clone();
        let before = s.stamp();
        let snap = s.snapshot();
        let doc = &snap["library"]["documents"][0];
        assert!(doc.get("indexedText").is_none());
        assert_eq!(doc["hasText"], true);
        assert_eq!(doc["excerpt"].as_str().unwrap(), text.chars().take(600).collect::<String>());
        // Văn bản vẫn còn trong bộ nhớ (và trong dấu lưu), chỉ không gửi đi.
        assert_eq!(s.library.documents[0].indexed_text, text);
        assert_eq!(before, s.stamp());
        assert!(serde_json::to_string(&snap).unwrap().len() < serde_json::to_string(&s.library).unwrap().len());
    }
}
