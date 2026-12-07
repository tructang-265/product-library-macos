import Foundation
import CoreText
import ImageIO
import UniformTypeIdentifiers

enum Check {
    static func run() throws {
        var data = Library()
        let minutes = Document(title: "MoM hoàn tiền", kind: .minutes, notes: "Quyết định", added: .distantPast)
        let old = Document(title: "Nghiên cứu cũ", kind: .research, notes: "", added: .distantPast)
        data.documents = [minutes, old]
        try data.propose(requirement: "req-042", proposed: "7 ngày", reason: "Chính sách", source: minutes.id, sourceNote: "Mục 1")
        try data.approve(data.changes[0].id)
        try data.propose(requirement: "REQ-042", proposed: "14 ngày", reason: "Cập nhật", source: minutes.id, sourceNote: "Mục 2")
        try data.propose(requirement: "REQ-042", proposed: "21 ngày", reason: "Phương án khác", source: minutes.id, sourceNote: "Mục 3")
        try data.approve(data.changes[1].id)
        try data.approve(data.changes[1].id)
        do {
            try data.approve(data.changes[2].id)
            fatalError("Stale proposal accepted")
        } catch LibraryError.invalid { }
        let saved = try JSONDecoder().decode(Library.self, from: JSONEncoder().encode(data))
        precondition(saved.revisions.map(\.id) == [1, 2])
        precondition(saved.current["REQ-042"] == "14 ngày")
        precondition(saved.revisions[0].markdown.contains("7 ngày"))
        precondition(saved.revisions[1].markdown.contains("MoM hoàn tiền · Mục 2"))
        precondition(saved.cleanup.map(\.id) == [old.id])
        precondition(saved.onboarding.first?.id == minutes.id)
        var sample = try Library.sample()
        let pendingChange = sample.changes[1]
        precondition(sample.latestDecision(for: "REQ-042")?.approvedRevision == 1)
        try sample.approve(pendingChange.id)
        precondition(sample.latestDecision(for: "REQ-042")?.id == pendingChange.id)
        precondition(sample.revisions.last?.markdown.contains("14 ngày") == true)
        let tagged = Document(title: "Customer Feedback", kind: .research, notes: "",
                              indexedText: "Refund window", tags: ["Checkout"], inbox: true)
        precondition(tagged.matches("refund", kind: .research, tag: "Checkout"))
        precondition(!tagged.matches("refund", kind: .minutes, tag: "Checkout"))
        precondition(!tagged.matches("", kind: nil, tag: "Other"))
        precondition(saved.documents[0].inbox == nil && saved.documents[0].tags == nil)
        var reviewLibrary = Library()
        reviewLibrary.documents = [minutes]
        var draft = GrillDraft(topic: "Phạm vi hoàn tiền", requirement: "SAI", source: minutes.id,
                              rounds: GrillDraft.prompts.enumerated().map {
                                  GrillRound(id: $0.offset + 1, question: $0.element, answer: "Đã đối chiếu")
                              }, decision: "Áp dụng 14 ngày", rationale: "Đã thống nhất",
                              term: "Ngày nhận hàng", definition: "Mốc xác nhận giao hàng")
        do {
            try reviewLibrary.recordReview(draft, createProposal: true)
            fatalError("Invalid requirement accepted")
        } catch LibraryError.invalid { }
        precondition(reviewLibrary.documents.count == 1 && reviewLibrary.changes.isEmpty)
        draft.requirement = "REQ-042"
        try reviewLibrary.recordReview(draft, createProposal: true)
        let record = reviewLibrary.documents.last!
        precondition(record.sourceDocuments == [minutes.id] && record.notes.contains("Thuật ngữ"))
        precondition(reviewLibrary.changes.first?.source == record.id && reviewLibrary.revisions.isEmpty)
        try reviewLibrary.approve(reviewLibrary.changes[0].id)
        precondition(reviewLibrary.revisions.last?.markdown.contains("Áp dụng 14 ngày") == true)
        precondition(reviewLibrary.cleanup.isEmpty)
        print("Grill with Docs: validation, atomic save, source trail and BRD approval passed.")
        let handoff = HandoffDraft(focus: "Kiểm tra BRD",
                                   resumeNotes: "password=example-secret và pm@example.org",
                                   changeIDs: [reviewLibrary.changes[0].id])
        let report = try handoff.render(library: reviewLibrary, at: Date(timeIntervalSince1970: 0))
        precondition(report.contains("BRD v1") && report.contains("CR-001") && report.contains(record.id.uuidString))
        precondition(report.contains("grill-with-docs") && report.contains("[đã ẩn]"))
        precondition(!report.contains("example-secret") && !report.contains("pm@example.org"))
        precondition(!report.contains(record.notes))
        precondition(record.matches(record.id.uuidString, kind: nil, tag: nil))
        let handoffFile = try HandoffDraft.writeTemporary(report)
        defer { try? FileManager.default.removeItem(at: handoffFile) }
        let savedReport = try String(contentsOf: handoffFile, encoding: .utf8)
        precondition(savedReport == report && handoffFile.pathExtension == "md")
        let permissions = try FileManager.default.attributesOfItem(atPath: handoffFile.path)[.posixPermissions] as? NSNumber
        precondition(permissions?.intValue == 0o600)
        print("Handoff: selected references, redaction, document lookup and temporary Markdown passed.")
        try checkSlice1()
        print("Lát 1: migration, hàng chờ MCP, chống trùng, duyệt theo Project và cấu trúc BRD passed.")
        try checkAssistant()
        print("AI: lọc ứng viên, chặn chỉ số ngoài danh sách, tóm tắt tìm được passed.")
        try checkIndexing()
        print("BRD, legacy metadata, filters and TXT/PDF extraction passed. Image OCR runs unless a fixture directory is provided.")
    }

    static func checkIndexing() throws {
        let fixtureDirectory = CommandLine.arguments.drop { $0 != "--self-check" }.dropFirst().first.map { URL(fileURLWithPath: $0) }
        let folder = fixtureDirectory ?? FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { if fixtureDirectory == nil { try? FileManager.default.removeItem(at: folder) } }
        let phrase = "Refund policy"
        let attributed = NSAttributedString(string: phrase, attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("Helvetica" as CFString, 78, nil)
        ])
        let line = CTLineCreateWithAttributedString(attributed)
        let text = folder.appendingPathComponent("sample.txt")
        try phrase.write(to: text, atomically: true, encoding: .utf8)
        precondition(TextIndex.read(text).text == phrase)

        var page = CGRect(x: 0, y: 0, width: 900, height: 250)
        let pdf = folder.appendingPathComponent("sample.pdf")
        let pdfContext = CGContext(pdf as CFURL, mediaBox: &page, nil)!
        pdfContext.beginPDFPage(nil)
        pdfContext.textPosition = CGPoint(x: 40, y: 110)
        CTLineDraw(line, pdfContext)
        pdfContext.endPDFPage()
        pdfContext.closePDF()
        precondition(TextIndex.read(pdf).text.localizedStandardContains(phrase))

        let imageContext = CGContext(data: nil, width: 900, height: 250, bitsPerComponent: 8,
                                     bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                     bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        imageContext.setFillColor(gray: 1, alpha: 1)
        imageContext.fill(page)
        imageContext.textPosition = CGPoint(x: 40, y: 110)
        CTLineDraw(line, imageContext)
        let png = folder.appendingPathComponent("sample.png")
        let destination = CGImageDestinationCreateWithURL(png as CFURL, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, imageContext.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(destination))
        if fixtureDirectory != nil { return }
        let result = TextIndex.read(png)
        guard result.text.localizedStandardContains(phrase) else {
            throw LibraryError.invalid("OCR fixture: \(result.status) · \(result.text)")
        }
    }

    static func require(_ condition: Bool, line: Int = #line) throws {
        if !condition { throw LibraryError.invalid("Self-check dòng \(line) sai") }
    }

    static func expectError(_ code: String, _ body: () throws -> Void) {
        do { try body(); fatalError("Expected \(code)") } catch {
            precondition(error.localizedDescription.contains(code), "Expected \(code), got \(error.localizedDescription)")
        }
    }

    static func checkAssistant() throws {
        let limit = Document(title: "Hạn mức chuyển tiền", kind: .email, notes: "Tăng hạn mức lên 500 triệu")
        var old = Document(title: "Hạn mức cũ", kind: .reference, notes: "hạn mức 100 triệu")
        old.archived = true
        let other = Document(title: "Hoàn tiền", kind: .minutes, notes: "7 ngày")
        let pool = Assistant.candidates(terms: ["hạn mức", "500 triệu", " "], in: [other, old, limit])
        try require(pool.map(\.id) == [limit.id])
        try require(Assistant.candidates(terms: ["không có"], in: [limit]).isEmpty)
        let hits = Assistant.resolve([(0, "a"), (7, "bịa"), (-1, "bịa"), (0, "trùng")], candidates: pool)
        try require(hits.count == 1 && hits[0].document.id == limit.id && hits[0].reason == "a")
        var summarized = other
        summarized.summary = "chính sách đổi trả"
        try require(summarized.matches("đổi trả", kind: nil, tag: nil))
        var scoped = Library()
        var mine = Document(title: "Cũ của Project này", kind: .reference, notes: "", project: scoped.activeProject)
        mine.added = .distantPast
        var foreign = Document(title: "Cũ của Project khác", kind: .reference, notes: "", project: UUID())
        foreign.added = .distantPast
        scoped.documents = [mine, foreign]
        try require(scoped.cleanup.map(\.id) == [mine.id])
    }

    static func checkSlice1() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("pl-check-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let store = Store(folder: root)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)

        // US-PRJ-01: file v0.5 → backup, Project mặc định, điền bù người duyệt.
        let doc = UUID(), c1 = UUID(), c2 = UUID()
        let legacy = """
        {"documents":[{"id":"\(doc)","title":"MoM","kind":"Biên bản họp","notes":"Mục 1","indexedText":"","added":0,"archived":false}],
         "changes":[{"id":"\(c1)","number":1,"requirement":"REQ-007","proposed":"A","reason":"r","source":"\(doc)","sourceNote":"Mục 1","approvedRevision":1,"rejected":false},
                    {"id":"\(c2)","number":2,"requirement":"REQ-007","previous":"A","proposed":"B","reason":"r","source":"\(doc)","sourceNote":"Mục 1","rejected":false}],
         "requirements":{"REQ-007":"A"},
         "revisions":[{"id":1,"date":10,"markdown":"# BRD v1"}]}
        """
        try Data(legacy.utf8).write(to: store.metadata)
        var migrated = try store.loadLibrary()
        precondition(migrated.needsMigration)
        let backup = try store.backupLegacy()
        precondition(FileManager.default.contentsEqual(atPath: backup.path, andPath: store.metadata.path))
        migrated.migrate(reviewer: "Trúc")
        precondition(migrated.active?.id == Library.defaultProjectID && migrated.current["REQ-007"] == "A")
        precondition(migrated.active?.nextNumber == 8 && migrated.brd.count == 1)
        precondition(migrated.changes[0].approvedBy == "Trúc" && migrated.changes[0].origin == "migration")
        precondition(migrated.changes[0].approvedAt == Date(timeIntervalSinceReferenceDate: 10))
        precondition(migrated.changes[1].approvedBy == nil && migrated.documents[0].project == Library.defaultProjectID)
        try JSONEncoder().encode(migrated).write(to: store.metadata)
        try require(!store.loadLibrary().needsMigration)

        // US-ING-01: ingest, chống trùng, giới hạn đường dẫn.
        let allowed = root.appendingPathComponent("allowed", isDirectory: true)
        try FileManager.default.createDirectory(at: allowed, withIntermediateDirectories: true)
        let attachment = allowed.appendingPathComponent("spec.txt")
        try "Phụ lục".write(to: attachment, atomically: true, encoding: .utf8)
        let secret = root.appendingPathComponent("secret.txt")
        try "bí mật".write(to: secret, atomically: true, encoding: .utf8)
        try FileManager.default.createSymbolicLink(at: allowed.appendingPathComponent("link.txt"), withDestinationURL: secret)
        let intake = Intake(store: store, client: "check", attachments: allowed)
        let mail = try intake.ingest(project: "không gian chung", kind: "email", title: "Đổi hạn hoàn tiền",
                                     content: "Tăng lên 14 ngày", sourceKey: "msg-1", sender: "a@example.org",
                                     receivedAt: "2026-12-01T09:00:00Z", attachment: attachment.path)
        precondition(!mail.duplicate)
        try require(intake.ingest(project: "Không gian chung", kind: "email", title: "x", content: "y", sourceKey: "msg-1").id == mail.id)
        expectError("ERR-MCP-002") { _ = try intake.ingest(project: "Không gian chung", kind: "email", title: "x", content: "y",
                                                          sourceKey: "msg-2", attachment: allowed.appendingPathComponent("link.txt").path) }
        expectError("ERR-MCP-002") { _ = try intake.ingest(project: "Không gian chung", kind: "email", title: "x", content: "y",
                                                          sourceKey: "msg-3", attachment: secret.path) }
        expectError("ERR-MCP-001") { _ = try intake.ingest(project: "Không gian chung", kind: "email", title: "", content: "y", sourceKey: "msg-4") }
        expectError("ERR-MCP-003") { _ = try intake.ingest(project: "Không có", kind: "email", title: "x", content: "y", sourceKey: "msg-5") }

        // US-CR-01: propose trỏ tới tài liệu còn trong hàng chờ; một email một CR cho mỗi REQ.
        let p1 = try intake.propose(project: "Không gian chung", suggested: "REQ-007", proposed: "14 ngày", reason: "Email khách",
                                    source: mail.id.uuidString, sourceNote: "Đoạn 1")
        try require(intake.propose(project: "Không gian chung", suggested: "req-007", proposed: "14 ngày (sửa chữ)", reason: "r",
                                        source: mail.id.uuidString, sourceNote: "Đoạn 1").id == p1.id)
        let n1 = try intake.propose(project: "Không gian chung", suggested: "new", proposed: "Hiện hạn hoàn tiền", reason: "r",
                                    source: mail.id.uuidString, sourceNote: "Đoạn 2")
        let n2 = try intake.propose(project: "Không gian chung", suggested: "NEW", proposed: "Gửi email nhắc hạn", reason: "r",
                                    source: mail.id.uuidString, sourceNote: "Đoạn 3")
        precondition(n1.id != n2.id)
        expectError("ERR-MCP-001") { _ = try intake.propose(project: "Không gian chung", suggested: "new", proposed: "x", reason: "r",
                                                           source: mail.id.uuidString, sourceNote: "") }
        expectError("ERR-MCP-001") { _ = try intake.propose(project: "Không gian chung", suggested: "REQ-999", proposed: "x", reason: "r",
                                                           source: mail.id.uuidString, sourceNote: "s") }
        expectError("ERR-MCP-004") { _ = try intake.propose(project: "Không gian chung", suggested: "new", proposed: "x", reason: "r",
                                                           source: UUID().uuidString, sourceNote: "s") }
        try require(intake.brd(project: "Không gian chung").contains("4 mục trong hàng chờ"))

        // US-ING-02: nhập tài liệu trước CR, chạy lại không nhân đôi, CR thiếu nguồn ở lại hàng chờ.
        let orphanDoc = UUID()
        try store.write(QueueItem(id: UUID(), sourceKey: "orphan", client: "check",
                                  change: Change(number: 0, requirement: "", proposed: "x", reason: "r", source: orphanDoc,
                                                 sourceNote: "s", project: Library.defaultProjectID, suggested: "new", sourceKey: "orphan")))
        var library = try store.loadLibrary()
        let batch = store.items(in: store.pending)
        precondition(batch.items.count == 5 && batch.broken.isEmpty)
        let result = store.apply(batch.items, to: &library)
        precondition(result.done.count == 4 && result.waiting.count == 1 && result.failed.first?.contains("ERR-ING-002") == true)
        precondition(library.documents.contains { $0.id == mail.id && $0.file?.hasPrefix("Files/") == true && $0.sender == "a@example.org" })
        precondition(library.changes.filter { !$0.assigned }.count == 3)
        // App tắt sau khi lưu, trước khi chuyển mục: lần nhập sau không tạo trùng.
        var again = library
        _ = store.apply(batch.items, to: &again)
        precondition(again.changes.count == library.changes.count && again.documents.count == library.documents.count)
        try JSONEncoder().encode(library).write(to: store.metadata)
        store.markProcessed(result.done, items: batch.items)
        precondition(store.pendingCount == 1)
        try require(intake.ingest(project: "Không gian chung", kind: "email", title: "x", content: "y", sourceKey: "msg-1").duplicate)
        try "{hỏng".write(to: store.pending.appendingPathComponent("broken.json"), atomically: true, encoding: .utf8)
        precondition(store.items(in: store.pending).broken == ["broken.json"])

        // US-CR-02: PO chọn REQ đích, app cấp mã theo Project, chặn REQ đích vừa đổi.
        let fromMail = library.changes.first { $0.suggested == "REQ-007" }!
        let newOne = library.changes.first { $0.proposed == "Hiện hạn hoàn tiền" }!
        let newTwo = library.changes.first { $0.proposed == "Gửi email nhắc hạn" }!
        try library.approve(newOne.id, target: nil, section: "Phạm vi", reviewer: "Trúc")
        precondition(library.current["REQ-008"] == "Hiện hạn hoàn tiền" && library.active?.section(of: "REQ-008") == "Phạm vi")
        let approvedNew = library.changes.first { $0.id == newOne.id }!
        precondition(approvedNew.approvedBy == "Trúc" && approvedNew.approvedAt != nil && approvedNew.requirement == "REQ-008")
        expectError("ERR-CR-001") { try library.approve(fromMail.id, target: "REQ-007", expected: "nội dung cũ đã thấy", reviewer: "Trúc") }
        try library.approve(fromMail.id, target: "REQ-007", expected: "A", reviewer: "Trúc")
        precondition(library.current["REQ-007"] == "14 ngày" && library.brd.last?.markdown.contains("Duyệt bởi Trúc") == true)
        library.reject(newTwo.id)
        precondition(library.changes.first { $0.id == newTwo.id }?.rejected == true)
        let brdText = library.brd.last!.markdown
        precondition(brdText.contains("## Phạm vi\n\n### REQ-008") && brdText.contains("Đổi hạn hoàn tiền · Đoạn 1"))

        // US-PRJ-02: mã REQ độc lập giữa Project, tên trùng bị chặn.
        expectError("ERR-PRJ-001") { try library.addProject(name: "không gian chung") }
        try library.addProject(name: "Ví điện tử")
        precondition(library.current.isEmpty && library.brd.isEmpty)
        let walletDoc = Document(title: "Ghi nhận họp ví", kind: .verbal, notes: "Cần hạn mức", project: library.activeProject, speaker: "Lan")
        library.documents.append(walletDoc)
        var walletChange = Change(number: library.changes.count + 1, requirement: "", proposed: "Hạn mức 5 triệu", reason: "Họp",
                                  source: walletDoc.id, sourceNote: "Phút 3", project: library.activeProject, suggested: "new", origin: "mcp:check")
        walletChange.sourceKey = "wallet"
        library.changes.append(walletChange)
        try library.approve(walletChange.id, reviewer: "Trúc")
        precondition(library.current["REQ-001"] == "Hạn mức 5 triệu" && library.brd.map(\.id) == [1])
        library.activeProject = Library.defaultProjectID
        precondition(library.current["REQ-001"] == nil && library.current["REQ-007"] == "14 ngày")

        // US-BRD-02: đổi cấu trúc sinh phiên bản mới, không xoá mục còn REQ.
        let before = library.brd.count
        try library.moveRequirement("REQ-008", to: "Ràng buộc", reviewer: "Trúc")
        precondition(library.brd.count == before + 1 && library.brd.last?.structural == true)
        precondition(library.brd.last!.markdown.contains("Đổi cấu trúc • REQ-008 chuyển sang mục Ràng buộc"))
        expectError("ERR-BRD-001") { try library.setSections(["Mục tiêu"], reviewer: "Trúc") }
        try library.setSections(Project.defaultSections + ["Phụ lục"], reviewer: "Trúc")
        precondition(library.active?.sections.last == "Phụ lục" && library.brd.count == before + 2)

        // Tool đọc.
        try JSONEncoder().encode(library).write(to: store.metadata)
        let found = try intake.search(project: "Không gian chung", query: "hoàn tiền")
        precondition(found.contains(mail.id.uuidString) && found.contains("1 mục trong hàng chờ"))
        try require(intake.brd(project: "Ví điện tử").contains("REQ-001 [Mục tiêu]: Hạn mức 5 triệu"))
    }
}
