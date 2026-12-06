import Foundation

enum Kind: String, Codable, CaseIterable, Identifiable {
    case minutes = "Biên bản họp"
    case reference = "Tài liệu tham chiếu"
    case analysis = "Bài phân tích"
    case research = "Nghiên cứu thị trường"
    var id: Self { self }
}

struct Document: Codable, Identifiable {
    var id = UUID()
    var title: String
    var kind: Kind
    var notes: String
    var file: String?
    var indexedText = ""
    var added = Date()
    var archived = false
    var tags: [String]?
    var inbox: Bool?
    var ocrStatus: String?
    var sourceDocuments: [UUID]?

    func matches(_ query: String, kind filter: Kind?, tag: String?) -> Bool {
        (filter == nil || kind == filter) &&
        (tag == nil || (tags ?? []).contains { $0 == tag }) &&
        (query.isEmpty || ([title, notes, kind.rawValue, indexedText, id.uuidString] + (tags ?? []))
            .contains { $0.localizedStandardContains(query) })
    }
}

struct Change: Codable, Identifiable {
    var id = UUID()
    var number: Int
    var requirement: String
    var previous: String?
    var proposed: String
    var reason: String
    var source: UUID
    var sourceNote: String
    var approvedRevision: Int?
    var approved: Bool { approvedRevision != nil }
    var rejected = false
    var code: String { String(format: "CR-%03d", number) }
}

struct Revision: Codable, Identifiable {
    var id: Int
    var date = Date()
    var markdown: String
}

enum LibraryError: LocalizedError {
    case invalid(String)
    var errorDescription: String? {
        switch self { case .invalid(let message): return message }
    }
}

struct Library: Codable {
    var documents: [Document] = []
    var changes: [Change] = []
    var requirements: [String: String] = [:]
    var revisions: [Revision] = []

    mutating func propose(requirement: String, proposed: String, reason: String, source: UUID?, sourceNote: String) throws {
        let code = requirement.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        let proposal = proposed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard code.range(of: #"^REQ-[0-9]+$"#, options: .regularExpression) != nil,
              !proposal.isEmpty, !reason.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !sourceNote.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let source, documents.contains(where: { $0.id == source && !$0.archived }) else {
            throw LibraryError.invalid("Nhập mã dạng REQ-001, nội dung mới, lý do, tài liệu nguồn và vị trí trích dẫn.")
        }
        changes.append(Change(number: changes.count + 1, requirement: code, previous: requirements[code],
                              proposed: proposal, reason: reason, source: source, sourceNote: sourceNote))
    }

    mutating func approve(_ id: UUID) throws {
        guard let index = changes.firstIndex(where: { $0.id == id && !$0.approved && !$0.rejected }) else { return }
        let change = changes[index]
        guard requirements[change.requirement] == change.previous else {
            throw LibraryError.invalid("Yêu cầu đã thay đổi sau khi tạo đề xuất. Hãy đối chiếu BRD hiện hành và tạo đề xuất mới.")
        }
        let version = revisions.count + 1
        changes[index].approvedRevision = version
        requirements[change.requirement] = change.proposed
        let sections = requirements.keys.sorted().map { key in
            guard let decision = latestDecision(for: key) else {
                return "## \(key)\n\n\(requirements[key, default: ""])"
            }
            let source = documents.first { $0.id == decision.source }?.title ?? decision.source.uuidString
            return "## \(key)\n\n\(requirements[key, default: ""])\n\nNguồn • \(decision.code) · \(source) · \(decision.sourceNote)"
        }
        let header = "# BRD v\(version)\n\nThay đổi • \(change.code) · \(change.requirement)\n\nLý do • \(change.reason)"
        revisions.append(Revision(id: version, markdown: ([header] + sections).joined(separator: "\n\n")))
    }

    func latestDecision(for requirement: String) -> Change? {
        changes.filter { $0.requirement == requirement && $0.approved }
            .max { ($0.approvedRevision ?? 0) < ($1.approvedRevision ?? 0) }
    }

    static func sample() throws -> Library {
        var library = Library()
        let minutes = Document(title: "Biên bản họp về chính sách hoàn tiền", kind: .minutes,
                               notes: "Mục 1. Duyệt mốc 7 ngày kể từ khi nhận hàng.\nMục 2. Đề xuất tăng lên 14 ngày sau khi có phản hồi từ bộ phận hỗ trợ.")
        let research = Document(title: "Phân tích yêu cầu hỗ trợ sau mua", kind: .analysis,
                                 notes: "Nhóm hỗ trợ đề xuất hiển thị ngày hết hạn ngay trên chi tiết đơn hàng.")
        library.documents = [minutes, research]
        try library.propose(requirement: "REQ-042", proposed: "Khách có thể yêu cầu hoàn tiền trong 7 ngày kể từ khi nhận hàng.",
                            reason: "Chốt chính sách ban đầu.", source: minutes.id, sourceNote: "Mục 1")
        try library.approve(library.changes[0].id)
        try library.propose(requirement: "REQ-042", proposed: "Khách có thể yêu cầu hoàn tiền trong 14 ngày kể từ khi nhận hàng.",
                            reason: "Bộ phận hỗ trợ ghi nhận nhiều yêu cầu đến sau ngày thứ 7.", source: minutes.id, sourceNote: "Mục 2")
        try library.propose(requirement: "REQ-043", proposed: "Hiển thị ngày hết hạn hoàn tiền trên chi tiết đơn hàng.",
                            reason: "Khách cần biết hạn cuối trước khi liên hệ hỗ trợ.", source: research.id, sourceNote: "Đề xuất của nhóm hỗ trợ")
        return library
    }

    var cleanup: [Document] {
        let cited = Set(changes.filter { !$0.rejected }.map(\.source) +
                        documents.flatMap { $0.sourceDocuments ?? [] })
        let cutoff = Calendar.current.date(byAdding: .month, value: -6, to: Date()) ?? .distantPast
        return documents.filter { !$0.archived && $0.added < cutoff && !cited.contains($0.id) }
    }

    var onboarding: [Document] {
        var seen = Set<UUID>()
        let ids = changes.filter(\.approved).sorted { ($0.approvedRevision ?? 0) > ($1.approvedRevision ?? 0) }.map(\.source)
        let sources = ids.compactMap { id in documents.first { $0.id == id && !$0.archived } }
        let references = documents.reversed().filter { !$0.archived && $0.kind != .minutes }
        return Array((sources + references).filter { seen.insert($0.id).inserted }.prefix(8))
    }
}
