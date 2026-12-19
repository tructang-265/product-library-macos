//! Đăng nhập Google (OAuth 2.0 cho ứng dụng máy tính: cổng cục bộ + PKCE) và lấy email chỉ đọc qua Gmail MCP.
//! Người dùng tự tạo ứng dụng OAuth trên Google Cloud và dán Client ID; app không giữ khoá nào của bên thứ ba.
//! Chỉ xin quyền `gmail.readonly`, nên dù máy chủ có công cụ gửi/xoá thư, token này không gọi được chúng.
use crate::connectors::{Connector, Session};
use crate::store::Intake;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Res<T> = Result<T, String>;

pub const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
pub const MAX_THREADS: usize = 25;
const MAX_MESSAGE_CHARS: usize = 8_000;
const MAX_TEXT_CHARS: usize = 40_000;

pub struct Endpoints<'a> { pub auth: &'a str, pub token: &'a str }
pub const GOOGLE: Endpoints<'static> = Endpoints { auth: "https://accounts.google.com/o/oauth2/v2/auth", token: "https://oauth2.googleapis.com/token" };

pub struct Tokens { pub access: String, pub refresh: String, pub expires_at: u64 }

/// Không in token ra, kể cả khi lỡ dùng `{:?}` trong log hay thông báo lỗi.
impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("Tokens(đã ẩn)") }
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// 32 byte ngẫu nhiên mã hoá base64url (43 ký tự), dùng làm code_verifier và state.
fn random_text() -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

fn challenge(verifier: &str) -> String { URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) }

fn enc(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn dec(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let pair = if bytes[i] == b'%' && i + 2 < bytes.len() { hex(bytes[i + 1]).zip(hex(bytes[i + 2])) } else { None };
        match (bytes[i], pair) {
            (_, Some((h, l))) => { out.push(h * 16 + l); i += 3; }
            (b'+', _) => { out.push(b' '); i += 1; }
            (b, _) => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn auth_url(ep: &Endpoints, client_id: &str, redirect: &str, challenge: &str, state: &str) -> String {
    format!("{}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        ep.auth, enc(client_id), enc(redirect), enc(SCOPE), challenge, state)
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let page = format!("<!doctype html><meta charset=\"utf-8\"><title>Product Library</title><body style=\"font-family:system-ui;margin:3rem\">{body}</body>");
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
}

/// Chờ trình duyệt chuyển hướng về cổng cục bộ. Bỏ qua yêu cầu lạ (favicon, state sai) và chờ tiếp tới hết hạn.
fn wait_for_code(listener: &TcpListener, state: &str, wait: Duration) -> Res<String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + wait;
    loop {
        if Instant::now() > deadline { return Err("Hết thời gian chờ đăng nhập Google. Bấm đăng nhập để thử lại.".into()); }
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => { std::thread::sleep(Duration::from_millis(100)); continue; }
            Err(e) => return Err(e.to_string()),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buffer = [0u8; 4096];
        let n = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..n]).into_owned();
        let query = request.lines().next().unwrap_or("").split(' ').nth(1).and_then(|t| t.split_once('?')).map(|x| x.1).unwrap_or("");
        let get = |k: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| dec(v)));
        if get("state").as_deref() != Some(state) || (get("code").is_none() && get("error").is_none()) {
            respond(&mut stream, "400 Bad Request", "Yêu cầu không hợp lệ.");
            continue;
        }
        if let Some(error) = get("error") {
            respond(&mut stream, "200 OK", "Đăng nhập Google chưa hoàn tất. Quay lại Product Library.");
            return Err(if error == "access_denied" { "Bạn đã từ chối cấp quyền cho ứng dụng.".into() } else { format!("Google báo lỗi khi đăng nhập: {error}") });
        }
        respond(&mut stream, "200 OK", "Đã đăng nhập Google. Bạn có thể đóng tab này và quay lại Product Library.");
        return Ok(get("code").unwrap_or_default());
    }
}

fn token_error(code: u16, body: &Value) -> String {
    match body["error"].as_str().unwrap_or("") {
        "invalid_client" => "Client ID hoặc secret không đúng, hoặc ứng dụng OAuth không phải loại Desktop.".into(),
        "invalid_grant" => "Phiên đăng nhập Google đã hết hạn hoặc bị thu hồi. Hãy đăng nhập lại.".into(),
        "" => format!("Google từ chối yêu cầu đăng nhập ({code})."),
        e => format!("Google từ chối yêu cầu đăng nhập ({code}): {e}."),
    }
}

fn token_request(url: &str, form: &[(&str, &str)]) -> Res<Tokens> {
    let body: Value = match ureq::post(url).timeout(Duration::from_secs(20)).send_form(form) {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => return Err(token_error(code, &r.into_json().unwrap_or(Value::Null))),
        Err(e) => return Err(format!("Không kết nối được Google: {e}")),
    };
    let access = body["access_token"].as_str().filter(|t| !t.is_empty()).ok_or("Google không trả token truy cập.")?;
    Ok(Tokens { access: access.into(), refresh: body["refresh_token"].as_str().unwrap_or("").into(), expires_at: now() + body["expires_in"].as_u64().unwrap_or(3600) })
}

/// Đăng nhập: mở trình duyệt tới Google, chờ chuyển hướng về cổng cục bộ, đổi mã lấy token.
/// `open` mở địa chỉ trong trình duyệt (tách ra để test không cần trình duyệt).
pub fn login(client_id: &str, secret: &str, ep: &Endpoints, open: &dyn Fn(&str) -> Res<()>, wait: Duration) -> Res<Tokens> {
    if client_id.trim().is_empty() { return Err("Nhập Client ID của ứng dụng OAuth trước.".into()); }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Không mở được cổng cục bộ để nhận đăng nhập: {e}"))?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr().map_err(|e| e.to_string())?.port());
    let (verifier, state) = (random_text(), random_text());
    open(&auth_url(ep, client_id, &redirect, &challenge(&verifier), &state))?;
    let code = wait_for_code(&listener, &state, wait)?;
    let mut form = vec![("client_id", client_id), ("code", code.as_str()), ("code_verifier", verifier.as_str()), ("grant_type", "authorization_code"), ("redirect_uri", redirect.as_str())];
    if !secret.is_empty() { form.push(("client_secret", secret)); }
    let tokens = token_request(ep.token, &form)?;
    if tokens.refresh.is_empty() { return Err("Google không trả refresh token. Gỡ quyền của ứng dụng trong tài khoản Google rồi đăng nhập lại.".into()); }
    Ok(tokens)
}

/// Token truy cập còn hạn của connector, làm mới bằng refresh token khi cần. Trả (token, có đổi dữ liệu cần lưu).
pub fn bearer(c: &mut Connector, ep: &Endpoints) -> Res<(String, bool)> {
    let o = c.oauth.as_mut().ok_or("Connector chưa đặt ứng dụng OAuth.")?;
    if o.refresh_token.is_empty() { return Err("Chưa đăng nhập Google. Bấm \"Đăng nhập Google\".".into()); }
    if !o.access_token.is_empty() && o.expires_at > now() + 60 { return Ok((o.access_token.clone(), false)); }
    let mut form = vec![("client_id", o.client_id.as_str()), ("refresh_token", o.refresh_token.as_str()), ("grant_type", "refresh_token")];
    if !o.client_secret.is_empty() { form.push(("client_secret", o.client_secret.as_str())); }
    let t = token_request(ep.token, &form)?;
    o.access_token = t.access;
    o.expires_at = t.expires_at;
    if !t.refresh.is_empty() { o.refresh_token = t.refresh; }
    Ok((o.access_token.clone(), true))
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Fetched {
    pub found: usize, pub added: usize, pub known: usize, pub failed: usize, pub updated: usize,
    /// (sourceKey, nội dung cả chuỗi) của chuỗi đang chờ hoặc đang theo dõi, để app nối thư mới.
    #[serde(skip)] pub threads: Vec<(String, String)>,
}

struct Mail { title: String, content: String, sender: String, date: Option<String>, link: Option<String> }

fn cut(text: &str, max: usize) -> String { text.chars().take(max).collect() }

/// Gộp các thư trong một chuỗi thành một tài liệu. Không có nội dung nào thì bỏ qua.
fn thread_mail(thread: &Value) -> Option<Mail> {
    let messages = thread["messages"].as_array().filter(|m| !m.is_empty())?;
    let text = |m: &Value, k: &str| m[k].as_str().unwrap_or("").trim().to_string();
    let parts: Vec<String> = messages.iter().filter_map(|m| {
        let body = Some(text(m, "plaintextBody")).filter(|b| !b.is_empty()).unwrap_or_else(|| text(m, "snippet"));
        (!body.is_empty()).then(|| format!("Từ: {}\nNgày: {}\n\n{}", text(m, "sender"), text(m, "date"), cut(&body, MAX_MESSAGE_CHARS)))
    }).collect();
    if parts.is_empty() { return None; }
    let title = Some(text(&messages[0], "subject")).filter(|t| !t.is_empty()).unwrap_or_else(|| "(Không có tiêu đề)".into());
    let link = thread["viewUrl"].as_str().or_else(|| messages[0]["viewUrl"].as_str()).and_then(|u| crate::model::clean_link(u).ok().flatten());
    Some(Mail { title: cut(&title, 200), content: cut(&parts.join("\n\n---\n\n"), MAX_TEXT_CHARS), sender: text(&messages[0], "sender"),
                date: Some(text(&messages[messages.len() - 1], "date")).filter(|d| !d.is_empty()), link })
}

/// Tìm chuỗi thư theo câu tìm kiếm Gmail và đưa từng chuỗi chưa có vào Hộp thư đến qua `intake`.
/// `c.token` phải là token truy cập còn hạn. Chỉ đọc: không gọi công cụ nào ngoài search_threads và get_thread.
// shortcut: lấy tối đa MAX_THREADS chuỗi mới nhất, không lật trang; mỗi chuỗi đang theo dõi tốn thêm một lượt get_thread.
pub fn fetch_emails(c: &Connector, query: &str, intake: &Intake, watched: &[String]) -> Res<Fetched> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 300 { return Err("Nhập câu tìm kiếm Gmail (tối đa 300 ký tự), ví dụ in:inbox newer_than:7d.".into()); }
    let (mut session, _) = Session::open(c)?;
    let found = session.call_tool("search_threads", json!({"query": query, "pageSize": MAX_THREADS}))?;
    let threads: Vec<&Value> = found["threads"].as_array().map(|a| a.iter().take(MAX_THREADS).collect()).unwrap_or_default();
    let mut out = Fetched { found: threads.len(), ..Fetched::default() };
    for t in threads {
        let Some(id) = t["id"].as_str().filter(|s| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric())) else { out.failed += 1; continue };
        let key = format!("gmail:{id}");
        let known = intake.has(&key)?;
        if known { out.known += 1; }
        if known && !watched.contains(&key) { continue; }
        let thread = session.call_tool("get_thread", json!({"threadId": id, "messageFormat": "PLAIN_TEXT"}))?;
        if known {
            if let Some(m) = thread_mail(&thread) { out.threads.push((key, m.content.trim().to_string())); }
            continue;
        }
        let added = thread_mail(&thread).is_some_and(|m| {
            intake.ingest("", "email", &m.title, &m.content, &key, Some(m.sender.as_str()), m.date.as_deref(), None, None, Some("Gmail"), m.link.as_deref()).is_ok()
        });
        if added { out.added += 1 } else { out.failed += 1 }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use std::io::BufRead;
    use std::io::BufReader;
    use std::sync::{Arc, Mutex};

    /// Đọc một yêu cầu HTTP: (dòng đầu, các header chữ thường, thân).
    fn read_request(stream: &TcpStream) -> (String, String, String) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let (mut headers, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some(v) = line.to_lowercase().strip_prefix("content-length:") { length = v.trim().parse().unwrap(); }
            if line == "\r\n" { break; }
            headers.push_str(&line.to_lowercase());
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        (first, headers, String::from_utf8(body).unwrap())
    }

    fn json_reply(stream: &mut TcpStream, extra: &str, body: &Value) {
        let json = body.to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len()).unwrap();
    }

    /// Máy chủ token giả: kiểm code_verifier khớp code_challenge đã gửi trong địa chỉ đăng nhập.
    fn token_server(expect: Vec<(&'static str, Value)>, seen: Arc<Mutex<Vec<String>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/token", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for (stream, (_, reply)) in listener.incoming().zip(expect) {
                let mut stream = stream.unwrap();
                let (_, _, body) = read_request(&stream);
                seen.lock().unwrap().push(body);
                json_reply(&mut stream, "", &reply);
            }
        });
        url
    }

    fn query_of(url: &str, key: &str) -> String {
        url.split_once('?').unwrap().1.split('&').find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == key).map(|(_, v)| dec(v))).unwrap()
    }

    #[test]
    fn pkce_va_ma_hoa_theo_chuan() {
        // Ví dụ trong RFC 7636 phụ lục B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(dec(&enc("4/0A x+é&=")), "4/0A x+é&=");
        assert_eq!(dec("a%2Fb+c%"), "a/b c%");
        let (a, b) = (random_text(), random_text());
        assert!(a.len() == 43 && a != b);
    }

    #[test]
    fn dang_nhap_doi_ma_lay_token_va_bo_qua_yeu_cau_la() {
        let seen = Arc::new(Mutex::new(vec![]));
        let token = token_server(vec![("exchange", json!({"access_token": "acc-1", "refresh_token": "ref-1", "expires_in": 3600}))], seen.clone());
        let ep = Endpoints { auth: "https://accounts.example/auth", token: &token };
        let challenge_seen = Arc::new(Mutex::new(String::new()));
        let cs = challenge_seen.clone();
        let open = move |url: &str| -> Res<()> {
            assert!(url.starts_with("https://accounts.example/auth?client_id=cid-1&"));
            assert!(query_of(url, "scope") == SCOPE && query_of(url, "code_challenge_method") == "S256" && query_of(url, "access_type") == "offline");
            *cs.lock().unwrap() = query_of(url, "code_challenge");
            let (redirect, state) = (query_of(url, "redirect_uri"), query_of(url, "state"));
            std::thread::spawn(move || {
                // Yêu cầu có state sai và yêu cầu không mã đều bị bỏ qua, yêu cầu đúng mới được nhận.
                assert!(matches!(ureq::get(&format!("{redirect}/?code=evil&state=sai")).call(), Err(ureq::Error::Status(400, _))));
                assert!(matches!(ureq::get(&format!("{redirect}/favicon.ico")).call(), Err(ureq::Error::Status(400, _))));
                ureq::get(&format!("{redirect}/?code=4%2FCODE&state={state}")).call().unwrap();
            });
            Ok(())
        };
        let t = login("cid-1", "sec-1", &ep, &open, Duration::from_secs(10)).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_str()), ("acc-1", "ref-1"));
        let body = seen.lock().unwrap()[0].clone();
        assert!(body.contains("grant_type=authorization_code") && body.contains("code=4%2FCODE") && body.contains("client_secret=sec-1"));
        let verifier = body.split('&').find_map(|kv| kv.strip_prefix("code_verifier=")).unwrap();
        assert_eq!(challenge(verifier), *challenge_seen.lock().unwrap());
    }

    #[test]
    fn tu_choi_cap_quyen_va_het_gio_thanh_loi_de_hieu() {
        let ep = Endpoints { auth: "https://accounts.example/auth", token: "http://127.0.0.1:9/token" };
        let deny = |url: &str| -> Res<()> {
            let (redirect, state) = (query_of(url, "redirect_uri"), query_of(url, "state"));
            std::thread::spawn(move || { let _ = ureq::get(&format!("{redirect}/?error=access_denied&state={state}")).call(); });
            Ok(())
        };
        assert!(login("cid", "", &ep, &deny, Duration::from_secs(5)).unwrap_err().contains("từ chối"));
        assert!(login("cid", "", &ep, &|_| Ok(()), Duration::from_millis(300)).unwrap_err().contains("Hết thời gian"));
        assert!(login(" ", "", &ep, &|_| Ok(()), Duration::from_millis(300)).unwrap_err().contains("Client ID"));
    }

    #[test]
    fn token_con_han_dung_lai_het_han_thi_lam_moi() {
        let mut c = Connector { id: "1".into(), name: "Gmail".into(), url: "https://gmailmcp.googleapis.com/mcp/v1".into(), token: String::new(),
            oauth: Some(crate::connectors::OAuth { client_id: "cid".into(), refresh_token: "ref-1".into(), access_token: "acc-old".into(), expires_at: now() + 3000, ..Default::default() }) };
        // Còn hạn: không gọi mạng (địa chỉ token không tồn tại vẫn chạy được).
        let dead = Endpoints { auth: "", token: "http://127.0.0.1:9/token" };
        assert_eq!(bearer(&mut c, &dead).unwrap(), ("acc-old".to_string(), false));
        // Hết hạn: làm mới, không có refresh token mới thì giữ cái cũ.
        c.oauth.as_mut().unwrap().expires_at = now() + 10;
        let seen = Arc::new(Mutex::new(vec![]));
        let token = token_server(vec![("refresh", json!({"access_token": "acc-new", "expires_in": 3600}))], seen.clone());
        let ep = Endpoints { auth: "", token: &token };
        assert_eq!(bearer(&mut c, &ep).unwrap(), ("acc-new".to_string(), true));
        assert_eq!(c.oauth.as_ref().unwrap().refresh_token, "ref-1");
        assert!(seen.lock().unwrap()[0].contains("grant_type=refresh_token") && seen.lock().unwrap()[0].contains("refresh_token=ref-1"));
        // Chưa đăng nhập thì báo rõ.
        c.oauth.as_mut().unwrap().refresh_token.clear();
        assert!(bearer(&mut c, &dead).unwrap_err().contains("Chưa đăng nhập"));
    }

    /// Máy chủ Gmail MCP giả. get_thread aaa111 trả văn bản JSON, bbb222 trả structuredContent: cả hai dạng đều phải đọc được.
    fn mcp_server(max: usize, seen: Arc<Mutex<Vec<String>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/mcp", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for stream in listener.incoming().take(max) {
                let mut stream = stream.unwrap();
                let (_, headers, body) = read_request(&stream);
                let message: Value = serde_json::from_str(&body).unwrap();
                let (method, id) = (message["method"].as_str().unwrap().to_string(), message["id"].clone());
                assert!(headers.contains("authorization: bearer acc-1"));
                let args = &message["params"]["arguments"];
                let label = if method == "tools/call" { format!("{}:{}", message["params"]["name"].as_str().unwrap(), args["threadId"].as_str().unwrap_or("")) } else { method.clone() };
                seen.lock().unwrap().push(label);
                let result = |v: Value| json!({"jsonrpc": "2.0", "id": id, "result": v});
                match (method.as_str(), message["params"]["name"].as_str().unwrap_or(""), args["threadId"].as_str().unwrap_or("")) {
                    ("initialize", _, _) => json_reply(&mut stream, "Mcp-Session-Id: s1\r\n", &result(json!({"serverInfo": {"name": "Gmail giả", "version": "1"}}))),
                    ("notifications/initialized", _, _) => { write!(stream, "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(); }
                    (_, "search_threads", _) => {
                        assert_eq!(args["query"], "in:inbox newer_than:7d");
                        json_reply(&mut stream, "", &result(json!({"content": [{"type": "text", "text": "{}"}], "structuredContent": {"threads": [{"id": "aaa111"}, {"id": "bbb222"}, {"id": "bad id!"}]}})));
                    }
                    (_, "get_thread", "aaa111") => {
                        let thread = json!({"id": "aaa111", "viewUrl": "https://mail.google.com/mail/u/0/#all/aaa111", "messages": [
                            {"subject": "Hoàn tiền Napas", "sender": "an@bank.vn", "date": "2026-12-01T09:00:00Z", "plaintextBody": "Nội dung 1"},
                            {"subject": "Re: Hoàn tiền Napas", "sender": "binh@bank.vn", "date": "2026-12-02T10:00:00Z", "plaintextBody": "Trả lời"}]});
                        json_reply(&mut stream, "", &result(json!({"content": [{"type": "text", "text": thread.to_string()}]})));
                    }
                    (_, "get_thread", _) => {
                        let thread = json!({"id": "bbb222", "messages": [{"sender": "c@x.vn", "date": "2026-12-03T08:00:00Z", "snippet": "Chỉ có snippet"}]});
                        json_reply(&mut stream, "", &result(json!({"structuredContent": thread})));
                    }
                    _ => panic!("yêu cầu không mong đợi: {method}"),
                }
            }
        });
        url
    }

    #[test]
    fn lay_email_vao_hop_thu_den_khong_trung_va_khong_chay_ai() {
        let folder = std::env::temp_dir().join(format!("pl-gmail-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let store = Store { folder: folder.clone() };
        let mut intake = Intake::new(store.clone(), "Gmail");
        intake.ai_note = Some("Từ Gmail: AI không tự phân loại.".into());
        let seen = Arc::new(Mutex::new(vec![]));
        let url = mcp_server(5 + 3 + 4, seen.clone());
        let c = Connector { id: "1".into(), name: "Gmail".into(), url, token: "acc-1".into(), oauth: None };
        let first = fetch_emails(&c, " in:inbox newer_than:7d ", &intake, &[]).unwrap();
        assert_eq!(first, Fetched { found: 3, added: 2, known: 0, failed: 1, ..Fetched::default() });
        // Lần hai: hai chuỗi đã có thì không gọi get_thread nữa (chỉ initialize, initialized, search_threads).
        let second = fetch_emails(&c, "in:inbox newer_than:7d", &intake, &[]).unwrap();
        assert_eq!(second, Fetched { found: 3, added: 0, known: 2, failed: 1, ..Fetched::default() });
        assert_eq!(seen.lock().unwrap().len(), 5 + 3);
        // Chuỗi đang theo dõi thì đọc lại để nối thư mới.
        let third = fetch_emails(&c, "in:inbox newer_than:7d", &intake, &["gmail:aaa111".to_string()]).unwrap();
        assert_eq!((third.added, third.threads.len(), third.threads[0].0.as_str()), (0, 1, "gmail:aaa111"));
        let items = store.items(&store.pending()).0;
        assert_eq!(items.len(), 2);
        let a = items.iter().filter_map(|i| i.document.as_ref()).find(|d| d.title == "Hoàn tiền Napas").unwrap();
        assert_eq!((a.sender.as_deref(), a.channel.as_deref(), a.inbox, a.ai_note.as_deref()), (Some("an@bank.vn"), Some("Gmail"), Some(true), Some("Từ Gmail: AI không tự phân loại.")));
        assert!(a.notes.contains("Nội dung 1") && a.notes.contains("Trả lời") && a.link.as_deref() == Some("https://mail.google.com/mail/u/0/#all/aaa111"));
        assert!(items.iter().any(|i| i.source_key == "gmail:bbb222" && i.document.as_ref().unwrap().title == "(Không có tiêu đề)"));
        assert!(fetch_emails(&c, "  ", &intake, &[]).unwrap_err().contains("câu tìm kiếm"));
        let _ = std::fs::remove_dir_all(folder);
    }
}
