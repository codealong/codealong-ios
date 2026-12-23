import SwiftUI

/// What's shared, what to say with it, and where it goes: a new session, or one you have.
struct ShareView: View {
    let items: [NSExtensionItem]
    /// It was sent, or cancelled.
    let done: (Bool) -> Void
    @State private var model = ShareModel()
    @FocusState private var writing: Bool
    @State private var ending = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("What should it do with this?", text: $model.said, axis: .vertical)
                        .lineLimit(2...6)
                        .focused($writing)
                    shared
                }
                if case .failed(let why) = model.stage {
                    Section { Label(why, systemImage: "exclamationmark.triangle.fill").foregroundStyle(.orange) }
                }
                Section { newSession }
                Section("Or send to a session") {
                    if model.rows.count > 6 || !model.search.isEmpty {
                        TextField("Search", text: $model.search)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                    }
                    ForEach(model.rows, id: \.key) { sessionRow($0) }
                }
            }
            .disabled(busy)
            .navigationTitle("Codealong")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { end(sent: false) } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(model.goes == .new ? "Start" : "Send") {
                        writing = false
                        Task { await model.send() }
                    }
                    .disabled(!model.canSend || busy)
                }
            }
            .overlay { progress }
        }
        .task {
            await model.open(items)
            writing = true
        }
        .onChange(of: model.stage) { _, stage in
            guard case .sent = stage else { return }
            Task {
                try? await Task.sleep(for: .seconds(1.1))
                end(sent: true)
            }
        }
        .onDisappear { Task { await model.close() } }
        .sensoryFeedback(.success, trigger: sent) { _, now in now }
    }

    private func end(sent: Bool) {
        guard !ending else { return }
        ending = true
        Task {
            await model.close()
            done(sent)
        }
    }

    private var busy: Bool {
        switch model.stage {
        case .sending, .sent: true
        default: false
        }
    }

    private var sent: Bool { if case .sent = model.stage { true } else { false } }

    @ViewBuilder
    private var shared: some View {
        if !model.images.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(model.images.indices, id: \.self) { i in
                        Image(uiImage: model.images[i].thumb)
                            .resizable()
                            .scaledToFill()
                            .frame(width: 84, height: 84)
                            .clipShape(.rect(cornerRadius: 10))
                    }
                }
            }
            .scrollIndicators(.hidden)
            .accessibilityLabel(model.images.count == 1 ? "An image" : "\(model.images.count) images")
        }
        if !model.words.isEmpty {
            Text(model.words).font(.subheadline).foregroundStyle(.secondary).lineLimit(4)
        }
    }

    private var newSession: some View {
        Group {
            pick(.new) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Start a session").font(.body.weight(.medium))
                    Text(startSays).font(.footnote).foregroundStyle(.secondary)
                }
            }
            if model.goes == .new {
                Picker("Project", selection: $model.project) {
                    Text("Any").tag("")
                    ForEach(model.projects, id: \.self) { Text($0 == "Elsewhere" ? "No project" : $0).tag($0) }
                }
                if model.devices.count > 1 {
                    Picker("Mac", selection: $model.device) {
                        ForEach(model.devices, id: \.key) { Text($0.name).tag($0.key) }
                    }
                }
            }
        }
    }

    /// Where a start goes, once its Mac has said.
    private var startSays: String {
        guard let worktree = model.worktree else { return model.macName(model.device) }
        let place = worktree.chat ? "A folder of its own" : worktree.name
        return [place, model.account?.name, model.macName(model.device)].compactMap { $0 }.joined(separator: " · ")
    }

    private func sessionRow(_ row: SessionRow) -> some View {
        pick(.session(row.key)) {
            HStack(spacing: 8) {
                if let picture = row.emblem?.picture.flatMap({ GlancePictures.image(($0 as NSString).lastPathComponent) }) {
                    Image(uiImage: picture).resizable().interpolation(.high).scaledToFit().frame(width: 20, height: 20)
                } else if let emoji = row.emblem?.emoji {
                    Text(emoji)
                }
                VStack(alignment: .leading, spacing: 1) {
                    Text(row.title).lineLimit(1)
                    Text(row.placeAcross).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
    }

    private func pick(_ goes: ShareModel.Goes, @ViewBuilder label: () -> some View) -> some View {
        Button {
            withAnimation(.snappy) { model.goes = goes }
        } label: {
            HStack {
                label()
                Spacer(minLength: 8)
                if model.goes == goes { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(model.goes == goes ? .isSelected : [])
    }

    @ViewBuilder
    private var progress: some View {
        switch model.stage {
        case .sending(let what): card { ProgressView(); Text(what) }
        case .sent(let what): card { Image(systemName: "checkmark.circle.fill").font(.largeTitle).foregroundStyle(.green); Text(what) }
        default: EmptyView()
        }
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(spacing: 12) { content() }
            .font(.subheadline.weight(.medium))
            .multilineTextAlignment(.center)
            .padding(24)
            .frame(maxWidth: 260)
            .glassEffect(.regular, in: .rect(cornerRadius: 24))
    }
}
