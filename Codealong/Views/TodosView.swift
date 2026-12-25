import SwiftUI

/// Todos are read on demand. A slow answer to a previous selection, or one sent before
/// a save, mustn't replace the new list.
struct TodosView<Header: View>: View {
    let project: String
    let open: (String) -> Void
    @ViewBuilder let header: ([String]) -> Header
    @Environment(Store.self) private var store
    @Environment(\.scenePhase) private var phase
    @State private var done = false
    @State private var answers: [Bool: [String: TodoAnswer]] = [:]
    @State private var page = TodoPage(macs: [], newOn: nil, problems: [], projects: [], groups: [])
    @State private var pills: [String]?
    @State private var pending: [String: UUID] = [:]
    @State private var problem: String?
    @State private var editing: TodoEdit?
    @State private var refreshAfterEdit: Set<String> = []
    @State private var saving: Set<String> = []

    private struct Selection: Equatable {
        let done: Bool
        let macs: [String]
    }

    /// Don't copy every description across the bridge when unrelated sessions change.
    private struct PageInputs: Equatable {
        let project: String
        let projectVersion: UInt64
        let selection: Selection
        let answers: [String: ObjectIdentifier]
    }

    private var selection: Selection {
        Selection(done: done, macs: store.devices.map {
            "\($0.key) \($0.online) \($0.linkedBack) \($0.loading) \($0.remoteControl) \($0.name)"
        })
    }

    var body: some View {
        let current = answers[done] ?? [:]
        let inputs = PageInputs(project: project, projectVersion: store.todoProjectVersion, selection: selection, answers: current.mapValues(ObjectIdentifier.init))
        let connected = store.devices.filter { $0.online && $0.linkedBack }
        List {
            header(pills ?? store.projects)
            HStack(spacing: 16) {
                Picker("Todos", selection: $done) {
                    Text("Open").tag(false)
                    Text("Done").tag(true)
                }
                .pickerStyle(.segmented)
                if !pending.isEmpty && !page.groups.isEmpty {
                    ProgressView().controlSize(.small).accessibilityLabel("Reading todos")
                }
                if let mac = page.macs.first(where: { $0.key == page.newOn }) {
                    Button {
                        editing = TodoEdit(mac: mac)
                    } label: {
                        Label("New todo", systemImage: "plus")
                            .labelStyle(.titleAndIcon)
                            .font(.subheadline.weight(.medium))
                            .frame(minHeight: 44)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.borderless)
                }
            }
            .listRowSeparator(.hidden)
            if let problem { warning(problem) }
            ForEach(page.problems.indices, id: \.self) { i in warning(page.problems[i]) }
            if !page.macs.isEmpty && pending.isEmpty {
                if !connected.isEmpty && !connected.contains(where: \.remoteControl) {
                    Text("Turn on remote control in Codealong’s Settings › Devices on your Mac to add or edit todos.")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .listRowSeparator(.hidden)
                }
                if page.groups.isEmpty {
                    ContentUnavailableView(done ? "No completed todos" : "No open todos", systemImage: "checklist",
                                           description: project.isEmpty ? nil : Text("Try another project or choose All."))
                        .listRowSeparator(.hidden)
                }
            }
            ForEach(page.groups, id: \.title) { group in
                Section {
                    ForEach(group.rows, id: \.key) { row in
                        if let mac = page.macs.first(where: { $0.key == row.device }) {
                            todo(row, on: mac)
                        }
                    }
                } header: {
                    GroupHeading(title: group.title, count: group.rows.count)
                }
            }
            if !pending.isEmpty && page.groups.isEmpty {
                ProgressView("Reading todos…").frame(maxWidth: .infinity).listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .contentMargins(.top, 4, for: .scrollContent)
        .scrollDismissesKeyboard(.immediately)
        .onChange(of: inputs, initial: true) { _, _ in
            page = store.todoPage(answers: current, project: project, done: done)
            if !page.macs.isEmpty { pills = page.projects }
        }
        .task(id: selection) { await read() }
        .onChange(of: phase) { _, now in
            if now == .active { Task { await read() } }
        }
        .refreshable { await read() }
        .sheet(item: $editing, onDismiss: {
            // A timed-out save may have taken effect, or another editor may have
            // changed the todo. Read that Mac even if the user cancelled after an error.
            if !refreshAfterEdit.isEmpty {
                let keys = refreshAfterEdit
                refreshAfterEdit.removeAll()
                Task { await read(on: keys) }
            }
        }) { edit in
            TodoEditor(edit: edit, macs: page.macs, attempted: { refreshAfterEdit.insert($0) }) {
                editing = nil
                if edit.row == nil && done {
                    refreshAfterEdit.removeAll()
                    done = false
                }
            } open: { key in
                editing = nil
                open(key)
            }
        }
    }

    private func warning(_ message: String) -> some View {
        Label(message, systemImage: "exclamationmark.triangle")
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .listRowSeparator(.hidden)
    }

    private func read(on devices: Set<String>? = nil) async {
        let linked = store.devices.filter(\.linkedBack)
        let keys = linked.filter { $0.online && (devices?.contains($0.key) ?? true) }.map(\.key)
        let request = UUID()
        let tab = done
        if devices == nil {
            let keep = Set(linked.map(\.key))
            answers = answers.mapValues { $0.filter { keep.contains($0.key) } }
            pending.removeAll()
        }
        for key in keys { pending[key] = request }
        problem = nil
        defer { pending = pending.filter { $0.value != request } }
        do {
            try await store.readTodos(devices: keys, done: tab, previous: answers[tab] ?? [:]) { key, answer in
                guard pending[key] == request else { return }
                answers[tab, default: [:]][key] = answer
                pending[key] = nil
            }
        } catch {
            if !Task.isCancelled { problem = words(error) }
        }
    }

    private func todo(_ row: TodoRow, on mac: TodoMac) -> some View {
        Button {
            editing = TodoEdit(mac: mac, row: row)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: done ? "checkmark.circle.fill" : row.status == .inProgress ? "circle.lefthalf.filled" : "circle")
                    .foregroundStyle(done ? Color.green : .secondary)
                VStack(alignment: .leading, spacing: 4) {
                    Text(row.title.isEmpty ? "Untitled" : row.title)
                        .font(.body.weight(.medium))
                        .lineLimit(2)
                    if let detail = row.note ?? (row.line.isEmpty ? nil : row.line) {
                        Text(verbatim: detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                    }
                    let info = [store.devices.count > 1 ? Names.short(row.deviceName) : nil,
                                project.isEmpty && row.project != "Elsewhere" ? row.project : nil,
                                row.due.map { "Due \($0)" }].compactMap { $0 }.joined(separator: " · ")
                    if !info.isEmpty || !row.labels.isEmpty {
                        withLabels(Text(verbatim: info), row.labels)
                            .font(.caption).foregroundStyle(.secondary).lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
                if saving.contains(row.key) { ProgressView() }
            }
            .padding(.vertical, 3)
            .contentShape(.rect)
        }
        .tint(.primary)
        .disabled(saving.contains(row.key))
        .swipeActions {
            if mac.writable {
                Button(done ? "Reopen" : "Mark done", systemImage: done ? "arrow.uturn.backward" : "checkmark") {
                    changeStatus(row)
                }
                .tint(done ? .blue : .green)
            }
        }
    }

    private func changeStatus(_ row: TodoRow) {
        guard saving.insert(row.key).inserted else { return }
        var draft = row.draft
        draft.status = done ? .todo : .done
        Task {
            defer { saving.remove(row.key) }
            do {
                try await store.saveTodo(device: row.device, draft: draft, original: row)
            } catch { store.notice = words(error) }
            await read(on: [row.device])
        }
    }
}

private extension TodoRow {
    var draft: TodoDraft {
        TodoDraft(id: id, title: title, description: description, project: macProject, status: status)
    }
}

/// A todo that's due, opened from Queue. A Mac's feed says only that it's due, so it's read there
/// first, as the Todos page has it.
struct DueTodoSheet: View {
    /// What a todo's key in Queue starts with.
    static let prefix = "todo:"

    let due: DueRow
    let open: (String) -> Void
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var page: TodoPage?
    @State private var problem: String?

    var body: some View {
        if let page, let row = page.groups.flatMap(\.rows).first(where: { $0.id == due.id }), let mac = page.macs.first(where: { $0.key == row.device }) {
            TodoEditor(edit: TodoEdit(mac: mac, row: row), macs: page.macs, attempted: { _ in }) { dismiss() } open: { key in
                dismiss()
                open(key)
            }
        } else {
            NavigationStack {
                Group {
                    if let page {
                        ContentUnavailableView(due.title, systemImage: "checklist", description: Text(problem ?? page.problems.first ?? "It’s done, or gone from \(due.deviceName)."))
                    } else if let problem {
                        ContentUnavailableView(due.title, systemImage: "checklist", description: Text(problem))
                    } else {
                        ProgressView("Reading it…")
                    }
                }
                .navigationTitle("Todo")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            }
            // Again once its Mac is there: a widget can open it before it is.
            .task(id: store.devices.first { $0.key == due.device }?.online) { await read() }
        }
    }

    private func read() async {
        if let page, page.problems.isEmpty { return }
        var answers: [String: TodoAnswer] = [:]
        do {
            try await store.readTodos(devices: [due.device], done: false, previous: [:]) { answers[$0] = $1 }
        } catch { problem = words(error) }
        guard !Task.isCancelled else { return }
        page = store.todoPage(answers: answers, project: "", done: false)
    }
}

/// Keep the original version and Mac even if the list changes while the sheet is up.
private struct TodoEdit: Identifiable {
    let id = UUID()
    let mac: TodoMac
    var row: TodoRow?
}

private struct TodoEditor: View {
    let edit: TodoEdit
    let macs: [TodoMac]
    let attempted: (String) -> Void
    let saved: () -> Void
    let open: (String) -> Void
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var mac: TodoMac
    @State private var draft: TodoDraft
    @State private var saving = false
    @State private var problem: String?
    @FocusState private var focused: Bool

    init(edit: TodoEdit, macs: [TodoMac], attempted: @escaping (String) -> Void, saved: @escaping () -> Void, open: @escaping (String) -> Void) {
        self.edit = edit
        self.macs = macs
        self.attempted = attempted
        self.saved = saved
        self.open = open
        _mac = State(initialValue: edit.mac)
        _draft = State(initialValue: edit.row?.draft ?? TodoDraft(id: "t-" + edit.id.uuidString.lowercased(), title: "", description: "", project: edit.mac.selected, status: .todo))
    }

    private var device: String { mac.key }
    private var projects: [String] { macs.first { $0.key == device }?.projects ?? mac.projects }
    private var choices: [TodoMac] {
        guard edit.row == nil else { return [mac] }
        let options = macs.filter(\.writable)
        return options.contains { $0.key == device } ? options : options + [mac]
    }
    private var writable: Bool {
        // A refresh can time out mid-edit. The Mac checks the draft's version on save.
        store.devices.contains { $0.key == device && $0.online && $0.linkedBack && $0.remoteControl }
    }
    private var changed: Bool {
        if let row = edit.row { return draft != row.draft }
        return !draft.title.isEmpty || !draft.description.isEmpty
    }

    var body: some View {
        NavigationStack {
            Form {
                if let problem {
                    Text(problem).foregroundStyle(.orange)
                }
                if !writable {
                    Text("Connect to \(mac.name) with remote control on to make changes.")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                Section {
                    TextField("Title", text: $draft.title, axis: .vertical)
                        .font(.headline).focused($focused)
                    TextField("Description", text: $draft.description, axis: .vertical)
                        .lineLimit(3...)
                }
                .disabled(!writable)
                Section {
                    if choices.count > 1 {
                        Picker("Mac", selection: Binding(get: { device }, set: { key in
                            if let next = choices.first(where: { $0.key == key }) {
                                mac = next
                                draft.project = next.selected
                            }
                        })) {
                            ForEach(choices, id: \.key) { Text($0.name).tag($0.key) }
                        }
                    } else {
                        LabeledContent("Mac", value: mac.name)
                    }
                    Picker("Project", selection: $draft.project) {
                        Text("No project").tag("")
                        if !draft.project.isEmpty && !projects.contains(draft.project) {
                            Text(draft.project).tag(draft.project)
                        }
                        ForEach(projects, id: \.self) { Text($0).tag($0) }
                    }
                    .disabled(!writable)
                    if let row = edit.row {
                        Picker("Status", selection: $draft.status) {
                            Text("To do").tag(TodoStatus.todo)
                            Text("In progress").tag(TodoStatus.inProgress)
                            Text("Done").tag(TodoStatus.done)
                        }
                        .disabled(!writable)
                        if let due = row.due { LabeledContent("Due", value: due) }
                        if !row.labels.isEmpty { labelsText(row.labels) }
                        if let note = row.note { Text(note) }
                        if !row.blockedBy.isEmpty { Text("Waiting on \(row.blockedBy.formatted())") }
                    }
                }
                let sessions = store.rows(edit.row?.sessions ?? [])
                if !sessions.isEmpty {
                    Section("Linked sessions") {
                        ForEach(sessions, id: \.key) { session in
                            Button { open(session.key) } label: {
                                QuickSessionRow(row: session, showDevice: false, compact: true)
                            }
                            .tint(.primary)
                            .disabled(changed)
                        }
                    }
                }
            }
            .disabled(saving)
            .navigationTitle(edit.row == nil ? "New todo" : "Todo")
            .navigationBarTitleDisplayMode(.inline)
            .interactiveDismissDisabled(saving || changed)
            .onChange(of: saving || changed, initial: true) { _, now in store.writingTodo = now }
            .onDisappear { store.writingTodo = false }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(writable || changed ? "Cancel" : "Close") { dismiss() }.disabled(saving)
                }
                if writable {
                    ToolbarItem(placement: .confirmationAction) {
                        if saving { ProgressView() } else {
                            Button("Save") { save() }
                                .disabled(!changed || draft.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        }
                    }
                }
            }
            .onAppear { focused = edit.row == nil }
        }
    }

    private func save() {
        guard !saving else { return }
        attempted(device)
        saving = true
        problem = nil
        Task {
            defer { saving = false }
            do {
                try await store.saveTodo(device: device, draft: draft, original: edit.row)
                saved()
            } catch { problem = words(error) }
        }
    }
}
