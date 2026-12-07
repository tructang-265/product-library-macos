import SwiftUI
import AppKit
import PDFKit
import UniformTypeIdentifiers

private let accent = Color.teal

enum Screen: String, CaseIterable, Identifiable {
    case inbox = "Hộp thư đến"
    case library = "Thư viện"
    case overview = "Yêu cầu hiện hành"
    case changes = "Thay đổi yêu cầu"
    case grill = "Grill with Docs"
    case handoff = "Bàn giao"
    case brd = "Phiên bản BRD"
    case onboarding = "Tài liệu nên đọc"
    case cleanup = "Rà soát lưu trữ"
    var id: Self { self }
    var icon: String {
        switch self {
        case .inbox: "tray"
        case .overview: "square.grid.2x2"
        case .library: "books.vertical"
        case .changes: "checklist"
        case .grill: "bubble.left.and.text.bubble.right"
        case .handoff: "arrow.right.doc.on.clipboard"
        case .brd: "doc.badge.clock"
        case .onboarding: "bookmark"
        case .cleanup: "archivebox"
        }
    }
}

struct ProductLibraryApp: App {
    var body: some Scene {
        Window("Product Library", id: "workspace") { WorkspaceView() }
            .defaultSize(width: 1050, height: 720)
            .windowResizability(.contentMinSize)
    }
}

struct WorkspaceView: View {
    @State private var library: Library = Library()
    @State private var screen: Screen = .library
    @State private var query: String = ""
    @State private var showArchived: Bool = false
    @State private var selectedDocument: UUID?
    @State private var selectedVersion: Int?
    @State private var addDocument: Bool = false
    @State private var addChange: Bool = false
    @State private var error: String?
    @State private var ready: Bool = false
    @State private var loaded: Bool = false
    @State private var personalLibrary: Library?
    @State private var kindFilter: Kind?
    @State private var tagFilter: String?
    @State private var importing = false
    @State private var indexing: Set<UUID> = []
    @State private var editingDocument: Document?
    @State private var addProject = false
    @State private var editSections = false
    @State private var queueStatus = ""

    private let store = Store.standard
    private var folder: URL { store.folder }
    private var metadata: URL { store.metadata }
    private var visibleDocuments: [Document] {
        library.projectDocuments.reversed().filter { doc in
            if screen == .inbox {
                guard doc.inbox == true && !doc.archived else { return false }
            } else {
                guard doc.archived == showArchived else { return false }
            }
            return doc.matches(query, kind: kindFilter, tag: tagFilter)
        }
    }
    private var tags: [String] {
        Set(library.documents.flatMap { $0.tags ?? [] }).sorted()
    }

    var body: some View {
        NavigationSplitView {
            List {
                Section("Không gian cá nhân") {
                    ForEach(Screen.allCases) { item in
                        Button {
                            screen = item
                            selectedVersion = nil
                            selectedDocument = nil
                            query = ""
                            kindFilter = nil
                            tagFilter = nil
                        } label: {
                            Label(item.rawValue, systemImage: item.icon)
                                .padding(.vertical, 5)
                                .foregroundStyle(screen == item ? accent : Color.primary)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 188, ideal: 215)
        } detail: {
            VStack(alignment: .leading, spacing: 22) {
                header
                Divider()
                if ready {
                    switch screen {
                    case .overview: overview
                    case .library, .inbox: documentWorkspace
                    case .changes: changes
                    case .grill: GrillReviewView(library: library, save: saveReview)
                    case .handoff: HandoffView(library: library)
                    case .brd: revisions
                    case .onboarding: onboarding
                    case .cleanup: documents(library.cleanup, empty: "Chưa có tài liệu trên 6 tháng cần rà soát.")
                    }
                } else {
                    empty("Không gian dữ liệu chưa sẵn sàng.", icon: "externaldrive")
                }
            }
            .padding(30)
            .frame(minWidth: 660, minHeight: 540)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(Color(nsColor: .windowBackgroundColor))
        }
        .task { load() }
        // shortcut: quét hàng chờ 3 giây/lần thay cho theo dõi thư mục; đổi sang DispatchSource nếu hàng chờ lớn.
        .onReceive(Timer.publish(every: 3, on: .main, in: .common).autoconnect()) { _ in importQueue() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in importQueue() }
        .sheet(isPresented: $addProject) {
            TextPrompt(title: "Thêm Project", label: "Tên Project", text: "", multiline: false) { name in
                try update { try $0.addProject(name: name) }
                selectedVersion = nil
            }
        }
        .sheet(isPresented: $editSections) {
            TextPrompt(title: "Mục BRD", label: "Mỗi dòng một mục, theo thứ tự trong BRD",
                       text: (library.active?.sections ?? []).joined(separator: "\n"), multiline: true) { text in
                try update { try $0.setSections(text.components(separatedBy: .newlines)) }
            }
        }
        .sheet(isPresented: $addDocument) { DocumentForm(save: saveDocument) }
        .sheet(item: $editingDocument) { doc in
            DocumentForm(document: doc) { title, kind, notes, tags, _, verbal in
                try validateTitle(title)
                try update { data in
                    guard let index = data.documents.firstIndex(where: { $0.id == doc.id }) else { return }
                    data.documents[index].title = title
                    data.documents[index].kind = kind
                    data.documents[index].notes = notes
                    data.documents[index].tags = tags
                    if let verbal { verbal.apply(to: &data.documents[index]) }
                }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            run { try importDocuments(result.get()) }
        }
        .sheet(isPresented: $addChange) {
            ChangeForm(documents: library.projectDocuments.filter { !$0.archived }) { code, content, reason, source, note in
                try update { try $0.propose(requirement: code, proposed: content, reason: reason, source: source, sourceNote: note) }
            }
        }
        .alert("Không thể hoàn tất", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("Đóng") { error = nil }
        } message: { Text(error ?? "") }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("PRODUCT LIBRARY").font(.caption.monospaced().weight(.semibold)).tracking(2).foregroundStyle(accent)
                Spacer()
                if let personalLibrary {
                    Button("Thoát dữ liệu mẫu") {
                        library = personalLibrary
                        self.personalLibrary = nil
                        selectedVersion = nil
                        screen = .overview
                    }
                } else if screen == .overview && ready && !library.documents.isEmpty {
                    Button("Thử dữ liệu mẫu", action: showSample).disabled(!indexing.isEmpty)
                } else {
                    Label("Lưu trên máy", systemImage: "internaldrive").font(.caption).foregroundStyle(.secondary)
                }
            }
            if ready, let active = library.active {
                HStack(spacing: 10) {
                    Picker("Project", selection: Binding(get: { active.id }, set: { id in
                        run { try update { $0.activeProject = id } }
                        selectedVersion = nil
                        selectedDocument = nil
                    })) {
                        ForEach(library.projects ?? []) { Text($0.name).tag($0.id) }
                    }.fixedSize()
                    Button("Thêm Project", systemImage: "plus.rectangle.on.folder") { addProject = true }
                        .disabled(personalLibrary != nil)
                    Button("Mục BRD", systemImage: "list.bullet.indent") { editSections = true }
                    Spacer()
                    if !queueStatus.isEmpty {
                        Label(queueStatus, systemImage: "tray.full").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            HStack {
                Text(screen.rawValue).font(.system(size: 35, weight: .semibold))
                Spacer()
                if screen == .library || screen == .inbox {
                    Button("Tạo ghi chú", systemImage: "square.and.pencil") { addDocument = true }
                        .disabled(!ready || personalLibrary != nil)
                    Button("Nhập tệp", systemImage: "tray.and.arrow.down") { importing = true }
                        .buttonStyle(.borderedProminent).tint(accent).disabled(!ready || personalLibrary != nil)
                }
                if screen == .changes || screen == .overview {
                    Button("Tạo đề xuất", systemImage: "plus") { addChange = true }
                        .buttonStyle(.borderedProminent).tint(accent).disabled(!library.projectDocuments.contains { !$0.archived })
                }
            }
            if screen == .library || screen == .inbox {
                HStack {
                    TextField("Tìm theo tên, mã, tag hoặc nội dung", text: $query)
                        .textFieldStyle(.roundedBorder)
                    Picker("Loại", selection: $kindFilter) {
                        Text("Tất cả").tag(Kind?.none)
                        ForEach(Kind.allCases) { Text($0.rawValue).tag(Optional($0)) }
                    }.fixedSize()
                    Picker("Tag", selection: $tagFilter) {
                        Text("Tất cả").tag(String?.none)
                        ForEach(tags, id: \.self) { Text($0).tag(Optional($0)) }
                    }.fixedSize()
                    if screen == .library {
                        Toggle("Đã lưu trữ", isOn: $showArchived).toggleStyle(.checkbox)
                    }
                }
                if !indexing.isEmpty { ProgressView("Đang đọc nội dung tệp…").controlSize(.small) }
                if screen == .library {
                    AskLibraryPanel(documents: library.projectDocuments) { doc in
                        showArchived = doc.archived
                        query = ""
                        kindFilter = nil
                        tagFilter = nil
                        selectedDocument = doc.id
                    }
                }
            }
        }
    }

    private var documentWorkspace: some View {
        let items = visibleDocuments
        let selected = items.first { $0.id == selectedDocument } ?? items.first
        return Group {
            if items.isEmpty {
                empty(screen == .inbox ? "Tài liệu mới nhập sẽ nằm ở đây để phân loại."
                      : "Không có tài liệu phù hợp. Nhập tệp hoặc đổi bộ lọc.", icon: "tray")
            } else {
                HSplitView {
                    ScrollView {
                        LazyVStack(spacing: 6) {
                            ForEach(items) { doc in
                                Button {
                                    selectedDocument = doc.id
                                } label: {
                                    VStack(alignment: .leading, spacing: 5) {
                                        Text(doc.title).font(.headline).lineLimit(2)
                                        Text(doc.inbox == true ? "Chờ phân loại · \(doc.kind.rawValue)" : doc.kind.rawValue)
                                            .font(.caption).foregroundStyle(.secondary)
                                        if let tags = doc.tags, !tags.isEmpty {
                                            Text(tags.joined(separator: " · ")).font(.caption).foregroundStyle(accent).lineLimit(1)
                                        }
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(10)
                                    .background(selected?.id == doc.id ? accent.opacity(0.16) : Color.clear,
                                                in: RoundedRectangle(cornerRadius: 7))
                                    .contentShape(Rectangle())
                                }.buttonStyle(.plain)
                            }
                        }.padding(.trailing, 8)
                    }.frame(minWidth: 185, idealWidth: 235)
                    if let selected {
                        documentDetail(selected).id(selected.id)
                    }
                }
            }
        }
    }

    private func documentDetail(_ doc: Document) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text(doc.title).font(.title2.bold())
                Text("\(doc.kind.rawValue) · \(doc.added.formatted(date: .abbreviated, time: .omitted))")
                    .foregroundStyle(.secondary)
                if let origin = [doc.sender.map { "Người gửi · \($0)" }, doc.speaker.map { "Người nói · \($0)" },
                                 doc.recordedBy.map { "Người ghi · \($0)" },
                                 doc.receivedAt.map { "Ngày · \($0.formatted(date: .abbreviated, time: .shortened))" }]
                    .compactMap({ $0 }).nilIfEmpty {
                    Text(origin.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary)
                }
                if let tags = doc.tags, !tags.isEmpty {
                    Text(tags.joined(separator: " · ")).font(.caption).foregroundStyle(accent)
                }
                HStack {
                    Button("Sửa metadata", systemImage: "pencil") { editingDocument = doc }
                    if doc.inbox == true {
                        Button("Đánh dấu đã phân loại", systemImage: "checkmark") {
                            run { try updateDocument(doc.id) { $0.inbox = false } }
                        }
                    }
                    Menu("Thao tác") {
                        if doc.file != nil && !indexing.contains(doc.id) && personalLibrary == nil {
                            Button("Đọc lại nội dung") {
                                run {
                                    try updateDocument(doc.id) { $0.ocrStatus = "Đang chờ đọc nội dung" }
                                    startIndexing([doc])
                                }
                            }
                        }
                        if let file = doc.file {
                            Button("Mở tệp gốc") { _ = NSWorkspace.shared.open(folder.appendingPathComponent(file)) }
                        }
                        Button(doc.archived ? "Khôi phục" : "Chuyển vào lưu trữ") {
                            run { try toggleArchive(doc) }
                        }
                    }
                }
                ForEach(doc.sourceDocuments ?? [], id: \.self) { id in
                    if let source = library.documents.first(where: { $0.id == id }) {
                        Button(source.title, systemImage: "link") { showSource(source) }.buttonStyle(.link)
                    }
                }
                if let summary = doc.summary, !summary.isEmpty {
                    Text(summary).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                }
                if personalLibrary == nil {
                    SuggestionPanel(document: doc) { tags, kind, summary in
                        run {
                            try updateDocument(doc.id) { d in
                                d.tags = Array(NSOrderedSet(array: (d.tags ?? []) + tags)) as? [String]
                                if let kind { d.kind = kind }
                                d.summary = summary
                            }
                        }
                    }.id(doc.id)
                }
                if !doc.notes.isEmpty { Text(doc.notes).textSelection(.enabled).id(doc.notes) }
                if let file = doc.file {
                    let url = folder.appendingPathComponent(file)
                    FilePreview(url: url)
                }
                if let status = doc.ocrStatus { Text(status).font(.caption).foregroundStyle(.secondary) }
                if !doc.indexedText.isEmpty {
                    DisclosureGroup("Văn bản tìm kiếm") {
                        Text(doc.indexedText).textSelection(.enabled).id(doc.indexedText)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(14)
        }.frame(minWidth: 360)
    }

    private func updateDocument(_ id: UUID, mutate: (inout Document) -> Void) throws {
        try update { data in
            guard let index = data.documents.firstIndex(where: { $0.id == id }) else { return }
            mutate(&data.documents[index])
        }
    }

    private func toggleArchive(_ doc: Document) throws {
        if !doc.archived && library.changes.contains(where: { $0.source == doc.id && !$0.rejected }) {
            throw LibraryError.invalid("Tài liệu đang được dẫn nguồn trong sổ thay đổi.")
        }
        try updateDocument(doc.id) { $0.archived.toggle() }
    }

    private func documents(_ items: [Document], empty message: String) -> some View {
        Group {
            if items.isEmpty { empty(message, icon: "doc.text.magnifyingglass") }
            else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 12) {
                        ForEach(items) { doc in
                            VStack(alignment: .leading, spacing: 8) {
                                Button {
                                    selectedDocument = selectedDocument == doc.id ? nil : doc.id
                                } label: {
                                    HStack {
                                        Image(systemName: "doc.text").foregroundStyle(accent)
                                        Text(doc.title).font(.headline)
                                        Spacer()
                                        Text(doc.kind.rawValue).font(.caption).foregroundStyle(.secondary)
                                        Image(systemName: selectedDocument == doc.id ? "chevron.up" : "chevron.down")
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                                }.buttonStyle(.plain)
                                if selectedDocument == doc.id {
                                    Text(doc.added.formatted(date: .abbreviated, time: .omitted)).font(.caption).foregroundStyle(.secondary)
                                    if !doc.notes.isEmpty { Text(doc.notes).textSelection(.enabled) }
                                    if screen == .cleanup { ArchiveAdvicePanel(document: doc).id(doc.id) }
                                    HStack {
                                        if let file = doc.file {
                                            Button("Mở tệp gốc") {
                                                if !NSWorkspace.shared.open(folder.appendingPathComponent(file)) {
                                                    error = "Không mở được tệp gốc."
                                                }
                                            }
                                        }
                                        Button(doc.archived ? "Khôi phục" : "Chuyển vào lưu trữ") {
                                            run {
                                                try update { data in
                                                    guard let index = data.documents.firstIndex(where: { $0.id == doc.id }) else { return }
                                                    if !doc.archived && data.changes.contains(where: { $0.source == doc.id && !$0.rejected }) {
                                                        throw LibraryError.invalid("Tài liệu đang được dẫn nguồn trong sổ thay đổi.")
                                                    }
                                                    data.documents[index].archived.toggle()
                                                }
                                            }
                                        }
                                    }
                                }
                            }.padding(15).background(.background, in: RoundedRectangle(cornerRadius: 10))
                        }
                    }
                }
            }
        }
    }

    private var overview: some View {
        let pending = library.projectChanges.filter { !$0.approved && !$0.rejected }
        return ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                if library.projectDocuments.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("Đưa quyết định trong cuộc họp vào BRD").font(.title2.bold())
                        Text("Thêm biên bản, tạo đề xuất có dẫn nguồn và duyệt để phát hành BRD đầu tiên.")
                            .foregroundStyle(.secondary)
                        HStack {
                            Button("Thêm biên bản", systemImage: "plus") { addDocument = true }
                                .buttonStyle(.borderedProminent).tint(accent)
                            Button("Thử bằng dữ liệu mẫu", action: showSample).disabled(!indexing.isEmpty)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(20).background(.background, in: RoundedRectangle(cornerRadius: 12))
                } else {
                    HStack(spacing: 12) {
                        summaryCard("Yêu cầu có hiệu lực", value: String(library.current.count), icon: "checkmark.circle")
                        summaryCard("Đề xuất chờ duyệt", value: String(pending.count), icon: "clock")
                        Button {
                            selectedVersion = nil
                            screen = .brd
                        } label: {
                            summaryCard("BRD hiện hành", value: library.brd.last.map { "v\($0.id)" } ?? "—", icon: "doc.text")
                        }.buttonStyle(.plain)
                    }
                    if !pending.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            Text("Chờ quyết định").font(.title3.bold())
                            ForEach(pending.reversed()) { change in
                                decisionCard(change, controls: true)
                            }
                        }
                    }
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Yêu cầu đã chốt").font(.title3.bold())
                        if library.current.isEmpty {
                            Text("Yêu cầu sẽ xuất hiện ở đây sau lần duyệt đầu tiên.").foregroundStyle(.secondary)
                        }
                        ForEach(library.current.keys.sorted(), id: \.self) { code in
                            if let change = library.latestDecision(for: code), let project = library.active {
                                decisionCard(change, controls: false)
                                    .overlay(alignment: .bottomTrailing) {
                                        Menu("Mục · \(project.section(of: code))") {
                                            ForEach(project.sections, id: \.self) { section in
                                                Button(section) { run { try update { try $0.moveRequirement(code, to: section) } } }
                                            }
                                        }.fixedSize().padding(12)
                                    }
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func summaryCard(_ title: String, value: String, icon: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(title, systemImage: icon).font(.caption).foregroundStyle(.secondary)
            Text(value).font(.system(size: 29, weight: .semibold, design: .monospaced)).foregroundStyle(accent)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(15).background(.background, in: RoundedRectangle(cornerRadius: 10))
    }

    private func decisionCard(_ change: Change, controls: Bool) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Text(change.assigned ? change.requirement : "Chưa gán REQ · gợi ý \(change.suggested ?? "new")")
                    .font(.headline.monospaced())
                if let origin = change.origin, origin.hasPrefix("mcp") {
                    Text(origin).font(.caption.monospaced()).foregroundStyle(.secondary)
                }
                Spacer()
                if let version = change.approvedRevision {
                    Button("\(change.code) · BRD v\(version)") {
                        selectedVersion = version
                        screen = .brd
                    }.buttonStyle(.link)
                } else {
                    Text(change.code).font(.caption.monospaced()).foregroundStyle(.secondary)
                }
            }
            if controls, let previous = change.previous {
                Text("Hiện hành · \(previous)").foregroundStyle(.secondary)
            }
            Text(change.proposed).font(.body.weight(.semibold)).textSelection(.enabled).id(change.id)
            Text(change.reason).foregroundStyle(.secondary)
            if let source = library.documents.first(where: { $0.id == change.source }) {
                Button("\(source.title) · \(change.sourceNote)", systemImage: "link") { showSource(source) }
                    .buttonStyle(.link)
            }
            if let by = change.approvedBy {
                Text("Duyệt bởi \(by)\(change.approvedAt.map { " · \($0.formatted(date: .abbreviated, time: .shortened))" } ?? "")")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if controls { approvalControls(change) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(15).background(.background, in: RoundedRectangle(cornerRadius: 10))
    }

    @ViewBuilder
    private func approvalControls(_ change: Change) -> some View {
        if let project = library.projects?.first(where: { $0.id == (change.project ?? library.activeProject) }) {
            ApprovalControls(change: change, project: project, approve: { target, section, expected in
                try update { try $0.approve(change.id, target: target, section: section, expected: expected) }
            }, reject: {
                try update { $0.reject(change.id) }
            }).id("\(change.id)-\(project.requirements.count)")
        }
    }

    private func showSample() {
        run {
            let sample = try Library.sample()
            personalLibrary = library
            library = sample
            selectedVersion = nil
        }
    }

    private func showSource(_ document: Document) {
        query = ""
        kindFilter = nil
        tagFilter = nil
        showArchived = document.archived
        screen = .library
        selectedDocument = document.id
    }

    private var changes: some View {
        Group {
            if library.projectChanges.isEmpty { empty("Mỗi đề xuất dẫn về tài liệu gốc. Khi duyệt, app tự tạo một phiên bản BRD.", icon: "checklist") }
            else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 12) {
                        ForEach(library.projectChanges.reversed()) { change in
                            VStack(alignment: .leading, spacing: 8) {
                                HStack {
                                    Text("\(change.assigned ? change.requirement : "Chưa gán REQ · gợi ý \(change.suggested ?? "new")") · \(change.code)").font(.headline)
                                    Spacer()
                                    Text(change.approved ? "Đã duyệt" : change.rejected ? "Đã từ chối" : "Chờ duyệt")
                                        .font(.caption).foregroundStyle(change.approved ? accent : Color.secondary)
                                }
                                if let previous = change.previous { Text("Trước  \(previous)").foregroundStyle(.secondary) }
                                Text(change.proposed).textSelection(.enabled)
                                Text(change.reason).foregroundStyle(.secondary)
                                if let source = library.documents.first(where: { $0.id == change.source }) {
                                    Button("\(source.title) · \(change.sourceNote)", systemImage: "link") {
                                        showSource(source)
                                    }.buttonStyle(.link)
                                }
                                if let by = change.approvedBy {
                                    Text("Duyệt bởi \(by)").font(.caption).foregroundStyle(.secondary)
                                }
                                if !change.approved && !change.rejected { approvalControls(change) }
                            }.padding(15).background(.background, in: RoundedRectangle(cornerRadius: 10))
                        }
                    }
                }
            }
        }
    }

    private var revisions: some View {
        Group {
            if let latest = library.brd.last,
               let revision = library.brd.first(where: { $0.id == (selectedVersion ?? latest.id) }) {
                HStack {
                    Picker("Phiên bản", selection: Binding(get: { selectedVersion ?? latest.id }, set: { selectedVersion = $0 })) {
                        ForEach(library.brd.reversed()) { item in
                            Text(item.id == latest.id ? "v\(item.id) · Hiện hành" : "v\(item.id)").tag(item.id)
                        }
                    }.fixedSize()
                    Text(revision.date.formatted() + (revision.by.map { " · \($0)" } ?? "") + (revision.structural == true ? " · Đổi cấu trúc" : ""))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("Xuất Markdown", systemImage: "square.and.arrow.up") { export(revision) }
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        if revision.structural != true, let change = library.projectChanges.first(where: { $0.approvedRevision == revision.id }) {
                            VStack(alignment: .leading, spacing: 9) {
                                Text("Thay đổi trong bản này").font(.title3.bold())
                                if let previous = change.previous {
                                    Label(previous, systemImage: "minus.circle").foregroundStyle(.secondary)
                                }
                                Label(change.proposed, systemImage: "plus.circle").foregroundStyle(accent)
                                decisionCard(change, controls: false)
                            }
                        }
                        Divider()
                        Text("Toàn bộ BRD").font(.title3.bold())
                        Text(revision.markdown).textSelection(.enabled).id(revision.id)
                        .font(.system(.body, design: .monospaced))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(20).background(.background, in: RoundedRectangle(cornerRadius: 10))
                    }
                }
            } else { empty("BRD sẽ xuất hiện sau khi duyệt đề xuất đầu tiên.", icon: "doc.badge.clock") }
        }
    }

    private var onboarding: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let latest = library.brd.last {
                Button("Đọc BRD hiện hành · v\(latest.id)", systemImage: "doc.text") {
                    selectedVersion = nil
                    screen = .brd
                }.buttonStyle(.borderedProminent).tint(accent)
            }
            documents(library.onboarding, empty: "Tài liệu dẫn nguồn và tài liệu tham chiếu gần đây sẽ xuất hiện tại đây.")
        }
    }

    private func empty(_ message: String, icon: String) -> some View {
        VStack(spacing: 12) {
            Image(systemName: icon).font(.system(size: 29)).foregroundStyle(accent)
            Text(message).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func load() {
        guard !loaded else { return }
        loaded = true
        run {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            var data = try store.loadLibrary()
            if data.needsMigration {
                _ = try store.backupLegacy()
                data.migrate(reviewer: NSFullUserName())
                try JSONEncoder().encode(data).write(to: metadata, options: .atomic)
            }
            library = data
            ready = true
            startIndexing(library.documents.filter { $0.ocrStatus == "Đang chờ đọc nội dung" })
            importQueue()
        }
    }

    /// Nhập hàng chờ do MCP server ghi. Lưu library.json trước, chuyển mục sang processed sau.
    private func importQueue() {
        guard ready else { return }
        let batch = store.items(in: store.pending)
        guard personalLibrary == nil else {
            queueStatus = batch.items.isEmpty ? "" : "\(batch.items.count) mục đang chờ, thoát chế độ mẫu để nhập"
            return
        }
        var result = ImportResult()
        if !batch.items.isEmpty {
            run {
                try update { result = store.apply(batch.items, to: &$0) }
                store.markProcessed(result.done, items: batch.items)
                startIndexing(library.documents.filter { result.done.contains($0.id) && $0.ocrStatus == "Đang chờ đọc nội dung" })
            }
        }
        let waiting = batch.items.count - Set(result.done).count
        let parts = (waiting > 0 ? ["\(waiting) mục chờ nhập"] : [])
            + batch.broken.map { "ERR-ING-001 · Không đọc được mục \($0). Mục được giữ lại." } + result.failed
        queueStatus = parts.joined(separator: " · ")
    }

    private func update(_ mutate: (inout Library) throws -> Void) throws {
        var next = library
        try mutate(&next)
        if personalLibrary == nil {
            try JSONEncoder().encode(next).write(to: metadata, options: .atomic)
        }
        library = next
    }

    private func saveReview(_ draft: GrillDraft, createProposal: Bool) throws {
        try update { try $0.recordReview(draft, createProposal: createProposal) }
    }

    private func validateTitle(_ title: String) throws {
        guard !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw LibraryError.invalid("Nhập tên tài liệu.")
        }
    }

    private func importDocuments(_ urls: [URL]) throws {
        var imported: [Document] = []
        var failures: [String] = []
        for url in urls {
            do {
                imported.append(try storeDocument(title: url.deletingPathExtension().lastPathComponent,
                                                  kind: .reference, notes: "", tags: [], url: url))
            } catch {
                failures.append("\(url.lastPathComponent) · \(error.localizedDescription)")
            }
        }
        if !imported.isEmpty {
            screen = .inbox
            query = ""
            kindFilter = nil
            tagFilter = nil
            selectedDocument = imported.last?.id
            startIndexing(imported)
        }
        if !failures.isEmpty { throw LibraryError.invalid(failures.joined(separator: "\n")) }
    }

    private func saveDocument(title: String, kind: Kind, notes: String, tags: [String], url: URL?, verbal: Verbal?) throws {
        let doc = try storeDocument(title: title, kind: kind, notes: notes, tags: tags, url: url, verbal: verbal)
        selectedDocument = doc.id
        startIndexing([doc])
    }

    private func storeDocument(title: String, kind: Kind, notes: String, tags: [String], url: URL?,
                               verbal: Verbal? = nil) throws -> Document {
        try validateTitle(title)
        var doc = Document(title: title, kind: kind, notes: notes, tags: tags, inbox: true, project: library.activeProject)
        verbal?.apply(to: &doc)
        var copied: URL?
        do {
            if let url {
                let access = url.startAccessingSecurityScopedResource()
                defer { if access { url.stopAccessingSecurityScopedResource() } }
                guard try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
                    throw LibraryError.invalid("Chọn tệp thường để nhập vào thư viện.")
                }
                let filename = doc.id.uuidString + "." + url.pathExtension
                let directory = folder.appendingPathComponent("Files", isDirectory: true)
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
                let destination = directory.appendingPathComponent(filename)
                try FileManager.default.copyItem(at: url, to: destination)
                copied = destination
                doc.file = "Files/\(filename)"
                doc.ocrStatus = "Đang chờ đọc nội dung"
            }
            try update { $0.documents.append(doc) }
            return doc
        } catch {
            if let copied { try? FileManager.default.removeItem(at: copied) }
            throw error
        }
    }

    private func startIndexing(_ documents: [Document]) {
        for doc in documents {
            guard let file = doc.file, indexing.insert(doc.id).inserted else { continue }
            let url = folder.appendingPathComponent(file)
            let job = Task.detached(priority: .utility) { TextIndex.read(url) }
            Task {
                let result = await job.value
                finishIndexing(doc.id, result: result)
            }
            Task {
                try? await Task.sleep(for: .seconds(45))
                guard indexing.contains(doc.id) else { return }
                job.cancel()
                finishIndexing(doc.id, result: TextIndex(text: "", status: "Quá thời gian đọc nội dung"))
            }
        }
    }

    private func finishIndexing(_ id: UUID, result: TextIndex) {
        guard indexing.remove(id) != nil else { return }
        run {
            try updateDocument(id) {
                $0.indexedText = result.text
                $0.ocrStatus = result.status
            }
        }
    }

    private func export(_ revision: Revision) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "BRD-\(library.active?.name ?? "Project")-v\(revision.id).md"
        if panel.runModal() == .OK, let url = panel.url {
            run { try revision.markdown.write(to: url, atomically: true, encoding: .utf8) }
        }
    }

    private func run(_ action: () throws -> Void) {
        do { try action() } catch { self.error = error.localizedDescription }
    }
}

struct DocumentForm: View {
    @Environment(\.dismiss) private var dismiss
    @State private var title: String = ""
    @State private var kind: Kind = Kind.minutes
    @State private var notes: String = ""
    @State private var file: URL?
    @State private var choosing: Bool = false
    @State private var error: String?
    @State private var tags: String
    @State private var speaker: String
    @State private var recordedBy: String
    @State private var spokenAt: Date
    let document: Document?
    let save: (String, Kind, String, [String], URL?, Verbal?) throws -> Void

    init(document: Document? = nil, save: @escaping (String, Kind, String, [String], URL?, Verbal?) throws -> Void) {
        self.document = document
        self.save = save
        _speaker = State(initialValue: document?.speaker ?? "")
        _recordedBy = State(initialValue: document?.recordedBy ?? NSFullUserName())
        _spokenAt = State(initialValue: document?.receivedAt ?? Date())
        _title = State(initialValue: document?.title ?? "")
        _kind = State(initialValue: document?.kind ?? .minutes)
        _notes = State(initialValue: document?.notes ?? "")
        _tags = State(initialValue: document?.tags?.joined(separator: ", ") ?? "")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(document == nil ? "Tạo ghi chú" : "Sửa metadata").font(.title2.bold())
            TextField("Tên tài liệu", text: $title)
            Picker("Loại tài liệu", selection: $kind) {
                ForEach(Kind.allCases) { Text($0.rawValue).tag($0) }
            }
            if kind == .verbal {
                TextField("Người nói", text: $speaker)
                TextField("Người ghi", text: $recordedBy)
                DatePicker("Thời điểm nói", selection: $spokenAt)
            }
            Text("Ghi chú hoặc nội dung").font(.caption).foregroundStyle(.secondary)
            TextEditor(text: $notes).frame(height: 105).border(.quaternary)
            TextField("Tag, phân cách bằng dấu phẩy", text: $tags)
            if document == nil {
                Button(file?.lastPathComponent ?? "Đính kèm tệp", systemImage: "paperclip") { choosing = true }
            }
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Huỷ") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Lưu tài liệu") {
                    do {
                        var seen = Set<String>()
                        let labels = tags.split(separator: ",").map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                            .filter { !$0.isEmpty && seen.insert($0.lowercased()).inserted }
                        if kind == .verbal && speaker.trimmingCharacters(in: .whitespaces).isEmpty {
                            throw LibraryError.invalid("Nhập người nói cho ghi nhận lời nói.")
                        }
                        try save(title, kind, notes, labels, file,
                                 kind == .verbal ? Verbal(speaker: speaker, recordedBy: recordedBy, date: spokenAt) : nil)
                        dismiss()
                    }
                    catch { self.error = error.localizedDescription }
                }.buttonStyle(.borderedProminent).tint(accent)
            }
        }
        .padding(23).frame(width: 470)
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.item]) { result in
            do {
                file = try result.get()
                if title.isEmpty { title = file?.deletingPathExtension().lastPathComponent ?? "" }
            } catch { self.error = error.localizedDescription }
        }
    }
}

struct ChangeForm: View {
    @Environment(\.dismiss) private var dismiss
    @State private var code: String = ""
    @State private var content: String = ""
    @State private var reason: String = ""
    @State private var source: UUID?
    @State private var note: String = ""
    @State private var error: String?
    let documents: [Document]
    let save: (String, String, String, UUID?, String) throws -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Tạo đề xuất thay đổi").font(.title2.bold())
            TextField("Mã yêu cầu, ví dụ REQ-001", text: $code)
            Text("Nội dung yêu cầu sau khi thay đổi").font(.caption).foregroundStyle(.secondary)
            TextEditor(text: $content).frame(height: 105).border(.quaternary)
            TextField("Lý do thay đổi", text: $reason)
            Picker("Tài liệu nguồn", selection: $source) {
                Text("Chọn tài liệu").tag(UUID?.none)
                ForEach(documents) { Text($0.title).tag(Optional($0.id)) }
            }
            TextField("Vị trí hoặc đoạn trích, ví dụ trang 2, mục Hoàn tiền", text: $note)
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Huỷ") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Lưu đề xuất") {
                    do { try save(code, content, reason, source, note); dismiss() }
                    catch { self.error = error.localizedDescription }
                }.buttonStyle(.borderedProminent).tint(accent)
            }
        }.padding(23).frame(width: 490)
    }
}

struct Verbal {
    var speaker: String
    var recordedBy: String
    var date: Date

    func apply(to doc: inout Document) {
        doc.speaker = speaker.trimmingCharacters(in: .whitespaces)
        doc.recordedBy = recordedBy.trimmingCharacters(in: .whitespaces)
        doc.receivedAt = date // receivedAt dùng chung cho ngày nhận email và thời điểm nói
    }
}

extension Array {
    var nilIfEmpty: Self? { isEmpty ? nil : self }
}

/// PO xác nhận REQ đích và mục BRD rồi duyệt (US-CR-02).
struct ApprovalControls: View {
    let change: Change
    let project: Project
    let approve: (String?, String?, String?) throws -> Void
    let reject: () throws -> Void
    @State private var target: String
    @State private var section: String
    @State private var shown: String?
    @State private var error: String?

    init(change: Change, project: Project, approve: @escaping (String?, String?, String?) throws -> Void,
         reject: @escaping () throws -> Void) {
        self.change = change
        self.project = project
        self.approve = approve
        self.reject = reject
        let suggested = change.suggested.flatMap { project.requirements[$0] != nil ? $0 : nil } ?? ""
        let code = change.assigned ? change.requirement : suggested
        _target = State(initialValue: suggested)
        _section = State(initialValue: project.requirements[code] != nil ? project.section(of: code) : (project.sections.first ?? ""))
        _shown = State(initialValue: project.requirements[suggested])
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !change.assigned {
                Picker("REQ đích", selection: $target) {
                    Text("Tạo REQ mới").tag("")
                    ForEach(project.requirements.keys.sorted(), id: \.self) { Text($0).tag($0) }
                }
                .fixedSize()
                .onChange(of: target) { _, code in
                    shown = project.requirements[code]
                    if project.requirements[code] != nil { section = project.section(of: code) }
                    error = nil
                }
                if !target.isEmpty {
                    Text("Hiện hành · \(shown ?? "")").foregroundStyle(.secondary).textSelection(.enabled)
                } else {
                    Text("App cấp mã REQ-\(String(format: "%03d", project.nextNumber)) khi duyệt.").font(.caption).foregroundStyle(.secondary)
                }
            }
            Picker("Mục BRD", selection: $section) {
                ForEach(project.sections, id: \.self) { Text($0).tag($0) }
            }.fixedSize()
            HStack {
                Button("Duyệt và phát hành BRD") {
                    do {
                        try approve(change.assigned ? nil : target, section, change.assigned ? nil : shown)
                    } catch {
                        self.error = error.localizedDescription
                        if !target.isEmpty { shown = project.requirements[target] }
                    }
                }.buttonStyle(.borderedProminent).tint(accent)
                Button("Từ chối") {
                    do { try reject() } catch { self.error = error.localizedDescription }
                }
            }
            if let error { Text(error).foregroundStyle(.red) }
        }
    }
}

/// Hộp nhập một dòng hoặc nhiều dòng dùng cho Project và mục BRD.
struct TextPrompt: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let label: String
    @State var text: String
    let multiline: Bool
    let save: (String) throws -> Void
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title).font(.title2.bold())
            if multiline {
                Text(label).font(.caption).foregroundStyle(.secondary)
                TextEditor(text: $text).frame(height: 150).border(.quaternary)
            } else {
                TextField(label, text: $text)
            }
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Huỷ") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Lưu") {
                    do { try save(text); dismiss() } catch { self.error = error.localizedDescription }
                }.buttonStyle(.borderedProminent).tint(accent)
            }
        }.padding(23).frame(width: 430)
    }
}
