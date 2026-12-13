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
    @State private var page: TodoPage?
    @State private var problem: String?
    @State private var reading = false
    @State private var revision = 0
    @State private var editing: TodoEdit?
    @State private var saving: Set<String> = []

    private struct Selection: Equatable {
        let project: String
        let done: Bool
        let macs: [String]
    }

    private var selection: Selection {
        Selection(project: project, done: done, macs: store.devices.map {
            "\($0.key) \($0.online) \($0.linkedBack) \($0.loading) \($0.remoteControl)"
        })
    }

    var body: some View {
        List {
            header(page?.projects ?? store.projects)
            HStack(spacing: 16) {
                Picker("Todos", selection: $done) {
                    Text("Open").tag(false)
                    Text("Done").tag(true)
                }
                .pickerStyle(.segmented)
                if let page, let mac = page.macs.first(where: \.writable) {
                    Button {
                        editing = TodoEdit(mac: mac, macs: page.macs.filter(\.writable))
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
            if let page {
                ForEach(page.problems.indices, id: \.self) { i in warning(page.problems[i]) }
                if !page.macs.isEmpty && !page.macs.contains(where: \.writable) {
                    Text("Turn on remote control in Codealong’s Settings › Devices on your Mac to add or edit todos.")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .listRowSeparator(.hidden)
                }
                if page.groups.isEmpty && !page.macs.isEmpty && !reading {
                    ContentUnavailableView(done ? "No completed todos" : "No open todos", systemImage: "checklist",
                                           description: project.isEmpty ? nil : Text("Try another project or choose All."))
                        .listRowSeparator(.hidden)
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
            }
            if page == nil && reading {
                ProgressView("Reading todos…").frame(maxWidth: .infinity).listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .contentMargins(.top, 4, for: .scrollContent)
        .scrollDismissesKeyboard(.immediately)
        .task(id: selection) {
            page = nil
            await read()
        }
        .onChange(of: phase) { _, now in
            if now == .active { Task { await read() } }
        }
        .refreshable { await read() }
        .sheet(item: $editing) { edit in
            TodoEditor(edit: edit) {
                editing = nil
                if edit.row == nil && done {
                    done = false
                } else {
                    Task { await read() }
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

    private func read() async {
        revision += 1
        let request = revision
        reading = true
        problem = nil
        defer { if revision == request { reading = false } }
        do {
            let answer = try await store.todoPage(project: project, done: done)
            guard revision == request, !Task.isCancelled else { return }
            page = answer
        } catch {
            if revision == request && !Task.isCancelled { problem = words(error) }
        }
    }

    private func todo(_ row: TodoRow, on mac: TodoMac) -> some View {
        Button {
            editing = TodoEdit(mac: mac, macs: [mac], row: row)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: done ? "checkmark.circle.fill" : row.status == .inProgress ? "circle.lefthalf.filled" : "circle")
                    .foregroundStyle(done ? Color.green : .secondary)
                VStack(alignment: .leading, spacing: 4) {
                    Text(row.title.isEmpty ? "Untitled" : row.title)
                        .font(.body.weight(.medium))
                        .lineLimit(2)
                    if let detail = row.note ?? (row.description.isEmpty ? nil : row.description) {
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
            await read()
        }
    }
}

private extension TodoRow {
    var draft: TodoDraft {
        TodoDraft(id: id, title: title, description: description, project: macProject, status: status)
    }
}

/// Keep the original version and Mac even if the list changes while the sheet is up.
private struct TodoEdit: Identifiable {
    let id = UUID()
    let mac: TodoMac
    let macs: [TodoMac]
    var row: TodoRow?
}

private struct TodoEditor: View {
    let edit: TodoEdit
    let saved: () -> Void
    let open: (String) -> Void
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var device: String
    @State private var draft: TodoDraft
    @State private var saving = false
    @State private var problem: String?
    @FocusState private var focused: Bool

    init(edit: TodoEdit, saved: @escaping () -> Void, open: @escaping (String) -> Void) {
        self.edit = edit
        self.saved = saved
        self.open = open
        _device = State(initialValue: edit.mac.key)
        _draft = State(initialValue: edit.row?.draft ?? TodoDraft(id: "t-" + edit.id.uuidString.lowercased(), title: "", description: "", project: edit.mac.selected, status: .todo))
    }

    private var mac: TodoMac { edit.macs.first { $0.key == device } ?? edit.mac }
    private var writable: Bool {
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
                    if edit.macs.count > 1 {
                        Picker("Mac", selection: $device) {
                            ForEach(edit.macs, id: \.key) { Text($0.name).tag($0.key) }
                        }
                        .onChange(of: device) { _, _ in draft.project = mac.selected }
                    } else {
                        LabeledContent("Mac", value: mac.name)
                    }
                    Picker("Project", selection: $draft.project) {
                        Text("No project").tag("")
                        if !draft.project.isEmpty && !mac.projects.contains(draft.project) {
                            Text(draft.project).tag(draft.project)
                        }
                        ForEach(mac.projects, id: \.self) { Text($0).tag($0) }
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
                if let row = edit.row, !row.sessions.isEmpty {
                    Section("Linked sessions") {
                        ForEach(store.rows(row.sessions), id: \.key) { session in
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
