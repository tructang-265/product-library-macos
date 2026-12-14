//! Thư mục dữ liệu, hàng chờ MCP và logic 4 tool. App là tiến trình duy nhất ghi library.json.
use crate::model::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Một mục do MCP server ghi vào hàng chờ.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: Uuid,
    #[serde(default = "now")] pub created_at: Stamp,
    pub source_key: String,
    pub client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub document: Option<Document>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub change: Option<Change>,
}

#[derive(Default, Debug)]
pub struct ImportResult { pub done: Vec<Uuid>, pub waiting: Vec<Uuid>, pub failed: Vec<String> }

#[derive(Clone)]
pub struct Store { pub folder: PathBuf }

fn io(e: impl std::fmt::Display) -> String { e.to_string() }

impl Store {
    /// macOS: ~/Library/Application Support/Product Library · Windows: %APPDATA%\Product Library.
    pub fn standard() -> Store {
        let folder = std::env::var_os("PRODUCT_LIBRARY_TEST_DIRECTORY").map(PathBuf::from)
            .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("Product Library"));
        Store { folder }
    }

    pub fn metadata(&self) -> PathBuf { self.folder.join("library.json") }
    pub fn pending(&self) -> PathBuf { self.folder.join("Queue").join("pending") }
    pub fn processed(&self) -> PathBuf { self.folder.join("Queue").join("processed") }
    pub fn queue_files(&self) -> PathBuf { self.folder.join("Queue").join("files") }
    pub fn files(&self) -> PathBuf { self.folder.join("Files") }
    /// Đường dẫn tương đối lưu trong library.json luôn dùng "/" để file chạy được trên cả macOS và Windows.
    pub fn resolve(&self, relative: &str) -> PathBuf { relative.split('/').fold(self.folder.clone(), |p, part| p.join(part)) }

    /// Thư mục duy nhất ingest_document được đọc tệp đính kèm (BR-ING-001).
    pub fn attachments_directory() -> PathBuf {
        std::env::var_os("PRODUCT_LIBRARY_ATTACHMENTS_DIR").map(PathBuf::from).unwrap_or_else(|| {
            dirs::download_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Downloads")).join("Product Library Inbox")
        })
    }

    pub fn load_library(&self) -> Res<Library> {
        let path = self.metadata();
        if !path.exists() { return Ok(Library::default()); }
        serde_json::from_slice(&fs::read(&path).map_err(io)?).map_err(|e| format!("Không đọc được library.json: {e}"))
    }

    /// Ghi nguyên tử: ghi file tạm rồi đổi tên, để mất điện giữa chừng không làm hỏng library.json.
    pub fn save_library(&self, library: &Library) -> Res<()> {
        fs::create_dir_all(&self.folder).map_err(io)?;
        let temporary = self.folder.join(".library.json.tmp");
        fs::write(&temporary, serde_json::to_vec(library).map_err(io)?).map_err(io)?;
        fs::rename(&temporary, self.metadata()).map_err(io)
    }

    /// Đọc library.json và chuyển dữ liệu cũ (v0.5, tag dạng chữ), sao lưu trước mỗi lần chuyển.
    pub fn open(&self, reviewer: &str) -> Res<Library> {
        fs::create_dir_all(&self.folder).map_err(io)?;
        let existed = self.metadata().exists();
        let mut data = self.load_library()?;
        if data.needs_migration() {
            self.backup_legacy()?;
            data.migrate(reviewer);
            self.save_library(&data)?;
        }
        if data.catalog.is_none() {
            // Cài mới chưa có library.json thì không có gì để sao lưu.
            if existed { self.backup("tags").map_err(|e| e.replace("ERR-PRJ-002 · ", ""))?; }
            data.normalize();
            self.save_library(&data)?;
        }
        Ok(data)
    }

    /// BR-MIG-001: sao lưu nguyên file v0.5 trước lần ghi đầu tiên.
    pub fn backup_legacy(&self) -> Res<PathBuf> { self.backup("v0.5") }

    pub fn backup(&self, label: &str) -> Res<PathBuf> {
        let stamp = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%SZ");
        let backup = self.folder.join(format!("library-{label}-backup-{stamp}.json"));
        fs::copy(self.metadata(), &backup).map_err(|e| {
            format!("ERR-PRJ-002 · Chưa sao lưu được dữ liệu cũ nên chưa chuyển đổi. Dữ liệu giữ nguyên. ({e})")
        })?;
        Ok(backup)
    }

    // Hàng chờ

    pub fn write(&self, item: &QueueItem) -> Res<()> {
        fs::create_dir_all(self.pending()).map_err(io)?;
        let temporary = self.pending().join(format!(".tmp-{}", item.id));
        fs::write(&temporary, serde_json::to_vec_pretty(item).map_err(io)?).map_err(io)?;
        // Đổi tên sau khi ghi xong để app không đọc phải file ghi dở.
        fs::rename(&temporary, self.pending().join(format!("{}.json", item.id))).map_err(io)
    }

    pub fn items(&self, directory: &Path) -> (Vec<QueueItem>, Vec<String>) {
        let (mut items, mut broken) = (vec![], vec![]);
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") || name.starts_with('.') { continue; }
            match fs::read(entry.path()).ok().and_then(|b| serde_json::from_slice::<QueueItem>(&b).ok()) {
                Some(item) => items.push(item),
                None => broken.push(name),
            }
        }
        items.sort_by(|a, b| a.created_at.total_cmp(&b.created_at));
        broken.sort();
        (items, broken)
    }

    pub fn pending_count(&self) -> usize { self.items(&self.pending()).0.len() }

    /// Đưa mục hàng chờ vào thư viện (chưa lưu). Tài liệu trước, CR sau (BR-ING-004).
    pub fn apply(&self, items: &[QueueItem], library: &mut Library) -> ImportResult {
        let mut result = ImportResult::default();
        for item in items {
            let Some(mut doc) = item.document.clone() else { continue };
            if library.documents.iter().any(|d| d.id == doc.id || d.source_key.as_deref() == Some(&item.source_key)) {
                result.done.push(item.id);
                continue;
            }
            if let Some(file) = &doc.file {
                let source = self.resolve(file);
                let name = source.file_name().unwrap_or_default().to_string_lossy().to_string();
                let destination = self.files().join(&name);
                let copied = fs::create_dir_all(self.files())
                    .and_then(|_| if destination.exists() { Ok(0) } else { fs::copy(&source, &destination) });
                if copied.is_err() {
                    result.failed.push(format!("ERR-ING-002 · Tài liệu {} thiếu tệp đính kèm, đang chờ.", doc.title));
                    result.waiting.push(item.id);
                    continue;
                }
                doc.file = Some(format!("Files/{name}"));
                doc.ocr_status = Some(crate::index::WAITING.into());
            }
            library.documents.push(doc);
            result.done.push(item.id);
        }
        for item in items {
            let Some(mut change) = item.change.clone() else { continue };
            if library.changes.iter().any(|c| c.id == change.id || c.source_key.as_deref() == Some(&item.source_key)) {
                result.done.push(item.id);
                continue;
            }
            if !library.documents.iter().any(|d| d.id == change.source) {
                result.failed.push(format!("ERR-ING-002 · Đề xuất {} thiếu tài liệu nguồn, đang chờ.", &item.id.to_string()[..8]));
                result.waiting.push(item.id);
                continue;
            }
            change.number = library.changes.len() + 1;
            library.changes.push(change);
            result.done.push(item.id);
        }
        result
    }

    /// Gọi sau khi library.json đã lưu: chuyển mục sang processed, xoá bản đính kèm trong hàng chờ.
    pub fn mark_processed(&self, ids: &[Uuid], items: &[QueueItem]) {
        let _ = fs::create_dir_all(self.processed());
        for id in ids {
            let name = format!("{id}.json");
            let target = self.processed().join(&name);
            let _ = fs::remove_file(&target);
            let _ = fs::rename(self.pending().join(&name), &target);
            if let Some(file) = items.iter().find(|i| i.id == *id).and_then(|i| i.document.as_ref()?.file.clone()) {
                let _ = fs::remove_file(self.resolve(&file));
            }
        }
    }
}

/// Logic của 4 tool MCP, tách khỏi giao thức để test gọi trực tiếp.
pub struct Intake { pub store: Store, pub client: String, pub attachments: PathBuf, pub ai_note: Option<String> }

pub struct Outcome { pub id: Uuid, pub duplicate: bool }

fn clean(value: Option<&str>) -> String { value.unwrap_or("").trim().to_string() }

impl Intake {
    pub fn new(store: Store, client: &str) -> Self {
        Intake { store, client: client.into(), attachments: Store::attachments_directory(), ai_note: None }
    }

    fn project(&self, key: &str, library: &Library) -> Res<Project> {
        library.project_named(key).cloned().ok_or_else(|| {
            let names: Vec<String> = library.projects.iter().flatten().map(|p| p.name.clone()).collect();
            format!("ERR-MCP-003 · Không có Project {key}. Project hiện có: {}", names.join(", "))
        })
    }

    /// Thư viện như app sẽ thấy: file v0.5 được chuyển đổi trong bộ nhớ, không ghi lại.
    fn snapshot(&self) -> Res<Library> {
        let mut library = self.store.load_library()?;
        library.migrate(&reviewer_name());
        Ok(library)
    }

    fn queued(&self) -> Vec<QueueItem> {
        let mut all = self.store.items(&self.store.pending()).0;
        all.extend(self.store.items(&self.store.processed()).0);
        all
    }

    fn missing(fields: &[(&str, &str)]) -> Res<()> {
        let missing: Vec<&str> = fields.iter().filter(|(_, v)| v.trim().is_empty()).map(|(k, _)| *k).collect();
        if missing.is_empty() { Ok(()) } else { Err(format!("ERR-MCP-001 · Thiếu trường: {}", missing.join(", "))) }
    }

    /// Đã có tài liệu hoặc mục chờ nhập với sourceKey này chưa (cùng điều kiện ingest dùng để chặn trùng).
    pub fn has(&self, source_key: &str) -> Res<bool> {
        let key = source_key.trim();
        Ok(self.snapshot()?.documents.iter().any(|d| d.source_key.as_deref() == Some(key))
            || self.queued().iter().any(|i| i.document.is_some() && i.source_key == key))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ingest(&self, project: &str, kind: &str, title: &str, content: &str, source_key: &str,
                  sender: Option<&str>, received_at: Option<&str>, speaker: Option<&str>, attachment: Option<&str>,
                  channel: Option<&str>, link: Option<&str>) -> Res<Outcome> {
        Self::missing(&[("title", title), ("content", content), ("sourceKey", source_key)])?;
        let library = self.snapshot()?;
        // Để trống Project: tài liệu vào Hộp thư đến chung, PO gán Project khi phân loại.
        let project = if project.trim().is_empty() { None } else { Some(self.project(project, &library)?.id) };
        let key = source_key.trim().to_string();
        if let Some(d) = library.documents.iter().find(|d| d.source_key.as_deref() == Some(&key)) {
            return Ok(Outcome { id: d.id, duplicate: true });
        }
        if let Some(i) = self.queued().iter().find(|i| i.document.is_some() && i.source_key == key) {
            return Ok(Outcome { id: i.id, duplicate: true });
        }
        let kinds = [("analysis", Kind::Analysis), ("email", Kind::Email), ("minutes", Kind::Minutes),
                     ("reference", Kind::Reference), ("research", Kind::Research), ("verbal", Kind::Verbal)];
        let wanted = kind.trim().to_lowercase();
        let kind = kinds.iter().find(|(k, _)| *k == wanted).map(|(_, v)| *v).ok_or_else(|| {
            format!("ERR-MCP-001 · kind phải là một trong: {}", kinds.map(|(k, _)| k).join(", "))
        })?;
        let mut doc = Document::new(title.trim(), kind, content);
        doc.link = crate::model::clean_link(link.unwrap_or(""))?;
        let id = doc.id;
        doc.indexed_text = content.into();
        doc.inbox = Some(true);
        // Có ghi chú sẵn thì AI không tự phân loại tài liệu này (xem auto_classify): dùng cho nguồn ngoài không tin cậy.
        doc.ai_note = self.ai_note.clone();
        doc.project = project;
        doc.channel = Some(clean(channel).chars().take(40).collect::<String>()).filter(|c| !c.is_empty()).or(Some("MCP".into()));
        doc.sender = Some(clean(sender)).filter(|s| !s.is_empty());
        doc.speaker = Some(clean(speaker)).filter(|s| !s.is_empty());
        doc.received_at = received_at.and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim()).ok())
            .map(|d| d.timestamp_millis() as f64 / 1000.0 - SWIFT_EPOCH);
        doc.source_key = Some(key.clone());
        if let Some(path) = attachment.map(str::trim).filter(|p| !p.is_empty()) {
            let expanded = match path.strip_prefix("~/") { Some(rest) => dirs::home_dir().unwrap_or_default().join(rest), None => PathBuf::from(path) };
            let outside = || format!("ERR-MCP-002 · Tệp nằm ngoài thư mục được phép: {}", self.attachments.display());
            // So sánh sau khi giải symlink để link trong thư mục cho phép không trỏ được ra ngoài.
            let file = fs::canonicalize(&expanded).map_err(|_| outside())?;
            let allowed = fs::canonicalize(&self.attachments).map_err(|_| outside())?;
            if !file.starts_with(&allowed) || file == allowed { return Err(outside()); }
            if !file.is_file() {
                return Err(format!("ERR-MCP-002 · Không phải tệp thường: {}", file.file_name().unwrap_or_default().to_string_lossy()));
            }
            fs::create_dir_all(self.store.queue_files()).map_err(io)?;
            let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let name = format!("{id}{ext}");
            fs::copy(&file, self.store.queue_files().join(&name)).map_err(io)?;
            doc.file = Some(format!("Queue/files/{name}"));
        }
        self.store.write(&QueueItem { id, created_at: now(), source_key: key, client: self.client.clone(), document: Some(doc), change: None })?;
        Ok(Outcome { id, duplicate: false })
    }

    pub fn propose(&self, project: &str, suggested: &str, proposed: &str, reason: &str, source: &str, note: &str) -> Res<Outcome> {
        Self::missing(&[("project", project), ("suggestedRequirement", suggested), ("proposed", proposed),
                        ("reason", reason), ("source", source), ("sourceNote", note)])?;
        let library = self.snapshot()?;
        let project = self.project(project, &library)?;
        let upper = suggested.trim().to_uppercase();
        let suggestion = if upper == "NEW" { "new".to_string() } else { upper };
        if suggestion != "new" && !project.requirements.contains_key(&suggestion) {
            return Err(format!("ERR-MCP-001 · {suggestion} không có trong Project {}. Dùng \"new\" cho requirement mới.", project.name));
        }
        let not_found = || format!("ERR-MCP-004 · Không tìm thấy nguồn {source}");
        let source_id = Uuid::parse_str(source.trim()).map_err(|_| not_found())?;
        let source_key = if let Some(d) = library.documents.iter().find(|d| d.id == source_id && !d.archived) {
            d.source_key.clone().unwrap_or_else(|| d.id.to_string())
        } else if let Some(i) = self.queued().into_iter().find(|i| i.id == source_id && i.document.is_some()) {
            i.source_key
        } else {
            return Err(not_found());
        };
        // BR-CR-003: một email, một CR cho mỗi REQ; "new" cộng hash nội dung để một email có nhiều requirement mới.
        let mut key = format!("{source_key}#{suggestion}");
        if suggestion == "new" {
            let digest = Sha256::digest(proposed.trim().as_bytes());
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            key = format!("{key}#{}", &hex[..12]);
        }
        if let Some(c) = library.changes.iter().find(|c| c.source_key.as_deref() == Some(&key)) {
            return Ok(Outcome { id: c.id, duplicate: true });
        }
        if let Some(i) = self.queued().iter().find(|i| i.change.is_some() && i.source_key == key) {
            return Ok(Outcome { id: i.id, duplicate: true });
        }
        let mut change = Change::pending(project.id, source_id, proposed.trim(), reason.trim(), note.trim());
        change.suggested = Some(suggestion);
        change.origin = Some(format!("mcp:{}", self.client));
        change.source_key = Some(key.clone());
        let id = change.id;
        self.store.write(&QueueItem { id, created_at: now(), source_key: key, client: self.client.clone(), document: None, change: Some(change) })?;
        Ok(Outcome { id, duplicate: false })
    }

    fn waiting_note(&self) -> String {
        match self.store.pending_count() {
            0 => "Hàng chờ: không còn mục chưa nhập.".into(),
            n => format!("Lưu ý: còn {n} mục trong hàng chờ chưa được app nhập, kết quả chưa gồm các mục đó."),
        }
    }

    pub fn search(&self, project: &str, query: &str) -> Res<String> {
        let library = self.snapshot()?;
        let project = if project.trim().is_empty() { None } else { Some(self.project(project, &library)?.id) };
        let hits: Vec<&Document> = library.documents.iter()
            .filter(|d| project.is_none_or(|p| d.project == Some(p)) && !d.archived && d.matches(query.trim(), None, &library.labels(d))).collect();
        let mut lines = vec![if hits.is_empty() { "Không có tài liệu phù hợp.".to_string() } else { format!("{} tài liệu:", hits.len()) }];
        for d in hits.iter().take(20) {
            let preview: String = format!("{} {}", d.notes, d.indexed_text).chars().take(200).collect::<String>().replace('\n', " ");
            let labels = library.labels(d);
            let labels = if labels.is_empty() { String::new() } else { format!(" · [{}]", labels.join(", ")) };
            lines.push(format!("- {} · {} · {}{labels} · {preview}", d.id, d.title, d.kind.label()));
        }
        lines.push(self.waiting_note());
        Ok(lines.join("\n"))
    }

    pub fn brd(&self, project: &str) -> Res<String> {
        let library = self.snapshot()?;
        let project = self.project(project, &library)?;
        let latest = library.revisions.iter().filter(|r| r.project == Some(project.id)).last();
        let mut lines = vec![latest.map(|r| r.markdown.clone()).unwrap_or_else(|| format!("Project {} chưa có BRD.", project.name)),
                             String::new(), "REQ hiện hành:".into()];
        if project.requirements.is_empty() { lines.push("(chưa có)".into()); }
        for (code, text) in &project.requirements { lines.push(format!("- {code} [{}]: {text}", project.section_of(code))); }
        lines.push(self.waiting_note());
        Ok(lines.join("\n"))
    }
}
