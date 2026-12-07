import Foundation

enum Kind: String, Codable, CaseIterable, Identifiable {
    case minutes = "Biên bản họp"
    case reference = "Tài liệu tham chiếu"
    case analysis = "Bài phân tích"
    case research = "Nghiên cứu thị trường"
    case email = "Email"
    case verbal = "Ghi nhận lời nói"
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
    // Lát 1: mọi trường mới là optional để đọc được library.json v0.5.
    var project: UUID?
    var sender: String?
    var receivedAt: Date?
    var speaker: String?
    var recordedBy: String?
    var sourceKey: String?
    /// Tóm tắt do PO nhận từ gợi ý AI.
    var summary: String?

    func matches(_ query: String, kind filter: Kind?, tag: String?) -> Bool {
        (filter == nil || kind == filter) &&
        (tag == nil || (tags ?? []).contains { $0 == tag }) &&
        (query.isEmpty || ([title, notes, kind.rawValue, indexedText, id.uuidString, sender ?? "", speaker ?? "", summary ?? ""] + (tags ?? []))
            .contains { $0.localizedStandardContains(query) })
    }
}

struct Change: Codable, Identifiable {
    var id = UUID()
    var number: Int
    /// Rỗng khi CR đến từ MCP và PO chưa chọn REQ đích.
    var requirement: String
    var previous: String?
    var proposed: String
    var reason: String
    var source: UUID
    var sourceNote: String
    var approvedRevision: Int?
    var rejected = false
    var project: UUID?
    /// REQ agent gợi ý: mã có sẵn hoặc "new".
    var suggested: String?
    var origin: String?
    var section: String?
    var approvedBy: String?
    var approvedAt: Date?
    var sourceKey: String?
    var approved: Bool { approvedRevision != nil }
    var assigned: Bool { !requirement.isEmpty }
    var code: String { String(format: "CR-%03d", number) }
}

struct Revision: Codable, Identifiable {
    var id: Int
    var date = Date()
    var markdown: String
    var project: UUID?
    var structural: Bool?
    var by: String?
}

struct Project: Codable, Identifiable {
    var id = UUID()
    var name: String
    var sections: [String]
    var requirements: [String: String] = [:]
    var placement: [String: String] = [:]
    var nextNumber = 1

    static let defaultSections = ["Mục tiêu", "Phạm vi", "Yêu cầu chức năng", "Quy tắc nghiệp vụ", "Ràng buộc"]

    func section(of code: String) -> String { placement[code] ?? sections.first ?? "Yêu cầu" }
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
    /// Chỉ còn ý nghĩa với file v0.5; migrate() chuyển sang Project mặc định.
    var requirements: [String: String] = [:]
    var revisions: [Revision] = []
    var projects: [Project]?
    var activeProject: UUID?

    init() {
        let project = Project(id: Self.defaultProjectID, name: Self.defaultProjectName, sections: Project.defaultSections)
        projects = [project]
        activeProject = project.id
    }

    static let defaultProjectName = "Không gian chung"
    /// ID cố định để app và MCP server (chuyển đổi file v0.5 trong bộ nhớ) cùng trỏ một Project.
    static let defaultProjectID = UUID(uuidString: "00000000-0000-0000-0000-00000000D0C5")!

    var needsMigration: Bool { projects == nil }

    /// BR-MIG-002: dữ liệu v0.5 vào Project mặc định, CR đã duyệt được điền bù người duyệt.
    mutating func migrate(reviewer: String) {
        guard projects == nil else { return }
        var project = Project(id: Self.defaultProjectID, name: Self.defaultProjectName, sections: Project.defaultSections)
        project.requirements = requirements
        for code in requirements.keys { project.placement[code] = project.sections[2] }
        project.nextNumber = (requirements.keys.compactMap { Int($0.dropFirst(4)) }.max() ?? 0) + 1
        for index in documents.indices { documents[index].project = project.id }
        for index in revisions.indices { revisions[index].project = project.id }
        for index in changes.indices {
            changes[index].project = project.id
            changes[index].origin = changes[index].origin ?? "ui"
            if let version = changes[index].approvedRevision {
                changes[index].approvedBy = reviewer
                changes[index].approvedAt = revisions.first { $0.id == version }?.date
                changes[index].origin = "migration"
                changes[index].section = project.sections[2]
            }
        }
        requirements = [:]
        projects = [project]
        activeProject = project.id
    }

    // MARK: Project đang chọn

    var activeIndex: Int? { projects?.firstIndex { $0.id == activeProject } ?? (projects?.isEmpty == false ? 0 : nil) }
    var active: Project? { activeIndex.map { projects![$0] } }
    var current: [String: String] { active?.requirements ?? [:] }
    var brd: [Revision] { revisions.filter { $0.project == active?.id } }
    var projectChanges: [Change] { changes.filter { $0.project == active?.id } }
    var projectDocuments: [Document] { documents.filter { $0.project == nil || $0.project == active?.id } }

    func project(named key: String) -> Project? {
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        return projects?.first { $0.id.uuidString.caseInsensitiveCompare(key) == .orderedSame
            || $0.name.compare(key, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame }
    }

    mutating func addProject(name: String) throws {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { throw LibraryError.invalid("Nhập tên Project.") }
        guard project(named: clean) == nil else { throw LibraryError.invalid("ERR-PRJ-001 · Đã có Project tên này.") }
        let project = Project(name: clean, sections: Project.defaultSections)
        projects = (projects ?? []) + [project]
        activeProject = project.id
    }

    // MARK: Đề xuất và duyệt

    mutating func propose(requirement: String, proposed: String, reason: String, source: UUID?, sourceNote: String,
                          origin: String = "ui") throws {
        let code = requirement.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        let proposal = proposed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard code.range(of: #"^REQ-[0-9]+$"#, options: .regularExpression) != nil,
              !proposal.isEmpty, !reason.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !sourceNote.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let source, documents.contains(where: { $0.id == source && !$0.archived }) else {
            throw LibraryError.invalid("Nhập mã dạng REQ-001, nội dung mới, lý do, tài liệu nguồn và vị trí trích dẫn.")
        }
        guard let project = active else { throw LibraryError.invalid("Chưa chọn Project.") }
        changes.append(Change(number: changes.count + 1, requirement: code, previous: project.requirements[code],
                              proposed: proposal, reason: reason, source: source, sourceNote: sourceNote,
                              project: project.id, origin: origin))
    }

    /// Duyệt CR. CR chưa gán REQ (từ MCP) cần `target`: mã REQ có sẵn, hoặc nil để app cấp mã mới.
    /// `expected` là nội dung REQ đích PO đang thấy khi bấm duyệt (BR-CR-004).
    mutating func approve(_ id: UUID, target: String? = nil, section: String? = nil, expected: String? = nil,
                          reviewer: String = NSFullUserName()) throws {
        guard let index = changes.firstIndex(where: { $0.id == id && !$0.approved && !$0.rejected }) else { return }
        var change = changes[index]
        guard let projectIndex = projects?.firstIndex(where: { $0.id == (change.project ?? activeProject) }) else {
            throw LibraryError.invalid("Không tìm thấy Project của đề xuất.")
        }
        var project = projects![projectIndex]
        if change.assigned {
            guard project.requirements[change.requirement] == change.previous else {
                throw LibraryError.invalid("Yêu cầu đã thay đổi sau khi tạo đề xuất. Hãy đối chiếu BRD hiện hành và tạo đề xuất mới.")
            }
        } else if let target, !target.isEmpty {
            guard let existing = project.requirements[target] else {
                throw LibraryError.invalid("\(target) không có trong Project \(project.name).")
            }
            guard existing == expected else {
                throw LibraryError.invalid("ERR-CR-001 · \(target) vừa được cập nhật. Xem nội dung mới trước khi duyệt.")
            }
            change.requirement = target
            change.previous = existing
        } else {
            var code: String
            repeat {
                code = String(format: "REQ-%03d", project.nextNumber)
                project.nextNumber += 1
            } while project.requirements[code] != nil
            change.requirement = code
            change.previous = nil
        }
        let placed = section ?? project.placement[change.requirement] ?? project.sections.first
        guard let placed, project.sections.contains(placed) else {
            throw LibraryError.invalid("Chọn mục BRD cho \(change.requirement).")
        }
        project.requirements[change.requirement] = change.proposed
        project.placement[change.requirement] = placed
        let version = revisions.filter { $0.project == project.id }.count + 1
        change.section = placed
        change.approvedRevision = version
        change.approvedBy = reviewer
        change.approvedAt = Date()
        changes[index] = change
        projects![projectIndex] = project
        let header = ["Thay đổi • \(change.code) · \(change.requirement)", "Lý do • \(change.reason)", "Duyệt • \(reviewer)"]
        revisions.append(Revision(id: version, markdown: render(project, version: version, header: header),
                                  project: project.id, structural: false, by: reviewer))
    }

    mutating func reject(_ id: UUID) {
        if let index = changes.firstIndex(where: { $0.id == id && !$0.approved }) { changes[index].rejected = true }
    }

    // MARK: Cấu trúc BRD (BR-BRD-001)

    mutating func setSections(_ names: [String], reviewer: String = NSFullUserName()) throws {
        var seen = Set<String>()
        let clean = names.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && seen.insert($0.lowercased()).inserted }
        guard !clean.isEmpty else { throw LibraryError.invalid("BRD cần ít nhất một mục.") }
        guard let projectIndex = activeIndex else { throw LibraryError.invalid("Chưa chọn Project.") }
        var project = projects![projectIndex]
        guard clean != project.sections else { return }
        for removed in project.sections where !clean.contains(removed) {
            let count = project.requirements.keys.filter { project.section(of: $0) == removed }.count
            if count > 0 {
                throw LibraryError.invalid("ERR-BRD-001 · Mục \(removed) còn \(count) REQ. Chuyển REQ sang mục khác trước.")
            }
        }
        project.sections = clean
        projects![projectIndex] = project
        appendStructural(project, note: "Cập nhật danh sách mục", reviewer: reviewer)
    }

    mutating func moveRequirement(_ code: String, to section: String, reviewer: String = NSFullUserName()) throws {
        guard let projectIndex = activeIndex else { throw LibraryError.invalid("Chưa chọn Project.") }
        var project = projects![projectIndex]
        guard project.requirements[code] != nil, project.sections.contains(section) else {
            throw LibraryError.invalid("Không chuyển được \(code) sang \(section).")
        }
        guard project.section(of: code) != section else { return }
        project.placement[code] = section
        projects![projectIndex] = project
        appendStructural(project, note: "\(code) chuyển sang mục \(section)", reviewer: reviewer)
    }

    private mutating func appendStructural(_ project: Project, note: String, reviewer: String) {
        let version = revisions.filter { $0.project == project.id }.count + 1
        let header = ["Đổi cấu trúc • \(note)", "Duyệt • \(reviewer)"]
        revisions.append(Revision(id: version, markdown: render(project, version: version, header: header),
                                  project: project.id, structural: true, by: reviewer))
    }

    // MARK: Render

    func latestDecision(for requirement: String, in project: UUID? = nil) -> Change? {
        let projectID = project ?? active?.id
        return changes.filter { $0.project == projectID && $0.requirement == requirement && $0.approved }
            .max { ($0.approvedRevision ?? 0) < ($1.approvedRevision ?? 0) }
    }

    func render(_ project: Project, version: Int, header: [String]) -> String {
        let body = project.sections.map { section -> String in
            let codes = project.requirements.keys.filter { project.section(of: $0) == section }.sorted()
            guard !codes.isEmpty else { return "## \(section)\n\nChưa có yêu cầu." }
            let items = codes.map { code -> String in
                let text = project.requirements[code, default: ""]
                guard let decision = latestDecision(for: code, in: project.id) else { return "### \(code)\n\n\(text)" }
                let doc = documents.first { $0.id == decision.source }
                let source = doc.map { $0.archived ? "\($0.title) (đã lưu trữ)" : $0.title } ?? decision.source.uuidString
                let reviewer = decision.approvedBy.map { " · Duyệt bởi \($0)" } ?? ""
                return "### \(code)\n\n\(text)\n\nNguồn • \(decision.code) · \(source) · \(decision.sourceNote)\(reviewer)"
            }
            return "## \(section)\n\n" + items.joined(separator: "\n\n")
        }
        return (["# \(project.name) · BRD v\(version)"] + header + body).joined(separator: "\n\n")
    }

    static func sample() throws -> Library {
        var library = Library()
        let projectID = library.activeProject
        let minutes = Document(title: "Biên bản họp về chính sách hoàn tiền", kind: .minutes,
                               notes: "Mục 1. Duyệt mốc 7 ngày kể từ khi nhận hàng.\nMục 2. Đề xuất tăng lên 14 ngày sau khi có phản hồi từ bộ phận hỗ trợ.",
                               project: projectID)
        let research = Document(title: "Phân tích yêu cầu hỗ trợ sau mua", kind: .analysis,
                                 notes: "Nhóm hỗ trợ đề xuất hiển thị ngày hết hạn ngay trên chi tiết đơn hàng.", project: projectID)
        library.documents = [minutes, research]
        try library.propose(requirement: "REQ-042", proposed: "Khách có thể yêu cầu hoàn tiền trong 7 ngày kể từ khi nhận hàng.",
                            reason: "Chốt chính sách ban đầu.", source: minutes.id, sourceNote: "Mục 1")
        try library.approve(library.changes[0].id, reviewer: "Dữ liệu mẫu")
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
        return projectDocuments.filter { !$0.archived && $0.added < cutoff && !cited.contains($0.id) }
    }

    var onboarding: [Document] {
        var seen = Set<UUID>()
        let ids = projectChanges.filter(\.approved).sorted { ($0.approvedRevision ?? 0) > ($1.approvedRevision ?? 0) }.map(\.source)
        let sources = ids.compactMap { id in documents.first { $0.id == id && !$0.archived } }
        let references = projectDocuments.reversed().filter { !$0.archived && $0.kind != .minutes }
        return Array((sources + references).filter { seen.insert($0.id).inserted }.prefix(8))
    }
}
