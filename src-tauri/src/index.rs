//! Trích văn bản để tìm kiếm: tệp chữ, lớp chữ của PDF, OCR Tesseract (nhúng sẵn dữ liệu tiếng Việt, đã gồm chữ Latin không dấu) cho ảnh và PDF scan.
use image::{DynamicImage, GrayImage, RgbImage};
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
                Ok(Ok(_)) => match pdf_images(path).and_then(|pages| ocr(&pages)) {
                    Ok((text, conf)) => (text, ocr_status("Đã OCR trang scan", conf)),
                    Err(e) => (String::new(), format!("PDF scan {FAILED} · {e}")),
                },
                _ => (String::new(), "Không đọc được PDF hoặc tệp có mật khẩu".into()),
            }
        }
        e if IMAGE_EXTENSIONS.contains(&e) => match image::open(path).map_err(|e| e.to_string()).and_then(|img| ocr(&[img])) {
            Ok((text, conf)) => (text, ocr_status("Đã OCR ảnh", conf)),
            Err(e) => (String::new(), format!("Ảnh {FAILED} · {e}")),
        },
        _ => (String::new(), "Định dạng này chỉ lưu tệp gốc".into()),
    }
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
    let pages = if ext == "pdf" { pdf_images(path)? } else { vec![image::open(path).map_err(|e| e.to_string())?] };
    pages.into_iter().take(max_pages).map(|img| {
        let img = if img.width().max(img.height()) > 1600 { img.resize(1600, 1600, image::imageops::FilterType::Triangle) } else { img };
        let mut jpeg = vec![];
        DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
        Ok(jpeg)
    }).collect()
}

/// OCR bằng Tesseract với dữ liệu tiếng Việt nhúng trong file chạy (bản nhúng chỉ nạp được một ngôn ngữ).
/// Trả văn bản và độ tin cậy thấp nhất giữa các trang.
pub fn ocr(images: &[DynamicImage]) -> Result<(String, i32), String> {
    if images.is_empty() { return Err("không có ảnh trang".into()); }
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

/// Ảnh của các trang PDF scan: ảnh JPEG, hoặc ảnh thô xám/RGB 8 bit và đen trắng 1 bit (nén Flate hoặc không nén).
// shortcut: không dựng lại trang; ảnh JBIG2/CCITT/JPEG2000 bị bỏ qua. Dùng PDFium nếu gặp nhiều bản scan kiểu này.
pub fn pdf_images(path: &Path) -> Result<Vec<DynamicImage>, String> {
    let doc = lopdf::Document::load(path).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for (_, page) in doc.get_pages().into_iter().take(OCR_PAGES) {
        out.extend(doc.get_page_images(page).unwrap_or_default().iter().filter_map(|img| decode(&doc, img)));
    }
    if out.is_empty() { Err("không tìm thấy ảnh trang ở định dạng hỗ trợ".into()) } else { Ok(out) }
}

fn decode(doc: &lopdf::Document, img: &lopdf::xobject::PdfImage) -> Option<DynamicImage> {
    let filters = img.filters.clone().unwrap_or_default();
    if filters.iter().any(|f| f == "DCTDecode") { return image::load_from_memory(img.content).ok(); }
    let data = match filters.as_slice() {
        [] => img.content.to_vec(),
        [f] if f == "FlateDecode" => doc.get_object(img.id).ok()?.as_stream().ok()?.decompressed_content().ok()?,
        _ => return None,
    };
    raw_image(data, img.width as u32, img.height as u32, img.bits_per_component.unwrap_or(8))
}

/// Số kênh suy từ độ dài dữ liệu, vì không gian màu ICC chỉ là tham chiếu.
fn raw_image(data: Vec<u8>, w: u32, h: u32, bits: i64) -> Option<DynamicImage> {
    let (pixels, row) = ((w * h) as usize, w.div_ceil(8) as usize);
    match bits {
        8 if data.len() == pixels => GrayImage::from_raw(w, h, data).map(DynamicImage::ImageLuma8),
        8 if data.len() == pixels * 3 => RgbImage::from_raw(w, h, data).map(DynamicImage::ImageRgb8),
        1 if data.len() >= row * h as usize => Some(DynamicImage::ImageLuma8(GrayImage::from_fn(w, h, |x, y| {
            image::Luma([if data[y as usize * row + x as usize / 8] >> (7 - x % 8) & 1 == 1 { 255 } else { 0 }])
        }))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn ocr_doc_anh_va_pdf_scan_tieng_viet() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for file in ["ocr-vi.jpg", "ocr-scan.pdf", "ocr-transparent.png"] {
            let (text, status) = super::read(&dir.join(file));
            assert!(status.starts_with("Đã OCR") && !super::needs_ai(Some(&status)), "{file}: {status}");
            assert!(text.contains("Biên bản họp với Napas") && text.contains("14 ngày"), "{file}: {text}");
        }
        assert!(super::needs_ai(Some(&super::ocr_status("Đã OCR ảnh", 40))) && super::needs_ai(Some("Ảnh chưa đọc được · x")));
        assert!(!super::needs_ai(Some("Ảnh chưa đọc được · x · AI chưa đọc được: lỗi")) && !super::needs_ai(Some(super::AI_DONE)));
        assert_eq!(super::jpeg_pages(&dir.join("ocr-scan.pdf"), 5).unwrap().len(), 1);
    }
}
