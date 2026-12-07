import Foundation
import CryptoKit

/// Một mục do MCP server ghi vào hàng chờ. App là tiến trình duy nhất đưa mục vào library.json.
struct QueueItem: Codable {
    var id: UUID
    var createdAt = Date()
    var sourceKey: String
    var client: String
    var document: Document?
    var change: Change?
}

struct ImportResult {
    var done: [UUID] = []
    var waiting: [UUID] = []
    var failed: [String] = []
}

/// Đường dẫn dữ liệu dùng chung cho app và MCP server.
struct Store {
    var folder: URL

    static var standard: Store {
        let folder = ProcessInfo.processInfo.environment["PRODUCT_LIBRARY_TEST_DIRECTORY"]
            .map { URL(fileURLWithPath: $0, isDirectory: true) }
            ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
                .appendingPathComponent("Product Library", isDirectory: true)
        return Store(folder: folder)
    }

    var metadata: URL { folder.appendingPathComponent("library.json") }
    var pending: URL { folder.appendingPathComponent("Queue/pending", isDirectory: true) }
    var processed: URL { folder.appendingPathComponent("Queue/processed", isDirectory: true) }
    var queueFiles: URL { folder.appendingPathComponent("Queue/files", isDirectory: true) }
    var files: URL { folder.appendingPathComponent("Files", isDirectory: true) }

    /// Thư mục duy nhất ingest_document được đọc tệp đính kèm (BR-ING-001).
    static var attachmentsDirectory: URL {
        ProcessInfo.processInfo.environment["PRODUCT_LIBRARY_ATTACHMENTS_DIR"]
            .map { URL(fileURLWithPath: $0, isDirectory: true) }
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Downloads/Product Library Inbox", isDirectory: true)
    }

    func loadLibrary() throws -> Library {
        guard FileManager.default.fileExists(atPath: metadata.path) else { return Library() }
        return try JSONDecoder().decode(Library.self, from: Data(contentsOf: metadata))
    }

    /// BR-MIG-001: sao lưu nguyên file v0.5 trước lần ghi đầu tiên.
    func backupLegacy(now: Date = Date()) throws -> URL {
        let stamp = ISO8601DateFormatter().string(from: now).replacingOccurrences(of: ":", with: "-")
        let backup = folder.appendingPathComponent("library-v0.5-backup-\(stamp).json")
        do { try FileManager.default.copyItem(at: metadata, to: backup) } catch {
            throw LibraryError.invalid("ERR-PRJ-002 · Chưa sao lưu được dữ liệu cũ nên chưa chuyển đổi. Dữ liệu giữ nguyên. (\(error.localizedDescription))")
        }
        return backup
    }

    // MARK: Hàng chờ

    func write(_ item: QueueItem) throws {
        try FileManager.default.createDirectory(at: pending, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let temporary = pending.appendingPathComponent(".tmp-\(item.id.uuidString)")
        try encoder.encode(item).write(to: temporary)
        // Đổi tên sau khi ghi xong để app không đọc phải file ghi dở.
        try FileManager.default.moveItem(at: temporary, to: pending.appendingPathComponent("\(item.id.uuidString).json"))
    }

    func items(in directory: URL) -> (items: [QueueItem], broken: [String]) {
        let urls = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        var items: [QueueItem] = []
        var broken: [String] = []
        for url in urls where url.pathExtension == "json" && !url.lastPathComponent.hasPrefix(".") {
            if let data = try? Data(contentsOf: url), let item = try? JSONDecoder().decode(QueueItem.self, from: data) {
                items.append(item)
            } else {
                broken.append(url.lastPathComponent)
            }
        }
        return (items.sorted { $0.createdAt < $1.createdAt }, broken)
    }

    var pendingCount: Int { items(in: pending).items.count }

    /// Đưa mục hàng chờ vào thư viện (chưa lưu). Tài liệu trước, CR sau (BR-ING-004).
    func apply(_ items: [QueueItem], to library: inout Library) -> ImportResult {
        var result = ImportResult()
        for item in items where item.document != nil {
            guard var doc = item.document else { continue }
            if library.documents.contains(where: { $0.id == doc.id || $0.sourceKey == item.sourceKey }) {
                result.done.append(item.id)
                continue
            }
            if let file = doc.file {
                let source = folder.appendingPathComponent(file)
                let name = source.lastPathComponent
                let destination = files.appendingPathComponent(name)
                do {
                    try FileManager.default.createDirectory(at: files, withIntermediateDirectories: true)
                    if !FileManager.default.fileExists(atPath: destination.path) {
                        try FileManager.default.copyItem(at: source, to: destination)
                    }
                    doc.file = "Files/\(name)"
                    doc.ocrStatus = "Đang chờ đọc nội dung"
                } catch {
                    result.failed.append("ERR-ING-002 · Tài liệu \(doc.title) thiếu tệp đính kèm, đang chờ.")
                    result.waiting.append(item.id)
                    continue
                }
            }
            library.documents.append(doc)
            result.done.append(item.id)
        }
        for item in items where item.change != nil {
            guard var change = item.change else { continue }
            if library.changes.contains(where: { $0.id == change.id || $0.sourceKey == item.sourceKey }) {
                result.done.append(item.id)
                continue
            }
            guard library.documents.contains(where: { $0.id == change.source }) else {
                result.failed.append("ERR-ING-002 · Đề xuất \(item.id.uuidString.prefix(8)) thiếu tài liệu nguồn, đang chờ.")
                result.waiting.append(item.id)
                continue
            }
            change.number = library.changes.count + 1
            library.changes.append(change)
            result.done.append(item.id)
        }
        return result
    }

    /// Gọi sau khi library.json đã lưu: chuyển mục sang processed, xoá bản đính kèm trong hàng chờ.
    func markProcessed(_ ids: [UUID], items: [QueueItem]) {
        try? FileManager.default.createDirectory(at: processed, withIntermediateDirectories: true)
        for id in ids {
            let name = "\(id.uuidString).json"
            let target = processed.appendingPathComponent(name)
            try? FileManager.default.removeItem(at: target)
            try? FileManager.default.moveItem(at: pending.appendingPathComponent(name), to: target)
            if let file = items.first(where: { $0.id == id })?.document?.file {
                try? FileManager.default.removeItem(at: folder.appendingPathComponent(file))
            }
        }
    }
}

/// Logic của 4 tool MCP, tách khỏi SDK để self-check gọi trực tiếp.
struct Intake {
    var store: Store
    var client = "mcp"
    var attachments = Store.attachmentsDirectory

    struct Outcome { var id: UUID; var duplicate: Bool }

    private func clean(_ value: String?) -> String { (value ?? "").trimmingCharacters(in: .whitespacesAndNewlines) }

    private func project(_ key: String, in library: Library) throws -> Project {
        guard let project = library.project(named: key) else {
            let names = (library.projects ?? []).map(\.name).joined(separator: ", ")
            throw LibraryError.invalid("ERR-MCP-003 · Không có Project \(key). Project hiện có: \(names)")
        }
        return project
    }

    /// Thư viện như app sẽ thấy: file v0.5 được chuyển đổi trong bộ nhớ, không ghi lại.
    private func snapshot() throws -> Library {
        var library = try store.loadLibrary()
        library.migrate(reviewer: NSFullUserName())
        return library
    }

    private func queued() -> [QueueItem] { store.items(in: store.pending).items + store.items(in: store.processed).items }

    func ingest(project key: String, kind: String, title: String, content: String, sourceKey: String,
                sender: String? = nil, receivedAt: String? = nil, speaker: String? = nil,
                attachment: String? = nil) throws -> Outcome {
        let missing = [("project", key), ("title", title), ("content", content), ("sourceKey", sourceKey)]
            .filter { clean($0.1).isEmpty }.map(\.0)
        guard missing.isEmpty else { throw LibraryError.invalid("ERR-MCP-001 · Thiếu trường: \(missing.joined(separator: ", "))") }
        let library = try snapshot()
        let project = try project(key, in: library)
        let key = clean(sourceKey)
        if let existing = library.documents.first(where: { $0.sourceKey == key }) { return Outcome(id: existing.id, duplicate: true) }
        if let existing = queued().first(where: { $0.document != nil && $0.sourceKey == key }) { return Outcome(id: existing.id, duplicate: true) }
        let kinds: [String: Kind] = ["email": .email, "verbal": .verbal, "minutes": .minutes, "reference": .reference,
                                    "analysis": .analysis, "research": .research]
        guard let docKind = kinds[clean(kind).lowercased()] else {
            throw LibraryError.invalid("ERR-MCP-001 · kind phải là một trong: \(kinds.keys.sorted().joined(separator: ", "))")
        }
        let id = UUID()
        var doc = Document(id: id, title: clean(title), kind: docKind, notes: content, inbox: true, project: project.id)
        doc.indexedText = content
        doc.sender = clean(sender).isEmpty ? nil : clean(sender)
        doc.speaker = clean(speaker).isEmpty ? nil : clean(speaker)
        doc.receivedAt = receivedAt.flatMap { ISO8601DateFormatter().date(from: $0) }
        doc.sourceKey = key
        if let path = attachment, !clean(path).isEmpty {
            let file = URL(fileURLWithPath: (path as NSString).expandingTildeInPath).resolvingSymlinksInPath().standardizedFileURL
            let allowed = attachments.resolvingSymlinksInPath().standardizedFileURL.path + "/"
            guard file.path.hasPrefix(allowed) else {
                throw LibraryError.invalid("ERR-MCP-002 · Tệp nằm ngoài thư mục được phép: \(attachments.path)")
            }
            guard (try? file.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true else {
                throw LibraryError.invalid("ERR-MCP-002 · Không phải tệp thường: \(file.lastPathComponent)")
            }
            try FileManager.default.createDirectory(at: store.queueFiles, withIntermediateDirectories: true)
            let name = "\(id.uuidString).\(file.pathExtension)"
            try FileManager.default.copyItem(at: file, to: store.queueFiles.appendingPathComponent(name))
            doc.file = "Queue/files/\(name)"
        }
        try store.write(QueueItem(id: id, sourceKey: key, client: client, document: doc))
        return Outcome(id: id, duplicate: false)
    }

    func propose(project key: String, suggested: String, proposed: String, reason: String,
                 source: String, sourceNote: String) throws -> Outcome {
        let missing = [("project", key), ("suggestedRequirement", suggested), ("proposed", proposed), ("reason", reason),
                       ("source", source), ("sourceNote", sourceNote)].filter { clean($0.1).isEmpty }.map(\.0)
        guard missing.isEmpty else { throw LibraryError.invalid("ERR-MCP-001 · Thiếu trường: \(missing.joined(separator: ", "))") }
        let library = try snapshot()
        let project = try project(key, in: library)
        let suggestion = clean(suggested).uppercased() == "NEW" ? "new" : clean(suggested).uppercased()
        if suggestion != "new" && project.requirements[suggestion] == nil {
            throw LibraryError.invalid("ERR-MCP-001 · \(suggestion) không có trong Project \(project.name). Dùng \"new\" cho requirement mới.")
        }
        guard let sourceID = UUID(uuidString: clean(source)) else { throw LibraryError.invalid("ERR-MCP-004 · Không tìm thấy nguồn \(source)") }
        let sourceKey: String
        if let doc = library.documents.first(where: { $0.id == sourceID && !$0.archived }) {
            sourceKey = doc.sourceKey ?? doc.id.uuidString
        } else if let item = queued().first(where: { $0.id == sourceID && $0.document != nil }) {
            sourceKey = item.sourceKey
        } else {
            throw LibraryError.invalid("ERR-MCP-004 · Không tìm thấy nguồn \(source)")
        }
        // BR-CR-003: một email, một CR cho mỗi REQ; "new" cộng hash nội dung để một email có nhiều requirement mới.
        var key = "\(sourceKey)#\(suggestion)"
        if suggestion == "new" {
            let digest = SHA256.hash(data: Data(clean(proposed).utf8)).map { String(format: "%02x", $0) }.joined()
            key += "#\(digest.prefix(12))"
        }
        if let existing = library.changes.first(where: { $0.sourceKey == key }) { return Outcome(id: existing.id, duplicate: true) }
        if let existing = queued().first(where: { $0.change != nil && $0.sourceKey == key }) { return Outcome(id: existing.id, duplicate: true) }
        let id = UUID()
        let change = Change(id: id, number: 0, requirement: "", proposed: clean(proposed), reason: clean(reason),
                            source: sourceID, sourceNote: clean(sourceNote), project: project.id, suggested: suggestion,
                            origin: "mcp:\(client)", sourceKey: key)
        try store.write(QueueItem(id: id, sourceKey: key, client: client, change: change))
        return Outcome(id: id, duplicate: false)
    }

    private var waitingNote: String {
        let count = store.pendingCount
        return count == 0 ? "Hàng chờ: không còn mục chưa nhập." : "Lưu ý: còn \(count) mục trong hàng chờ chưa được app nhập, kết quả chưa gồm các mục đó."
    }

    func search(project key: String, query: String) throws -> String {
        let library = try snapshot()
        let project = try project(key, in: library)
        let hits = library.documents.filter { $0.project == project.id && !$0.archived && $0.matches(clean(query), kind: nil, tag: nil) }
        let lines = hits.prefix(20).map { doc in
            "- \(doc.id.uuidString) · \(doc.title) · \(doc.kind.rawValue) · \((doc.notes + " " + doc.indexedText).prefix(200).replacingOccurrences(of: "\n", with: " "))"
        }
        return ([lines.isEmpty ? "Không có tài liệu phù hợp." : "\(hits.count) tài liệu:"] + lines + [waitingNote]).joined(separator: "\n")
    }

    func brd(project key: String) throws -> String {
        let library = try snapshot()
        let project = try project(key, in: library)
        let requirements = project.requirements.keys.sorted().map { "- \($0) [\(project.section(of: $0))]: \(project.requirements[$0]!)" }
        let latest = library.revisions.filter { $0.project == project.id }.last
        return ([latest?.markdown ?? "Project \(project.name) chưa có BRD.", "", "REQ hiện hành:"]
                + (requirements.isEmpty ? ["(chưa có)"] : requirements) + [waitingNote]).joined(separator: "\n")
    }
}
