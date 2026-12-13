//! Trích văn bản để tìm kiếm: tệp chữ, lớp chữ của PDF, OCR Tesseract (nhúng sẵn dữ liệu tiếng Việt, đã gồm chữ Latin không dấu) cho ảnh và PDF scan.
use hayro::hayro_syntax::{page::Page, Pdf};
use image::{DynamicImage, GrayImage, RgbaImage};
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
                Ok(Ok(_)) => match load_pdf(path).and_then(|pdf| ocr(pdf.pages().iter().take(OCR_PAGES).map(|p| render(p, 4000.0)))) {
                    Ok((text, conf)) => (text, ocr_status("Đã OCR trang scan", conf)),
                    Err(e) => (String::new(), format!("PDF scan {FAILED} · {e}")),
                },
                _ => (String::new(), "Không đọc được PDF hoặc tệp có mật khẩu".into()),
            }
        }
        "docx" => match docx(path) {
            Ok(text) if !text.is_empty() => (text, "Đã đọc văn bản Word".into()),
            Ok(_) => (String::new(), "Tệp Word không có chữ".into()),
            Err(e) => (String::new(), format!("Không đọc được tệp Word · {e}")),
        },
        e if IMAGE_EXTENSIONS.contains(&e) => match image::open(path).map_err(|e| e.to_string()).and_then(|img| ocr([img])) {
            Ok((text, conf)) => (text, ocr_status("Đã OCR ảnh", conf)),
            Err(e) => (String::new(), format!("Ảnh {FAILED} · {e}")),
        },
        e if crate::ai::AUDIO_EXTENSIONS.contains(&e) => match crate::ai::transcribe(path) {
            Ok(text) => (text, "Đã chép lời".into()),
            // Không chứa FAILED: needs_ai chỉ dành cho ảnh và PDF scan, không đọc lại tệp ghi âm như ảnh.
            Err(e) => (String::new(), format!("Chép lời thất bại · {e}")),
        },
        _ => (String::new(), "Định dạng này chỉ lưu tệp gốc".into()),
    }
}

/// Giới hạn phần XML giải nén, chặn tệp zip nhỏ bung ra rất lớn.
const MAX_DOCX_XML: u64 = 20_000_000;

fn docx(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let entry = archive.by_name("word/document.xml").map_err(|e| e.to_string())?;
    let mut xml = vec![];
    entry.take(MAX_DOCX_XML).read_to_end(&mut xml).map_err(|e| e.to_string())?;
    Ok(docx_text(&String::from_utf8_lossy(&xml)))
}

/// Chữ nằm trong `<w:t>`; mỗi đoạn `</w:p>` hoặc `<w:br/>` thành một dòng.
/// Đoạn kiểu Heading 1–6 của Word có `#` đứng đầu (như Markdown) để app nhận ra mục của tài liệu.
pub fn docx_text(xml: &str) -> String {
    let Ok(pattern) = regex::Regex::new(r#"<w:t(?:\s[^>]*)?>([^<]*)</w:t>|(</w:p>|<w:br\s*/>)|(<w:tab\s*/>)|<w:pStyle\s+w:val="([^"]*)"\s*/>"#) else { return String::new() };
    let mut out = String::new();
    let (mut start, mut level) = (0, 0);
    for m in pattern.captures_iter(xml) {
        if let Some(t) = m.get(1) { out.push_str(t.as_str()); }
        else if let Some(style) = m.get(4) {
            level = style.as_str().to_lowercase().strip_prefix("heading").and_then(|n| n.trim().parse::<usize>().ok()).filter(|n| (1..=6).contains(n)).unwrap_or(0);
        } else if let Some(end) = m.get(2) {
            if end.as_str() == "</w:p>" {
                if level > 0 && !out[start..].trim().is_empty() { out.insert_str(start, &format!("{} ", "#".repeat(level))); }
                out.push('\n');
                (start, level) = (out.len(), 0);
            } else { out.push('\n'); }
        } else { out.push('\t'); }
    }
    // &amp; giải mã sau cùng để "&amp;lt;" ra "&lt;".
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_string()
}

/// Số trang PDF scan tối đa được OCR khi nhập.
// shortcut: 30 trang đầu, mỗi trang vài giây; đổi sang OCR nền theo từng trang nếu hay nhập hồ sơ dày.
pub const OCR_PAGES: usize = 30;

pub const AI_DONE: &str = "Đã OCR bằng AI";
const LOW: &str = "độ tin cậy thấp, AI sẽ đọc lại khi cần";
const FAILED: &str = "chưa đọc được";
/// Dưới mức này (thang 0–100 của Tesseract) coi như đọc chưa tin được.
// shortcut: ngưỡng 60 chọn theo kinh nghiệm, chưa đo trên bản scan thật; chỉnh khi thấy AI đọc lại quá nhiều hoặc quá ít.
const MIN_CONFIDENCE: i32 = 60;

fn ocr_status(done: &str, confidence: i32) -> String {
    if confidence < MIN_CONFIDENCE { format!("{done} · {LOW}") } else { done.into() }
}

/// Ảnh hoặc PDF scan mà Tesseract không đọc được hoặc đọc với độ tin cậy thấp, và AI chưa thử đọc.
pub fn needs_ai(status: Option<&str>) -> bool {
    status.is_some_and(|s| (s.contains(LOW) || s.contains(FAILED)) && !s.contains("AI chưa đọc được"))
}

/// Ảnh trang (JPEG, cạnh dài tối đa 1600 px) để gửi cho AI đọc.
pub fn jpeg_pages(path: &Path, max_pages: usize) -> Result<Vec<Vec<u8>>, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "pdf" { return Ok(vec![jpeg(image::open(path).map_err(|e| e.to_string())?)?]); }
    load_pdf(path)?.pages().iter().take(max_pages).map(|p| jpeg(render(p, 4000.0))).collect()
}

fn jpeg(img: DynamicImage) -> Result<Vec<u8>, String> {
    let img = if img.width().max(img.height()) > 1600 { img.resize(1600, 1600, image::imageops::FilterType::Triangle) } else { img };
    let mut out = vec![];
    DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(out)
}

/// OCR bằng Tesseract với dữ liệu tiếng Việt nhúng trong file chạy (bản nhúng chỉ nạp được một ngôn ngữ).
/// Trả văn bản và độ tin cậy thấp nhất giữa các trang.
pub fn ocr(images: impl IntoIterator<Item = DynamicImage>) -> Result<(String, i32), String> {
    let api = tesseract_rs::TesseractAPI::new();
    api.init_embedded("vie").map_err(|e| e.to_string())?;
    let (mut pages, mut confidence) = (vec![], 100);
    for img in images {
        // Ghép lên nền trắng: PNG nền trong suốt bỏ kênh alpha sẽ thành chữ đen trên nền đen.
        let rgba = img.to_rgba8();
        let gray = GrayImage::from_fn(img.width(), img.height(), |x, y| {
            let [r, g, b, a] = rgba.get_pixel(x, y).0.map(u32::from);
            image::Luma([((r * 299 + g * 587 + b * 114) / 1000 * a / 255 + 255 - a) as u8])
        });
        api.set_image(gray.as_raw(), gray.width() as i32, gray.height() as i32, 1, gray.width() as i32).map_err(|e| e.to_string())?;
        pages.push(api.get_utf8_text().map_err(|e| e.to_string())?.trim().to_string());
        confidence = confidence.min(api.mean_text_conf().map_err(|e| e.to_string())?);
    }
    let text = pages.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n");
    if text.is_empty() { Err("không nhận ra chữ".into()) } else { Ok((text, confidence)) }
}

fn load_pdf(path: &Path) -> Result<Pdf, String> {
    Pdf::new(std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| format!("không mở được PDF ({e:?})"))
}

/// Ảnh nhỏ trang đầu (JPEG, cạnh dài 480 px) cho thẻ tài liệu.
pub fn thumbnail(path: &Path) -> Result<Vec<u8>, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let img = if ext == "pdf" {
        render(load_pdf(path)?.pages().first().ok_or("PDF không có trang")?, 480.0)
    } else { image::open(path).map_err(|e| e.to_string())? };
    let mut out = vec![];
    DynamicImage::ImageRgb8(img.thumbnail(480, 480).to_rgb8()).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Dựng nguyên trang PDF thành ảnh khoảng 300 DPI (cạnh dài tối đa `max_side` px), nên đọc được mọi kiểu nén của bản scan
/// (JPEG, Flate, CCITT, JBIG2, JPEG 2000) và trang ghép từ nhiều ảnh.
fn render(page: &Page, max_side: f32) -> DynamicImage {
    let (w, h) = page.render_dimensions();
    let scale = (300.0 / 72.0_f32).min(max_side / w.max(h).max(1.0));
    let settings = hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: hayro::vello_cpu::color::palette::css::WHITE };
    let pixmap = hayro::render(page, &hayro::RenderCache::new(), &Default::default(), &Default::default(), &settings);
    let (pw, ph) = (pixmap.width() as u32, pixmap.height() as u32);
    // Nền trắng nên pixmap đã đục; RGBA premultiplied trùng RGBA thường.
    RgbaImage::from_raw(pw, ph, pixmap.data_as_u8_slice().to_vec()).map(DynamicImage::ImageRgba8).unwrap_or_else(|| DynamicImage::new_luma8(1, 1))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn docx_giu_kieu_heading_thanh_dau_thang() {
        let xml = r#"<w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Mục tiêu</w:t></w:r></w:p><w:p><w:r><w:t>Nội dung thường.</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Bối cảnh</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr></w:p><w:p><w:r><w:t>Hết</w:t></w:r></w:p></w:body>"#;
        // Heading trống không để lại dấu; kiểu khác (Normal, ListParagraph) không thành mục.
        assert_eq!(super::docx_text(xml), "# Mục tiêu\nNội dung thường.\n## Bối cảnh\n\nHết");
    }

    #[test]
    fn ocr_doc_anh_va_pdf_scan_tieng_viet() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for file in ["ocr-vi.jpg", "ocr-scan.pdf", "ocr-transparent.png", "ocr-ccitt.pdf", "ocr-jbig2.pdf", "ocr-jpx.pdf"] {
            let (text, status) = super::read(&dir.join(file));
            assert!(status.starts_with("Đã OCR") && !super::needs_ai(Some(&status)), "{file}: {status}");
            assert!(text.contains("Napas") && text.contains("14 ngày"), "{file}: {text}"); // ảnh 1 bit có thể sai vài dấu
        }
        assert!(super::needs_ai(Some(&super::ocr_status("Đã OCR ảnh", 40))) && super::needs_ai(Some("Ảnh chưa đọc được · x")));
        assert!(!super::needs_ai(Some("Ảnh chưa đọc được · x · AI chưa đọc được: lỗi")) && !super::needs_ai(Some(super::AI_DONE)));
        assert_eq!(super::jpeg_pages(&dir.join("ocr-scan.pdf"), 5).unwrap().len(), 1);
        for f in ["ocr-scan.pdf", "ocr-transparent.png"] {
            let thumb = image::load_from_memory(&super::thumbnail(&dir.join(f)).unwrap()).unwrap();
            assert!(thumb.width().max(thumb.height()) <= 480 && thumb.width() > 50, "{f}");
        }
    }
}
