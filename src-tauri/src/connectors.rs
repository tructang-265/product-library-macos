//! Connector MCP: app đóng vai MCP client, gọi ra máy chủ MCP bên ngoài (như Gmail) qua HTTP.
//! Đợt 1: lưu danh sách connector và kiểm tra kết nối (liệt kê công cụ). Chưa gọi công cụ nào, chỉ đọc danh sách.
//! Xác thực bằng Bearer token người dùng dán; connector chỉ dùng OAuth chưa kết nối được.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

type Res<T> = Result<T, String>;

const PROTOCOL: &str = "2025-06-18";
const MAX_BODY: u64 = 2_000_000;
const MAX_TOOLS: usize = 100;
const MAX_PAGES: usize = 5;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Connector {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Chỉ lưu trên máy này (file chỉ chủ tài khoản đọc được); không bao giờ trả về giao diện.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Tool { pub name: String, pub description: String }

#[derive(Serialize, Debug)]
pub struct Probe { pub server: String, pub version: String, pub tools: Vec<Tool> }

fn file() -> PathBuf { crate::store::Store::standard().folder.join("connectors.json") }

pub fn load() -> Vec<Connector> {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(list: &[Connector]) -> Res<()> {
    use std::io::Write;
    let path = file();
    let temp = path.with_extension("tmp");
    let io = |e: std::io::Error| format!("Không lưu được connector: {e}");
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).map_err(io)?; }
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    options.open(&temp).map_err(io)?.write_all(&serde_json::to_vec(list).map_err(|e| e.to_string())?).map_err(io)?;
    std::fs::rename(&temp, &path).map_err(io)
}

/// https bất kỳ, hoặc http chỉ cho máy này (token không đi qua mạng dạng chữ thường).
fn valid_url(url: &str) -> Res<()> {
    let lower = url.to_lowercase();
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|p| lower.strip_prefix(p).is_some_and(|r| r.is_empty() || r.starts_with([':', '/', '?'])));
    if !(lower.starts_with("https://") || local) || url.len() > 2000 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Địa chỉ MCP phải bắt đầu bằng https:// (http:// chỉ cho localhost), không có khoảng trắng.".into());
    }
    Ok(())
}

/// Thêm hoặc sửa một connector. `token`: None giữ token cũ, Some("") xoá, Some(chữ) đặt token mới.
pub fn upsert(list: &mut Vec<Connector>, id: Option<&str>, name: &str, url: &str, token: Option<&str>) -> Res<String> {
    let (name, url) = (name.trim(), url.trim());
    if name.is_empty() || name.chars().count() > 60 { return Err("Nhập tên connector (tối đa 60 ký tự).".into()); }
    valid_url(url)?;
    if list.iter().any(|c| Some(c.id.as_str()) != id && c.name.to_lowercase() == name.to_lowercase()) { return Err("Đã có connector trùng tên.".into()); }
    let token = token.map(|t| t.trim().to_string());
    if let Some(c) = id.and_then(|id| list.iter_mut().find(|c| c.id == id)) {
        c.name = name.into(); c.url = url.into();
        if let Some(t) = token { c.token = t; }
        return Ok(c.id.clone());
    }
    if id.is_some() { return Err("Không tìm thấy connector.".into()); }
    let id = uuid::Uuid::new_v4().to_string();
    list.push(Connector { id: id.clone(), name: name.into(), url: url.into(), token: token.unwrap_or_default() });
    Ok(id)
}

/// Phản hồi của máy chủ: JSON thường, hoặc luồng SSE có các dòng `data: {...}`. Lấy message có `id` khớp.
fn read_reply(kind: &str, body: &str, id: u64) -> Res<Value> {
    let candidates: Vec<Value> = if kind.contains("event-stream") {
        body.lines().filter_map(|l| l.strip_prefix("data:")).filter_map(|d| serde_json::from_str(d.trim()).ok()).collect()
    } else { serde_json::from_str(body).ok().into_iter().collect() };
    let reply = candidates.into_iter().find(|v| v["id"] == json!(id)).ok_or("Máy chủ MCP trả về nội dung không đọc được.")?;
    if let Some(e) = reply.get("error") { return Err(format!("Máy chủ MCP báo lỗi: {}", e["message"].as_str().unwrap_or("không rõ"))); }
    Ok(reply["result"].clone())
}

fn status_message(code: u16) -> String {
    match code {
        401 | 403 => format!("Máy chủ từ chối ({code}): cần token hợp lệ. Connector chỉ dùng đăng nhập OAuth (như Gmail) chưa kết nối được ở bản này."),
        404 => "Không tìm thấy địa chỉ MCP (404). Kiểm tra lại đường dẫn.".into(),
        _ => format!("Máy chủ MCP trả lỗi {code}."),
    }
}

struct Session<'a> { connector: &'a Connector, id: Option<String>, next: u64 }

impl Session<'_> {
    /// Gửi một message JSON-RPC; `want_reply` false cho notification (máy chủ trả 202, không cần đọc).
    fn send(&mut self, method: &str, params: Value, want_reply: bool) -> Res<Value> {
        let id = self.next;
        let mut message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if want_reply { message["id"] = json!(id); self.next += 1; }
        let mut request = ureq::post(&self.connector.url).timeout(Duration::from_secs(20))
            .set("Content-Type", "application/json").set("Accept", "application/json, text/event-stream")
            .set("User-Agent", concat!("product-library/", env!("CARGO_PKG_VERSION")));
        if !self.connector.token.is_empty() { request = request.set("Authorization", &format!("Bearer {}", self.connector.token)); }
        if let Some(s) = &self.id { request = request.set("Mcp-Session-Id", s).set("MCP-Protocol-Version", PROTOCOL); }
        let response = request.send_json(message).map_err(|e| match e {
            ureq::Error::Status(code, _) => status_message(code),
            e => format!("Không kết nối được: {e}"),
        })?;
        if let Some(s) = response.header("Mcp-Session-Id") { self.id = Some(s.to_string()); }
        if !want_reply { return Ok(Value::Null); }
        let kind = response.content_type().to_lowercase();
        let mut body = String::new();
        response.into_reader().take(MAX_BODY).read_to_string(&mut body).map_err(|e| e.to_string())?;
        read_reply(&kind, &body, id)
    }
}

/// Kết nối, khởi tạo phiên và liệt kê công cụ của connector.
// shortcut: không gửi DELETE đóng phiên khi xong; máy chủ tự hết hạn phiên. Thêm khi connector giới hạn số phiên.
pub fn probe(connector: &Connector) -> Res<Probe> {
    valid_url(&connector.url)?;
    let mut session = Session { connector, id: None, next: 1 };
    let init = session.send("initialize", json!({"protocolVersion": PROTOCOL, "capabilities": {},
        "clientInfo": {"name": "product-library", "version": env!("CARGO_PKG_VERSION")}}), true)?;
    session.send("notifications/initialized", json!({}), false)?;
    let mut tools = vec![];
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let params = cursor.as_ref().map_or(json!({}), |c| json!({"cursor": c}));
        let page = session.send("tools/list", params, true)?;
        for t in page["tools"].as_array().into_iter().flatten() {
            let Some(name) = t["name"].as_str() else { continue };
            tools.push(Tool { name: name.into(), description: t["description"].as_str().unwrap_or("").chars().take(200).collect() });
        }
        cursor = page["nextCursor"].as_str().map(String::from);
        if cursor.is_none() || tools.len() >= MAX_TOOLS { break; }
    }
    tools.truncate(MAX_TOOLS);
    Ok(Probe { server: init["serverInfo"]["name"].as_str().unwrap_or("không rõ").into(), version: init["serverInfo"]["version"].as_str().unwrap_or("").into(), tools })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Máy chủ MCP giả: trả initialize (có Mcp-Session-Id), 202 cho notification, tools/list dạng SSE chia 2 trang.
    /// Ghi lại header Authorization và Mcp-Session-Id của từng yêu cầu.
    fn fake_server(seen: Arc<Mutex<Vec<(String, String, String)>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/mcp", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for stream in listener.incoming().take(4) {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut length, mut auth, mut session) = (0, String::new(), String::new());
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let lower = line.to_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") { length = v.trim().parse().unwrap(); }
                    if lower.starts_with("authorization:") { auth = line[14..].trim().to_string(); }
                    if lower.starts_with("mcp-session-id:") { session = line[15..].trim().to_string(); }
                    if line == "\r\n" { break; }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let message: Value = serde_json::from_slice(&body).unwrap();
                let method = message["method"].as_str().unwrap().to_string();
                seen.lock().unwrap().push((method.clone(), auth, session));
                let reply = match method.as_str() {
                    "initialize" => {
                        let json = json!({"jsonrpc": "2.0", "id": message["id"], "result": {"serverInfo": {"name": "Gmail giả", "version": "9"}}}).to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len())
                    }
                    "notifications/initialized" => "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                    _ => {
                        let page = if message["params"]["cursor"].is_null() {
                            json!({"tools": [{"name": "search_threads", "description": "Tìm email"}], "nextCursor": "p2"})
                        } else { json!({"tools": [{"name": "get_thread"}]}) };
                        let sse = format!("event: message\ndata: {}\n\n", json!({"jsonrpc": "2.0", "id": message["id"], "result": page}));
                        format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}", sse.len())
                    }
                };
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        url
    }

    #[test]
    fn kiem_tra_ket_noi_doc_phien_sse_phan_trang_va_gui_token() {
        let seen = Arc::new(Mutex::new(vec![]));
        let url = fake_server(seen.clone());
        let c = Connector { id: "1".into(), name: "Gmail".into(), url, token: "tok-123".into() };
        let probe = probe(&c).unwrap();
        assert_eq!((probe.server.as_str(), probe.version.as_str()), ("Gmail giả", "9"));
        assert_eq!(probe.tools, [Tool { name: "search_threads".into(), description: "Tìm email".into() }, Tool { name: "get_thread".into(), description: String::new() }]);
        let seen = seen.lock().unwrap();
        // 4 yêu cầu: initialize, initialized, tools/list trang 1, trang 2; token luôn gửi, phiên chỉ từ sau initialize.
        assert_eq!(seen.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["initialize", "notifications/initialized", "tools/list", "tools/list"]);
        assert!(seen.iter().all(|s| s.1 == "Bearer tok-123"));
        assert_eq!(seen.iter().map(|s| s.2.as_str()).collect::<Vec<_>>(), ["", "sess-1", "sess-1", "sess-1"]);
    }

    #[test]
    fn dia_chi_va_luu_connector() {
        for ok in ["https://gmailmcp.googleapis.com/mcp/v1", "http://localhost:8080/mcp", "http://127.0.0.1/x"] { assert!(valid_url(ok).is_ok(), "{ok}"); }
        for bad in ["http://example.com/mcp", "ftp://a/b", "https://a b", "http://localhost.evil.com/mcp", "https://x\n"] { assert!(valid_url(bad).is_err(), "{bad}"); }
        let mut list = vec![];
        let id = upsert(&mut list, None, " Gmail ", "https://a.example/mcp", Some("t1")).unwrap();
        // Sửa không gửi token thì giữ token cũ; Some("") xoá token; trùng tên khác id bị chặn.
        upsert(&mut list, Some(&id), "Gmail 2", "https://b.example/mcp", None).unwrap();
        assert_eq!((list[0].name.as_str(), list[0].url.as_str(), list[0].token.as_str()), ("Gmail 2", "https://b.example/mcp", "t1"));
        upsert(&mut list, Some(&id), "Gmail 2", "https://b.example/mcp", Some("")).unwrap();
        assert!(list[0].token.is_empty());
        assert!(upsert(&mut list, None, "gmail 2", "https://c.example/mcp", None).is_err());
        assert!(upsert(&mut list, Some("khong-co"), "X", "https://c.example/mcp", None).is_err());
    }

    #[test]
    fn loi_401_va_loi_json_rpc_thanh_cau_de_hieu() {
        assert!(status_message(401).contains("OAuth"));
        assert!(read_reply("application/json", r#"{"jsonrpc":"2.0","id":2,"error":{"code":-1,"message":"hết hạn"}}"#, 2).unwrap_err().contains("hết hạn"));
        assert!(read_reply("application/json", "<html>", 1).is_err());
    }
}
