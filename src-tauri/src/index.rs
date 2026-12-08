//! Trích văn bản để tìm kiếm. Bản Rust chưa OCR ảnh (bản Swift dùng Apple Vision).
use std::path::Path;

pub const WAITING: &str = "Đang chờ đọc nội dung";
pub const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "heic", "tif", "tiff", "webp", "bmp"];

pub fn read(path: &Path) -> (String, String) {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "txt" | "md" | "csv" => match std::fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => (text, "Đã đọc văn bản".into()),
                Err(_) => (String::new(), "Tệp không phải UTF-8".into()),
            },
            Err(e) => (String::new(), format!("Không trích xuất được văn bản · {e}")),
        },
        "pdf" => {
            // pdf-extract có thể panic với PDF lạ; chặn lại để không làm sập app.
            let owned = path.to_path_buf();
            match std::panic::catch_unwind(move || pdf_extract::extract_text(&owned)) {
                Ok(Ok(text)) if !text.trim().is_empty() => (text.trim().to_string(), "Đã đọc văn bản PDF".into()),
                Ok(Ok(_)) => (String::new(), "PDF không có lớp văn bản (bản này chưa OCR trang scan)".into()),
                _ => (String::new(), "Không đọc được PDF hoặc tệp có mật khẩu".into()),
            }
        }
        e if IMAGE_EXTENSIONS.contains(&e) => (String::new(), "Ảnh: bản này chưa OCR, chỉ lưu tệp gốc".into()),
        _ => (String::new(), "Định dạng này chỉ lưu tệp gốc".into()),
    }
}
