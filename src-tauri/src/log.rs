//! Nhật ký thao tác cục bộ: mỗi dòng một sự kiện gồm giờ, tên thao tác, id và kết quả.
//! Không ghi nội dung tài liệu, ghi chú, đường dẫn hay khoá API; lỗi chỉ giữ mã `ERR-…` nếu có.
//! Ghi lỗi hay quá dung lượng không bao giờ được làm hỏng thao tác của người dùng.
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

pub const FILE: &str = "app.log";
/// Quá mức này thì đổi `app.log` thành `app.log.1` (ghi đè bản cũ) và ghi file mới.
const MAX_BYTES: u64 = 1_000_000;

/// Tên thao tác và id (id tài liệu hoặc mã REQ) của một yêu cầu `act`; bỏ mọi trường khác.
pub fn describe(action: &impl serde::Serialize) -> (String, Option<String>) {
    let v = serde_json::to_value(action).unwrap_or(Value::Null);
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    (text("type").unwrap_or_else(|| "?".into()), text("id").or_else(|| text("code")))
}

/// Mã `ERR-XXX-000` đầu tiên trong thông báo lỗi, hoặc "lỗi".
fn error_code(message: &str) -> String {
    let start = message.find("ERR-").unwrap_or(message.len());
    let code: String = message[start..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    if code.is_empty() { "lỗi".into() } else { code }
}

pub fn line(op: &str, id: Option<&str>, error: Option<&str>) -> String {
    let mut entry = json!({"t": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), "op": op, "ok": error.is_none()});
    if let Some(id) = id { entry["id"] = json!(id); }
    if let Some(e) = error { entry["error"] = json!(error_code(e)); }
    entry.to_string()
}

pub fn write(folder: &Path, op: &str, id: Option<&str>, error: Option<&str>) {
    let path = folder.join(FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) { let _ = std::fs::rename(&path, folder.join(format!("{FILE}.1"))); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = writeln!(f, "{}", line(op, id, error)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dong_log_chi_co_thao_tac_id_va_ma_loi() {
        let (op, id) = describe(&json!({"type": "saveDocument", "id": "abc", "title": "BÍ MẬT", "notes": "nội dung riêng"}));
        assert_eq!((op.as_str(), id.as_deref()), ("saveDocument", Some("abc")));
        let ok: Value = serde_json::from_str(&line(&op, id.as_deref(), None)).unwrap();
        assert_eq!((ok["op"].as_str(), ok["id"].as_str(), ok["ok"].as_bool()), (Some("saveDocument"), Some("abc"), Some(true)));
        // Mã REQ thay cho id; thông báo lỗi chứa tên mục chỉ giữ mã ERR.
        assert_eq!(describe(&json!({"type": "moveRequirement", "code": "REQ-001", "section": "Mật"})).1.as_deref(), Some("REQ-001"));
        let err = line("setSections", None, Some("ERR-BRD-001 · Mục Quy tắc riêng còn 2 REQ."));
        assert!(err.contains("ERR-BRD-001") && !err.contains("Quy tắc") && !err.contains("riêng"), "{err}");
        assert!(line("x", None, Some("không tải được https://noi-bo/trang")).contains("\"lỗi\""));
    }

    #[test]
    fn ghi_file_va_xoay_khi_qua_dung_luong() {
        let dir = std::env::temp_dir().join(format!("pl-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir, "a", Some("1"), None);
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap().lines().count(), 1);
        std::fs::write(dir.join(FILE), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        write(&dir, "b", None, None);
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap().lines().count(), 1);
        assert_eq!(std::fs::metadata(dir.join(format!("{FILE}.1"))).unwrap().len(), MAX_BYTES + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
