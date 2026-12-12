//! `product-library --mcp`: MCP server stdio (JSON-RPC, mỗi dòng một message).
//! Chỉ ghi hàng chờ, không có tool duyệt hay phát hành (BR-CR-002).
use crate::store::{Intake, Store};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

fn tools() -> Value {
    let s = |d: &str| json!({"type": "string", "description": d});
    json!([
        {"name": "ingest_document",
         "description": "Đưa một email, ghi nhận lời nói hoặc tài liệu vào hàng chờ Inbox của Product Library. Chạy lại với cùng sourceKey trả mã cũ. Trả mã tài liệu để dùng làm source cho propose_change.",
         "inputSchema": {"type": "object", "required": ["kind", "title", "content", "sourceKey"], "properties": {
            "project": s("Tên hoặc mã Project. Để trống nếu chưa biết: tài liệu vào Hộp thư đến chung, PO gán Project khi phân loại"),
            "channel": s("Kênh nhận, ví dụ Email, Ghi chú, MoM a-Sir. Mặc định MCP"), "kind": s("email, verbal, minutes, reference, analysis hoặc research"),
            "title": s("Tiêu đề, ví dụ subject của email"), "content": s("Nội dung văn bản thuần"),
            "sourceKey": s("Khoá chống trùng, ví dụ Gmail message id"), "sender": s("Người gửi (email)"),
            "receivedAt": s("Thời điểm nhận, ISO 8601"), "speaker": s("Người nói (verbal)"),
            "link": s("Liên kết http(s) tới nguồn gốc: thư trên web, bài nghiên cứu, bản ghi âm"),
            "attachmentPath": s("Đường dẫn tệp đính kèm, phải nằm trong thư mục tải về đã cấu hình")}}},
        {"name": "propose_change",
         "description": "Tạo đề xuất thay đổi requirement ở trạng thái chờ PO duyệt. Không duyệt, không phát hành BRD. Một email tạo tối đa một đề xuất cho mỗi REQ.",
         "inputSchema": {"type": "object", "required": ["project", "suggestedRequirement", "proposed", "reason", "source", "sourceNote"], "properties": {
            "project": s("Tên hoặc mã Project"), "suggestedRequirement": s("Mã REQ có sẵn (ví dụ REQ-004) hoặc \"new\""),
            "proposed": s("Nội dung requirement sau khi đổi"), "reason": s("Lý do thay đổi"),
            "source": s("Mã tài liệu nguồn (từ ingest_document hoặc search_documents)"), "sourceNote": s("Vị trí hoặc đoạn trích trong nguồn")}}},
        {"name": "search_documents", "description": "Tìm tài liệu theo từ khoá, trong một Project hoặc mọi Project. Chỉ đọc.",
         "inputSchema": {"type": "object", "properties": {
            "project": s("Tên hoặc mã Project. Để trống để tìm trong mọi Project"), "query": s("Từ khoá, để trống để liệt kê")}}},
        {"name": "get_brd", "description": "Lấy BRD hiện hành và danh sách REQ của một Project. Chỉ đọc.",
         "inputSchema": {"type": "object", "required": ["project"], "properties": {"project": s("Tên hoặc mã Project")}}}
    ])
}

pub fn call(name: &str, args: &Value, intake: &Intake) -> Result<String, String> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let opt = |k: &str| args.get(k).and_then(Value::as_str);
    match name {
        "ingest_document" => {
            let o = intake.ingest(&text("project"), &text("kind"), &text("title"), &text("content"), &text("sourceKey"),
                                  opt("sender"), opt("receivedAt"), opt("speaker"), opt("attachmentPath"), opt("channel"), opt("link"))?;
            Ok(if o.duplicate { format!("Đã có, không tạo mới. Mã tài liệu: {}", o.id) } else { format!("Đã đưa vào hàng chờ. Mã tài liệu: {}", o.id) })
        }
        "propose_change" => {
            let o = intake.propose(&text("project"), &text("suggestedRequirement"), &text("proposed"), &text("reason"),
                                   &text("source"), &text("sourceNote"))?;
            Ok(if o.duplicate { format!("Đề xuất từ nguồn này cho REQ này đã có, không tạo mới. Mã: {}", o.id) }
               else { format!("Đã tạo đề xuất chờ PO duyệt. Mã: {}", o.id) })
        }
        "search_documents" => intake.search(&text("project"), &text("query")),
        "get_brd" => intake.brd(&text("project")),
        _ => Err(format!("Không có tool {name}")),
    }
}

/// Xử lý một message; trả None cho notification.
pub fn handle(message: &Value, client: &mut String) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match message.get("method").and_then(Value::as_str).unwrap_or("") {
        "initialize" => {
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str) { *client = name.to_string(); }
            let version = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-03-26");
            json!({"protocolVersion": version, "capabilities": {"tools": {"listChanged": false}},
                   "serverInfo": {"name": "product-library", "version": env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let intake = Intake::new(Store::standard(), client);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let (text, error) = match call(name, &args, &intake) { Ok(t) => (t, false), Err(e) => (e, true) };
            json!({"content": [{"type": "text", "text": text}], "isError": error})
        }
        other => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("Không hỗ trợ {other}")}})),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub fn run() {
    let mut client = "mcp".to_string();
    let stdout = std::io::stdout();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() { continue; }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => handle(&message, &mut client),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}})),
        };
        if let Some(reply) = reply {
            let mut out = stdout.lock();
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}
