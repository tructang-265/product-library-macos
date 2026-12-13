//! Đọc chữ từ trang web công khai để tài liệu chỉ có liên kết vẫn tóm tắt và tìm kiếm được.
//! Không đăng nhập, không chạy JavaScript: trang cần đăng nhập hoặc dựng bằng JavaScript sẽ báo không có chữ.
use regex::Regex;
use std::io::Read;
use std::net::IpAddr;
use std::sync::LazyLock;
use std::time::Duration;

pub const DONE: &str = "Đã đọc trang liên kết";
pub const FAILED: &str = "Không tải được trang liên kết";

const MAX_BYTES: u64 = 2_000_000;
const MAX_CHARS: usize = 100_000;
/// Dưới mức này coi như trang không có nội dung đọc được (thường là trang đăng nhập hoặc trang dựng bằng JavaScript).
const MIN_CHARS: usize = 80;

static DROP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<script\b.*?</script>|<style\b.*?</style>|<noscript\b.*?</noscript>|<svg\b.*?</svg>|<!--.*?-->").unwrap());
static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)</?(?:p|div|br|li|ul|ol|h[1-6]|tr|table|section|article|header|footer|nav|blockquote|pre|td|th)\b(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap());
static MAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<main\b[^>]*>(.*?)(?:</main>|\z)").unwrap());
static ARTICLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<article\b[^>]*>(.*?)(?:</article>|\z)").unwrap());
static NUMERIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#(x[0-9a-fA-F]{1,6}|[0-9]{1,7});").unwrap());

/// Chữ của trang, hoặc lý do không đọc được (không chứa dấu chấm cuối, để ghép vào trạng thái).
// shortcut: chỉ kiểm host của liên kết gốc, chuyển hướng (tối đa 5 lần) không kiểm lại; đủ cho liên kết người dùng tự dán.
pub fn fetch(url: &str) -> Result<String, String> {
    if !public_host(url) { return Err("chỉ đọc trang công khai trên internet".into()); }
    let response = ureq::get(url).timeout(Duration::from_secs(15)).set("User-Agent", "Mozilla/5.0 (Product Library)").call()
        .map_err(|e| match e { ureq::Error::Status(code, _) => format!("trang trả lỗi {code}"), e => e.to_string() })?;
    let kind = response.content_type().to_lowercase();
    if !(kind.starts_with("text/") || kind.contains("html") || kind.contains("xml")) {
        return Err(format!("loại nội dung {kind} chưa hỗ trợ; tải tệp về rồi nhập tệp"));
    }
    let mut body = vec![];
    response.into_reader().take(MAX_BYTES).read_to_end(&mut body).map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&body);
    let text = if kind.starts_with("text/plain") { clean_lines(&raw) } else { html_text(&raw) };
    if text.chars().count() < MIN_CHARS { return Err("trang gần như không có chữ (có thể cần đăng nhập hoặc dựng bằng JavaScript)".into()); }
    Ok(text.chars().take(MAX_CHARS).collect())
}

/// Từ chối localhost, tên nội bộ và địa chỉ IP riêng, để app không đọc dịch vụ trong máy hay mạng nội bộ.
fn public_host(url: &str) -> bool {
    let rest = url.split_once("://").map_or("", |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let host = if let Some(v6) = authority.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    let host = host.to_lowercase();
    if host.is_empty() || host == "localhost" || host.ends_with(".local") || host.ends_with(".internal") || host.ends_with(".localhost") { return false; }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast()),
        Ok(IpAddr::V6(ip)) => !(ip.is_loopback() || ip.is_unspecified() || (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80),
        Err(_) => host.contains('.'),
    }
}

fn decode(text: &str) -> String {
    let named = text.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'");
    let numeric = NUMERIC.replace_all(&named, |c: &regex::Captures| {
        let code = &c[1];
        let n = code.strip_prefix('x').map_or_else(|| code.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
        n.and_then(char::from_u32).map_or(String::new(), String::from)
    }).into_owned();
    // &amp; giải mã sau cùng để "&amp;lt;" ra "&lt;".
    numeric.replace("&amp;", "&")
}

fn clean_lines(text: &str) -> String {
    text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Chữ của trang; có `<main>` hoặc `<article>` đủ dài thì chỉ lấy phần đó để bỏ menu và chân trang.
/// Trang bị cắt ở `MAX_BYTES` có thể thiếu thẻ đóng, nên thẻ đóng không bắt buộc.
pub fn html_text(html: &str) -> String {
    let without = DROP.replace_all(html, " ");
    let text = |part: &str| clean_lines(&decode(&TAG.replace_all(&BLOCK.replace_all(part, "\n"), " ")));
    let picked = [&*MAIN, &*ARTICLE].iter().filter_map(|re| re.captures(&without)).map(|c| text(&c[1])).find(|t| t.chars().count() >= MIN_CHARS)
        .unwrap_or_else(|| text(&without));
    skip_menu(&picked)
}

/// Đầu trang thường là menu hoặc danh sách ngôn ngữ: một chuỗi dài các dòng ngắn trước đoạn văn đầu tiên.
/// Từ 15 dòng ngắn liên tiếp trở lên thì bỏ chuỗi đó, giữ dòng ngay trước đoạn văn (thường là tiêu đề).
// shortcut: ngưỡng 15 dòng và 60 ký tự chọn theo kinh nghiệm trên vài trang, chưa đo trên nhiều loại trang.
fn skip_menu(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    match lines.iter().position(|l| l.chars().count() >= 60) {
        Some(i) if i >= 15 => lines[i - 1..].join("\n"),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_thanh_chu_bo_script_style_va_giai_ma() {
        let html = "<html><head><style>p{color:red}</style><script>var a = '<b>x</b>';</script></head><body><h1>Hoàn tiền</h1><p>Hạn <b>14 ngày</b> &amp; &lt;đối soát&gt;</p><ul><li>Một&nbsp;dòng</li><li>&#272;ủ &#x111;iều kiện</li></ul><!-- ẩn --></body></html>";
        assert_eq!(html_text(html), "Hoàn tiền\nHạn 14 ngày & <đối soát>\nMột dòng\nĐủ điều kiện");
    }

    #[test]
    fn uu_tien_main_bo_menu_va_chan_trang() {
        let body = "Nội dung chính của bài viết gồm nhiều câu để đủ dài, mô tả quy trình hoàn tiền trong vòng 14 ngày làm việc.";
        let page = format!("<body><nav>Trang chủ</nav><main><h1>Hoàn tiền</h1><p>{body}</p></main><footer>Bản quyền</footer></body>");
        assert_eq!(html_text(&page), format!("Hoàn tiền\n{body}"));
        // <main> quá ngắn (trang dựng bằng JavaScript) thì quay về toàn bộ trang.
        assert_eq!(html_text("<nav>Menu</nav><main>Ngắn</main>"), "Menu\nNgắn");
    }

    #[test]
    fn bo_danh_sach_ngan_o_dau_va_chiu_duoc_trang_bi_cat() {
        let menu: String = (0..20).map(|i| format!("<li>Mục {i}</li>")).collect();
        let body = "Đoạn văn đầu tiên đủ dài để nhận ra là nội dung thật chứ không phải mục menu của trang web.";
        // Không có thẻ đóng </main> như khi trang bị cắt.
        let page = format!("<main><ul>{menu}</ul><h1>Tiêu đề</h1><p>{body}</p>");
        assert_eq!(html_text(&page), format!("Tiêu đề\n{body}"));
        // Ít dòng ngắn ở đầu (tiêu đề thường) thì giữ nguyên.
        assert!(html_text(&format!("<main><h1>A</h1><h2>B</h2><p>{body}</p></main>")).starts_with("A\nB\n"));
    }

    #[test]
    fn thuoc_tinh_chua_dau_lon_hon_khong_lam_ro_chu() {
        assert_eq!(html_text(r#"<p>Một <span data-mw='{"a":">","b":"rác"}' title="x>y">hai</span> ba</p>"#), "Một hai ba");
    }

    #[test]
    fn chi_doc_trang_cong_khai() {
        for ok in ["https://vnexpress.net/bai-viet", "http://8.8.8.8/x", "https://user@example.com:8443/a?b=1"] { assert!(public_host(ok), "{ok}"); }
        for bad in ["http://localhost:3000", "http://127.0.0.1/a", "https://192.168.1.5", "http://10.0.0.1", "http://[::1]/", "http://wiki.local/x", "http://intranet/x", "http://169.254.169.254/latest", "https://ten.internal/"] {
            assert!(!public_host(bad), "{bad}");
        }
    }
}
