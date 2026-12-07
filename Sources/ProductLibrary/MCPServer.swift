import Foundation
import MCP

/// `ProductLibrary --mcp`: MCP server stdio. Chỉ ghi hàng chờ, không có tool duyệt hay phát hành (BR-CR-002).
enum MCPServer {
    actor ClientName {
        var value = "mcp"
        func set(_ name: String) { value = name }
    }

    static func string(_ type: String, _ description: String) -> Value {
        .object(["type": .string(type), "description": .string(description)])
    }

    static func schema(_ properties: [String: Value], required: [String]) -> Value {
        .object(["type": "object", "properties": .object(properties), "required": .array(required.map { .string($0) })])
    }

    static let tools: [Tool] = [
        Tool(name: "ingest_document",
             description: "Đưa một email, ghi nhận lời nói hoặc tài liệu vào hàng chờ Inbox của Product Library. Chạy lại với cùng sourceKey trả mã cũ. Trả mã tài liệu để dùng làm source cho propose_change.",
             inputSchema: schema([
                "project": string("string", "Tên hoặc mã Project"),
                "kind": string("string", "email, verbal, minutes, reference, analysis hoặc research"),
                "title": string("string", "Tiêu đề, ví dụ subject của email"),
                "content": string("string", "Nội dung văn bản thuần"),
                "sourceKey": string("string", "Khoá chống trùng, ví dụ Gmail message id"),
                "sender": string("string", "Người gửi (email)"),
                "receivedAt": string("string", "Thời điểm nhận, ISO 8601"),
                "speaker": string("string", "Người nói (verbal)"),
                "attachmentPath": string("string", "Đường dẫn tệp đính kèm, phải nằm trong thư mục tải về đã cấu hình")
             ], required: ["project", "kind", "title", "content", "sourceKey"])),
        Tool(name: "propose_change",
             description: "Tạo đề xuất thay đổi requirement ở trạng thái chờ PO duyệt. Không duyệt, không phát hành BRD. Một email tạo tối đa một đề xuất cho mỗi REQ.",
             inputSchema: schema([
                "project": string("string", "Tên hoặc mã Project"),
                "suggestedRequirement": string("string", "Mã REQ có sẵn (ví dụ REQ-004) hoặc \"new\""),
                "proposed": string("string", "Nội dung requirement sau khi đổi"),
                "reason": string("string", "Lý do thay đổi"),
                "source": string("string", "Mã tài liệu nguồn (từ ingest_document hoặc search_documents)"),
                "sourceNote": string("string", "Vị trí hoặc đoạn trích trong nguồn")
             ], required: ["project", "suggestedRequirement", "proposed", "reason", "source", "sourceNote"])),
        Tool(name: "search_documents",
             description: "Tìm tài liệu trong một Project theo từ khoá. Chỉ đọc.",
             inputSchema: schema([
                "project": string("string", "Tên hoặc mã Project"),
                "query": string("string", "Từ khoá, để trống để liệt kê")
             ], required: ["project"])),
        Tool(name: "get_brd",
             description: "Lấy BRD hiện hành và danh sách REQ của một Project. Chỉ đọc.",
             inputSchema: schema(["project": string("string", "Tên hoặc mã Project")], required: ["project"]))
    ]

    static func call(_ name: String, _ arguments: [String: Value], intake: Intake) throws -> String {
        func text(_ key: String) -> String { arguments[key]?.stringValue ?? "" }
        func optional(_ key: String) -> String? { arguments[key]?.stringValue }
        switch name {
        case "ingest_document":
            let outcome = try intake.ingest(project: text("project"), kind: text("kind"), title: text("title"),
                                            content: text("content"), sourceKey: text("sourceKey"), sender: optional("sender"),
                                            receivedAt: optional("receivedAt"), speaker: optional("speaker"),
                                            attachment: optional("attachmentPath"))
            return outcome.duplicate ? "Đã có, không tạo mới. Mã tài liệu: \(outcome.id.uuidString)"
                : "Đã đưa vào hàng chờ. Mã tài liệu: \(outcome.id.uuidString)"
        case "propose_change":
            let outcome = try intake.propose(project: text("project"), suggested: text("suggestedRequirement"),
                                             proposed: text("proposed"), reason: text("reason"),
                                             source: text("source"), sourceNote: text("sourceNote"))
            return outcome.duplicate ? "Đề xuất từ nguồn này cho REQ này đã có, không tạo mới. Mã: \(outcome.id.uuidString)"
                : "Đã tạo đề xuất chờ PO duyệt. Mã: \(outcome.id.uuidString)"
        case "search_documents":
            return try intake.search(project: text("project"), query: text("query"))
        case "get_brd":
            return try intake.brd(project: text("project"))
        default:
            throw LibraryError.invalid("Không có tool \(name)")
        }
    }

    static func run() async throws {
        let clientName = ClientName()
        let server = Server(name: "product-library", version: "0.6.0",
                            capabilities: .init(tools: .init(listChanged: false)))
        await server.withMethodHandler(ListTools.self) { _ in .init(tools: tools) }
        await server.withMethodHandler(CallTool.self) { params in
            let intake = Intake(store: .standard, client: await clientName.value)
            do {
                let output = try call(params.name, params.arguments ?? [:], intake: intake)
                return .init(content: [.text(text: output, annotations: nil, _meta: nil)], isError: false)
            } catch {
                return .init(content: [.text(text: error.localizedDescription, annotations: nil, _meta: nil)], isError: true)
            }
        }
        try await server.start(transport: StdioTransport()) { info, _ in
            await clientName.set(info.name)
        }
        await server.waitUntilCompleted()
    }
}
