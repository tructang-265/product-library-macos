//! Cây thư mục dễ đọc trong Documents, xếp theo Project và tag như trong app. Một chiều: app → thư mục.
//! Chỉ sửa và xoá những tệp do app tạo mà người dùng chưa đụng tới (danh sách trong mirror.json).
use crate::model::{Document, Library, Res};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const INBOX: &str = "Hộp thư đến";
const NO_TAG: &str = "Chưa có tag";
const NO_PROJECT: &str = "Chưa gán Project";

/// Tệp app đã ghi: nội dung lấy từ đâu, và kích thước, giờ sửa ngay sau khi ghi.
#[derive(Serialize, Deserialize, Clone)]
struct Written { source: String, len: u64, modified: u128 }

enum Content { Copy(PathBuf), Text(String) }

/// Chạy với dữ liệu thử thì cây thư mục nằm cạnh dữ liệu thử, không đụng Documents thật.
pub fn folder(store: &Store) -> PathBuf {
    let documents = if std::env::var_os("PRODUCT_LIBRARY_TEST_DIRECTORY").is_some() { None } else { dirs::document_dir() };
    documents.map(|d| d.join("Product Library")).unwrap_or_else(|| store.folder.join("Mirror"))
}

/// Tên dùng được làm tệp, thư mục trên cả macOS và Windows.
fn safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(80).collect();
    let s = s.trim().trim_start_matches('.').trim_end_matches('.').trim();
    if s.is_empty() { "Không tên".into() } else { s.into() }
}

/// Thư mục của một tài liệu: Hộp thư đến, hoặc `Project/Tag/Tag con` cho mỗi tag sâu nhất.
fn folders(l: &Library, d: &Document) -> Vec<String> {
    if d.inbox == Some(true) { return vec![INBOX.into()]; }
    let c = l.catalog();
    let project = safe(l.projects.iter().flatten().find(|p| Some(p.id) == d.project).map_or(NO_PROJECT, |p| &p.name));
    // Tag gốc Project đã là thư mục Project, không lặp lại thành thư mục con.
    let ids: Vec<u32> = d.tag_ids.iter().flatten().copied().filter(|t| c.tag(*t).is_some_and(|t| t.project.is_none())).collect();
    let leaves: Vec<String> = ids.iter().filter(|t| !ids.iter().any(|o| c.ancestors(*o).contains(t))).map(|t| {
        let mut chain = c.ancestors(*t);
        chain.reverse();
        chain.push(*t);
        let names: Vec<String> = chain.iter().filter_map(|i| c.tag(*i)).filter(|t| t.project.is_none()).map(|t| safe(&t.name)).collect();
        format!("{project}/{}", names.join("/"))
    }).collect();
    if leaves.is_empty() { vec![format!("{project}/{NO_TAG}")] } else { leaves }
}

/// Mọi tệp cây thư mục cần có: (đường dẫn, dấu nguồn, nội dung).
fn wanted(store: &Store, l: &Library) -> Vec<(String, String, Content)> {
    let mut docs: Vec<&Document> = l.documents.iter().filter(|d| !d.archived).collect();
    docs.sort_by(|a, b| a.added.total_cmp(&b.added).then(a.id.cmp(&b.id)));
    let mut used = HashSet::new();
    let mut out = vec![];
    for d in docs {
        let (ext, source, text) = match &d.file {
            Some(f) => {
                if !store.resolve(f).is_file() { continue; }
                (Path::new(f).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default(), f.clone(), None)
            }
            None => {
                let text = format!("# {}\n\n{}\n", d.title, d.notes);
                use sha2::{Digest, Sha256};
                (".md".to_string(), Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect(), Some(text))
            }
        };
        let title = d.title.strip_suffix(&ext).filter(|_| !ext.is_empty()).unwrap_or(&d.title);
        for dir in folders(l, d) {
            let stem = safe(title);
            let mut path = format!("{dir}/{stem}{ext}");
            let mut n = 2;
            // macOS và Windows coi tên chỉ khác hoa thường là một.
            while !used.insert(path.to_lowercase()) { path = format!("{dir}/{stem} ({n}){ext}"); n += 1; }
            let content = match &text { Some(t) => Content::Text(t.clone()), None => Content::Copy(store.resolve(&source)) };
            out.push((path, source.clone(), content));
        }
    }
    out
}

fn stat(file: &Path) -> Option<(u64, u128)> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))
}

/// Đưa cây thư mục `root` về đúng với thư viện.
pub fn sync(store: &Store, l: &Library, root: &Path) -> Res<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let list = store.folder.join("mirror.json");
    let old: BTreeMap<String, Written> = std::fs::read(&list).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let wanted = wanted(store, l);
    let keep: HashSet<&str> = wanted.iter().map(|w| w.0.as_str()).collect();
    let at = |path: &str| path.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
    let untouched = |file: &Path, w: &Written| stat(file) == Some((w.len, w.modified));
    std::fs::create_dir_all(root).map_err(|e| format!("Không tạo được thư mục {}: {e}", root.display()))?;
    // Xoá trước, ghi sau: đổi tên chỉ khác hoa thường không xoá nhầm tệp vừa ghi.
    for (path, w) in old.iter().filter(|(p, _)| !keep.contains(p.as_str())) {
        let file = at(path);
        if !untouched(&file, w) || std::fs::remove_file(&file).is_err() { continue; }
        let mut dir = file.parent();
        while let Some(d) = dir.filter(|d| *d != root && std::fs::remove_dir(d).is_ok()) { dir = d.parent(); }
    }
    let mut new = BTreeMap::new();
    let mut error = None;
    for (path, source, content) in wanted {
        let file = at(&path);
        match old.get(&path) {
            // Người dùng đã sửa, hoặc nguồn không đổi: để nguyên.
            Some(w) if file.exists() && (!untouched(&file, w) || w.source == source) => { new.insert(path, w.clone()); continue; }
            // Tệp người dùng tự đặt vào, trùng tên: không ghi đè.
            None if file.exists() => continue,
            _ => {}
        }
        let written = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| match &content {
            // Chép chứ không liên kết cứng: sửa tệp trong Documents không được làm đổi tệp gốc của thư viện.
            Content::Copy(from) => std::fs::copy(from, &file).map(|_| ()),
            Content::Text(text) => std::fs::write(&file, text),
        });
        match written {
            Ok(()) => if let Some((len, modified)) = stat(&file) { new.insert(path, Written { source, len, modified }); },
            Err(e) => error = Some(format!("Không ghi được {}: {e}", file.display())),
        }
    }
    std::fs::write(&list, serde_json::to_vec(&new).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    error.map_or(Ok(()), Err)
}
