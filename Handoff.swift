import AppKit
import SwiftUI

struct HandoffDraft {
    var focus: String
    var resumeNotes: String
    var documentIDs: Set<UUID> = []
    var changeIDs: Set<UUID> = []

    func render(library: Library, at date: Date = Date()) throws -> String {
        let purpose = focus.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !purpose.isEmpty else {
            throw LibraryError.invalid("Nhập mục tiêu của phiên tiếp theo.")
        }
        let dateLine = date.formatted(Date.ISO8601FormatStyle(timeZone: .current).timeZone(separator: .colon))
        var lines = [
            "Bản bàn giao · \(dateLine)", "",
            "Thông tin phản ánh thời điểm lập bản bàn giao. Kiểm tra lại phiên bản BRD, trạng thái đề xuất và tài liệu nguồn trước khi tiếp tục.",
            "", "## Mục tiêu phiên tiếp theo", "", Self.redact(purpose)
        ]
        let notes = resumeNotes.trimmingCharacters(in: .whitespacesAndNewlines)
        if !notes.isEmpty {
            lines += ["", "## Việc tiếp theo và điểm còn mở", "", Self.redact(notes)]
        }
        lines += ["", "## Nguồn tra cứu", ""]
        if let current = library.revisions.last {
            lines.append("- BRD v\(current.id) · Mở mục Phiên bản BRD trong Product Library và kiểm tra bản hiện hành.")
        }
        let changes = library.changes.filter { changeIDs.contains($0.id) }
        for change in changes {
            let status = change.approved ? "Đã duyệt" : change.rejected ? "Đã từ chối" : "Chờ duyệt"
            let version = change.approvedRevision.map { " · BRD v\($0)" } ?? ""
            lines.append("- \(change.code) · \(change.requirement) · \(status)\(version)")
        }
        let sources = documentIDs.union(changes.map(\.source))
        for doc in library.documents where sources.contains(doc.id) {
            let title = Self.redact(doc.title.components(separatedBy: .newlines).joined(separator: " "))
            lines.append("- \(title) · Mã tài liệu `\(doc.id.uuidString)`")
        }
        if library.revisions.isEmpty && changes.isEmpty && sources.isEmpty {
            lines.append("- Chưa chọn nguồn trong thư viện.")
        }
        lines += [
            "", "Dán mã tài liệu vào ô tìm kiếm của Thư viện để mở nguồn. Khi cần đọc sổ cục bộ, tra mã trong `~/Library/Application Support/Product Library/library.json`.",
            "", "## Skill gợi ý", "",
            "- `grill-with-docs` nếu còn giả định hoặc thuật ngữ cần thống nhất.",
            "- `handoff` khi cần bàn giao lại phần việc sau phiên tiếp theo.", ""
        ]
        return lines.joined(separator: "\n")
    }

    static func redact(_ text: String) -> String {
        let patterns = [
            "(?i)\\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\\.[A-Z]{2,}\\b",
            "(?i)\\bBearer[ \\t]+[A-Z0-9._~+/-]+=*",
            "(?i)\\b(?:api[-_ ]?key|access[-_ ]?token|password|secret)[ \\t]*[:=][ \\t]*(?:\"[^\"\\n]+\"|'[^'\\n]+'|[^\\s,;]+)",
            "\\b(?:sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,})\\b"
        ]
        return patterns.reduce(text) { result, pattern in
            result.replacingOccurrences(of: pattern, with: "[đã ẩn]", options: .regularExpression)
        }
    }

    static func writeTemporary(_ markdown: String, directory: URL = FileManager.default.temporaryDirectory) throws -> URL {
        let url = directory.appendingPathComponent("Product-Library-handoff-\(UUID().uuidString).md")
        guard FileManager.default.createFile(atPath: url.path, contents: Data(redact(markdown).utf8),
                                             attributes: [.posixPermissions: 0o600]) else {
            throw LibraryError.invalid("Không ghi được bản bàn giao vào thư mục tạm.")
        }
        return url
    }
}

struct HandoffView: View {
    let library: Library
    @State private var focus = ""
    @State private var notes = ""
    @State private var documents: Set<UUID> = []
    @State private var changes: Set<UUID> = []
    @State private var preview = ""
    @State private var output: URL?
    @State private var notice: String?

    var body: some View {
        HSplitView {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    TextField("Mục tiêu của phiên tiếp theo", text: $focus)
                        .textFieldStyle(.roundedBorder)
                    Text("Việc cần làm, câu hỏi còn mở hoặc đường dẫn ngoài thư viện")
                        .foregroundStyle(.secondary)
                    TextEditor(text: $notes)
                        .frame(height: 100).border(.quaternary)
                        .accessibilityLabel("Ghi chú bàn giao")
                    DisclosureGroup("Chọn đề xuất · \(changes.count)") {
                        ForEach(library.changes.reversed()) { change in
                            Toggle("\(change.code) · \(change.requirement)", isOn: selection(change.id, in: $changes))
                                .toggleStyle(.checkbox)
                        }
                    }
                    DisclosureGroup("Chọn tài liệu · \(documents.count)") {
                        ForEach(library.documents.reversed()) { doc in
                            Toggle(doc.title, isOn: selection(doc.id, in: $documents)).toggleStyle(.checkbox)
                        }
                    }
                    Button("Tạo bản xem trước", systemImage: "doc.text.magnifyingglass") {
                        let draft = HandoffDraft(focus: focus, resumeNotes: notes, documentIDs: documents, changeIDs: changes)
                        perform {
                            preview = try draft.render(library: library)
                            output = nil
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(focus.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }.padding(12)
            }.frame(minWidth: 280)
            VStack(alignment: .leading, spacing: 10) {
                Text("Markdown bàn giao").font(.headline)
                Text("Đọc lại nội dung trước khi lưu hoặc sao chép, đặc biệt là tên người và thông tin nội bộ.")
                    .font(.caption).foregroundStyle(.secondary)
                TextEditor(text: $preview)
                    .font(.system(.body, design: .monospaced)).border(.quaternary)
                    .accessibilityLabel("Bản bàn giao Markdown")
                    .onChange(of: preview) { output = nil }
                HStack {
                    Button("Lưu vào thư mục tạm", systemImage: "square.and.arrow.down") {
                        perform {
                            output = try HandoffDraft.writeTemporary(preview)
                            notice = "Đã lưu bản bàn giao."
                        }
                    }
                    Button("Sao chép nội dung", systemImage: "doc.on.doc") {
                        perform {
                            try copy(HandoffDraft.redact(preview))
                            notice = "Đã sao chép nội dung."
                        }
                    }
                }.disabled(preview.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                if let output {
                    Button("Sao chép đường dẫn tệp", systemImage: "link") {
                        perform {
                            try copy(output.path)
                            notice = "Đã sao chép đường dẫn."
                        }
                    }
                    Text(output.path).font(.caption.monospaced()).textSelection(.enabled).id(output)
                }
                if let notice { Text(notice).font(.caption).foregroundStyle(.secondary) }
            }.padding(12).frame(minWidth: 290)
        }
    }

    private func selection(_ id: UUID, in items: Binding<Set<UUID>>) -> Binding<Bool> {
        Binding(get: { items.wrappedValue.contains(id) }, set: { selected in
            if selected { items.wrappedValue.insert(id) } else { items.wrappedValue.remove(id) }
        })
    }

    private func copy(_ content: String) throws {
        NSPasteboard.general.clearContents()
        guard NSPasteboard.general.setString(content, forType: .string) else {
            throw LibraryError.invalid("Không ghi được vào clipboard.")
        }
    }

    private func perform(_ action: () throws -> Void) {
        notice = nil
        do { try action() } catch { notice = error.localizedDescription }
    }
}
