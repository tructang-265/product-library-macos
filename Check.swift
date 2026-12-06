import Foundation
import CoreText
import ImageIO
import UniformTypeIdentifiers

@main
struct Check {
    static func main() throws {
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
        precondition(saved.requirements["REQ-042"] == "14 ngày")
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
        try checkIndexing()
        print("BRD, legacy metadata, filters and TXT/PDF extraction passed. Image OCR runs unless a fixture directory is provided.")
    }

    static func checkIndexing() throws {
        let fixtureDirectory = CommandLine.arguments.dropFirst().first.map { URL(fileURLWithPath: $0) }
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
}
