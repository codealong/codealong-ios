import SwiftUI

/// The bottom of the quick search: a glass capsule over the list that starts a new session with
/// what's typed, or with nothing typed puts the cursor in the box for it. Under its title is where
/// the session starts, and its menu changes that (the Mac, the repo and the worktree in it, the
/// account, model and place), as the chips under the Mac's panel do; small, so the list keeps the screen. Over it are
/// the Mac's suggestions for what's typed (send it to a session, open one, or start it elsewhere),
/// which the Mac's panel lists first: here they ride above the keyboard with the capsule, where
/// the keyboard can't cover them, and scroll among themselves when the list leaves too little room
/// for them all. The list reads the Mac's choices into the composer.
struct StartBar: View {
    @Binding var composer: Composer
    let project: String
    let prompt: String
    /// Where what's typed goes, as the Mac suggests it.
    let suggestions: [Suggestion]
    /// The suggestions are for what was typed before: shown dimmed, doing nothing, until the
    /// Mac answers for what's typed now.
    let stale: Bool
    /// A bot named at the start of what's typed (`@ops …`), or being named: it goes there, and the
    /// Mac isn't asked where.
    let mention: BotMention?
    /// A session that may already be doing what's typed.
    let duplicate: SessionRow?
    let problem: String?
    let acting: Bool
    /// How tall the list under it is: the bar leaves a little of it showing.
    let room: CGFloat
    /// Pictures go with it, photos or Improve Codealong's of the screen, so a bot can be handed them
    /// with nothing written.
    let attached: Bool
    /// The prompt is being spoken into the box.
    let dictating: Bool
    /// Starts with what's typed; with nothing typed, asks for it.
    let start: () -> Void
    /// Does what a suggestion says.
    let suggest: (Suggestion) -> Void
    /// Names the bot picked in the box.
    let pick: (MentionPick) -> Void
    /// Hands a bot what's written after its name.
    let hand: (BotRow, String) -> Void
    /// Speaks the prompt into the box, or stops.
    let dictate: () -> Void

    @Environment(Store.self) private var store
    @State private var pickingRepo = false
    /// How tall the suggestions are, all of them, and the line over the capsule.
    @State private var suggestionsHeight: CGFloat = 0
    @State private var noteHeight: CGFloat = 0
    /// The last account, place and Mac you started with, to start with again.
    @AppStorage("start.account") private var lastAccount = ""
    @AppStorage("start.place") private var lastPlace = ""
    @AppStorage("start.device") private var lastDevice = ""

    private var mac: DeviceRow? { store.devices.first { $0.key == composer.device } }
    private var worktree: Worktree? { composer.worktree(store: store, project: project) }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if case let .picking(_, picks) = mention, !picks.isEmpty {
                picking(picks)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            } else if mention == nil && !suggestions.isEmpty && !prompt.isEmpty {
                suggested
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if let note {
                Label(note.text, systemImage: note.symbol)
                    .font(.footnote)
                    .foregroundStyle(note.color)
                    .lineLimit(3)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .glassEffect(.regular, in: .rect(cornerRadius: 16))
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { noteHeight = $0 }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            HStack(spacing: 4) {
                if case let .hands(bot, words, why) = mention {
                    let ready = !acting && (!words.isEmpty || attached)
                    Button { hand(bot, words) } label: {
                        capsule(title: "Hand to \(bot.name)", line: words.isEmpty && !attached ? "Write what it’s to do" : why) {
                            if acting { ProgressView() } else { BotFace(bot: bot, size: 36) }
                        }
                        .opacity(ready || acting ? 1 : 0.6)
                    }
                    .buttonStyle(.plain)
                    .disabled(!ready)
                } else if case let .blocked(title, _) = mention {
                    // The line over it says why, and nothing starts in the bot's place.
                    capsule(title: title, line: nil) { Image(systemName: "cpu").font(.body.weight(.medium)).foregroundStyle(.secondary) }
                        .opacity(0.6)
                        .accessibilityElement(children: .combine)
                } else {
                    Button(action: start) {
                        capsule(title: prompt.isEmpty ? "Start a session…" : "Start with this prompt", line: whereWords, asks: prompt.isEmpty) {
                            ZStack {
                                if acting {
                                    ProgressView().tint(.white)
                                } else {
                                    Image(systemName: "plus").font(.body.weight(.bold))
                                }
                            }
                            .foregroundStyle(.white)
                            .frame(width: 36, height: 36)
                            .background(Color.orange, in: .circle)
                            .opacity(prompt.isEmpty || starts ? 1 : 0.4)
                        }
                    }
                    .buttonStyle(.plain)
                    // With nothing typed it asks for the prompt, which it can do whatever the Mac says.
                    .disabled(!prompt.isEmpty && !starts)
                    .accessibilityLabel(prompt.isEmpty ? "Start a session" : "Start a session with this prompt")
                    .accessibilityValue(happens)
                    choices
                }
                // The microphone is a listening session's while there's one, over this with its Stop.
                if store.listening.on == nil {
                    Button(action: dictate) { MicMark(on: dictating, size: 36).contentShape(.circle.inset(by: -6)) }
                        .buttonStyle(.plain)
                        .accessibilityLabel(dictating ? "Stop dictating" : "Say a prompt")
                        .sensoryFeedback(.start, trigger: dictating) { _, now in now }
                }
            }
            .padding(.trailing, store.listening.on == nil ? 10 : 6)
            // Tinted with the page, so the rows scrolling under it don't read through its words.
            .glassEffect(.regular.tint(Color(.systemBackground).opacity(0.7)).interactive(), in: .capsule)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 4)
        .animation(.snappy, value: note?.text)
        .animation(.snappy, value: prompt.isEmpty)
        .animation(.smooth, value: suggestions.map(\.key))
        .animation(.smooth, value: mention)
        .sheet(isPresented: $pickingRepo) {
            NavigationStack {
                RepoPicker(
                    repos: composer.device.map { store.startRepos($0, project: "", isolatesIn: composer.isolatesIn) } ?? [],
                    worktrees: composer.device.map { store.worktrees($0) } ?? [],
                    chosen: worktree,
                    first: project.isEmpty ? nil : project,
                    newWorktree: composer.takesNewWorktree && composer.newWorktree,
                    pickRepo: { composer.pick($0) },
                    pickWorktree: { composer.pick($0) }
                )
            }
        }
    }

    /// What the bar's button does and where, beside its mark.
    private func capsule(title: String, line: String?, asks: Bool = false, @ViewBuilder mark: () -> some View) -> some View {
        HStack(spacing: 12) {
            mark().frame(width: 36, height: 36)
            VStack(alignment: .leading, spacing: 1) {
                Text(title)
                    .font(.body.weight(asks ? .regular : .semibold))
                    .foregroundStyle(asks ? .secondary : .primary)
                if let line {
                    Text(line)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .contentTransition(.opacity)
                }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.leading, 10)
        .frame(height: 56)
        .contentShape(.rect)
    }

    /// What's typed can start: not while it's still a bot's name being typed.
    private var starts: Bool {
        if case let .picking(_, picks) = mention, !picks.isEmpty { return false }
        return ready
    }

    // MARK: Suggestions

    /// The suggestions, each a tap from doing what it says.
    private var suggested: some View {
        card("Suggested") {
            ForEach(Array(suggestions.enumerated()), id: \.element.key) { i, s in
                if i > 0 {
                    Divider().padding(.leading, 52)
                }
                Button { suggest(s) } label: {
                    SuggestionRow(suggestion: s, composer: composer, showDevice: store.devices.count > 1)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                // One at a time: a second tap while photos go to the Mac would send twice. A
                // start waits for the place as the Mac offers it, as the capsule's does.
                .disabled(stale || (acting && s.kind != .open) || (s.kind == .start && composer.chosenPlace == nil))
            }
        }
        .opacity(stale ? 0.5 : 1)
    }

    /// The bots a name being typed could be, a tap from being named in the box.
    private func picking(_ picks: [MentionPick]) -> some View {
        card("Bots") {
            ForEach(Array(picks.enumerated()), id: \.element.bot.key) { i, p in
                if i > 0 {
                    Divider().padding(.leading, 52)
                }
                Button { pick(p) } label: {
                    HStack(spacing: 12) {
                        BotFace(bot: p.bot, size: 28)
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(alignment: .firstTextBaseline, spacing: 8) {
                                Text(p.bot.name).font(.body.weight(.medium))
                                Text(p.handle).font(.footnote.monospaced()).foregroundStyle(.tertiary)
                            }
                            Text(p.why).font(.footnote).foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .combine)
                .accessibilityHint("Names it in the prompt")
            }
        }
    }

    /// Rows in a glass card of their own over the capsule. They take what room the list leaves, less
    /// the capsule (its 56 points, under 4 and 6 between), the line over it and a little of the list,
    /// and scroll within it past that. Never less than a row's start, though: with a long prompt on a
    /// small phone the bar then reaches over the box's last lines rather than leave no suggestion to
    /// tap, as when the list had them.
    private func card(_ label: String, @ViewBuilder rows: () -> some View) -> some View {
        let others = 56 + 4 + 6 + (note == nil ? 0 : noteHeight + 6)
        let most = room > 0 ? max(64, room - others - 24) : .infinity
        return ScrollView {
            VStack(spacing: 0) { rows() }
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { suggestionsHeight = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollDismissesKeyboard(.never)
        .frame(height: min(suggestionsHeight, most))
        .glassEffect(.regular.tint(Color(.systemBackground).opacity(0.7)), in: .rect(cornerRadius: 22))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(label)
    }

    // MARK: Where it starts

    /// The Mac, the worktree, the account, model and effort, and where it runs, under what starting
    /// does in a sentence.
    private var choices: some View {
        Menu {
            Section(happens) {
                if store.devices.count > 1 {
                    Picker(selection: Binding(get: { composer.device }, set: { composer.move(to: $0, store: store, project: project); lastDevice = $0 ?? "" })) {
                        // How busy each is, as the Mac's machine menu says it, for choosing where
                        // to start: a strained one starts a session as slowly as it does everything.
                        ForEach(store.devices, id: \.key) { d in
                            Text(!d.online ? "\(d.name) (not connected)" : d.load.map { "\(d.name) · \($0.word)" } ?? d.name).tag(Optional(d.key))
                        }
                    } label: {
                        Label("Mac", systemImage: "laptopcomputer")
                    }
                    .pickerStyle(.menu)
                }
                // A menu row's value is a Text beside its Label, which iOS shows under the title.
                Button { pickingRepo = true } label: {
                    Label("Repo", systemImage: worktree?.chat == true ? "bubble.left" : "folder")
                    Text(repoName)
                }
                .disabled(composer.device == nil)
                if let w = worktree, !w.chat, let device = composer.device, let trees = store.repoWorktrees(device, of: w.id) {
                    worktreeMenu(trees, at: w)
                }
            }
            if let choices = composer.choices {
                Section {
                    Picker(selection: Binding(get: { composer.account }, set: { pickAccount($0) })) {
                        ForEach(choices.accounts.filter { $0.unavailable == nil }, id: \.name) { a in
                            Text("\(a.name) · \(a.harness)").tag(Optional(a.name))
                        }
                    } label: {
                        Label("Account", systemImage: "person")
                    }
                    .pickerStyle(.menu)
                    if let a = composer.chosenAccount, composer.takesModel, !a.models.isEmpty {
                        Picker(selection: $composer.model) {
                            Text(composer.defaultModelLabel.map { "Default (\($0))" } ?? "Default").tag(String?.none)
                            ForEach(a.models, id: \.id) { m in
                                Text(m.label).tag(Optional(m.id))
                            }
                        } label: {
                            Label("Model", systemImage: "cpu")
                        }
                        .pickerStyle(.menu)
                    }
                    if let a = composer.chosenAccount, composer.takesModel, !composer.efforts.isEmpty {
                        Picker(selection: $composer.effort) {
                            // What the default comes to, where its Mac says, as the Mac's
                            // effort row has it, for the model picked; the levels it takes.
                            Text(defaultEffortFor(account: a, model: composer.model).map { "Default (\($0))" } ?? "Default effort").tag(String?.none)
                            ForEach(composer.efforts, id: \.id) { e in
                                Text(e.label).tag(Optional(e.id))
                            }
                        } label: {
                            Label("Effort", systemImage: "gauge.with.dots.needle.50percent")
                        }
                        .pickerStyle(.menu)
                    }
                    if let a = composer.chosenAccount, !a.places.isEmpty {
                        // Each with what it is under its name (Background with no service of its
                        // own is a terminal behind the Mac's windows), as the Mac's Runs in row
                        // says it.
                        // A toggle, so the one picked is checked as a picker's is, VoiceOver
                        // saying so.
                        Menu {
                            ForEach(a.places, id: \.id) { p in
                                Toggle(isOn: Binding(get: { composer.place == p.id }, set: { on in
                                    guard on else { return }
                                    composer.place = p.id
                                    lastPlace = p.id
                                })) {
                                    Label(p.label, systemImage: placeSymbol(p.id))
                                    Text(p.note)
                                }
                            }
                        } label: {
                            Label("Runs in", systemImage: placeSymbol(composer.place ?? ""))
                            Text(a.places.first { $0.id == composer.place }?.label ?? "")
                        }
                    }
                }
            }
        } label: {
            Image(systemName: "slider.horizontal.3")
                .font(.body.weight(.semibold))
                .foregroundStyle(.secondary)
                .frame(width: 44, height: 44)
                .contentShape(.circle)
        }
        .tint(.primary)
        .accessibilityLabel("Where it starts")
        .accessibilityValue(whereWords)
    }

    private var worktreeName: String {
        guard let w = worktree else { return composer.device == nil ? "No Mac" : "No worktree" }
        return w.chat ? "General chat" : w.main ? "\(w.name) (main)" : w.name
    }

    private var repoName: String {
        guard let w = worktree else { return composer.device == nil ? "No Mac" : "No repo" }
        return w.chat ? "General chat" : w.repo
    }

    /// A chat has no repo to make a worktree of.
    private var takesNewWorktree: Bool { composer.takesNewWorktree && worktree?.chat != true }

    /// A new worktree is what starts.
    private var inNewWorktree: Bool { takesNewWorktree && composer.newWorktree }

    /// The repo's worktrees, as the Mac's worktree menu lists them (the core's `repo_worktrees`):
    /// the main checkout first, the one you know the repo by, then New worktree and the ones ready
    /// for new work, and the ones that hold other work in menus of their own, as the Mac folds them
    /// away.
    private func worktreeMenu(_ trees: RepoWorktrees, at w: Worktree) -> some View {
        Menu {
            if let main = trees.main { worktreeRow(main) }
            if let from = trees.from {
                Button { composer.newWorktree = true } label: {
                    Label("New worktree", systemImage: inNewWorktree ? "checkmark" : "plus")
                    Text(newWorktreeWords(from))
                }
                .disabled(!takesNewWorktree)
            }
            ForEach(trees.ready, id: \.id) { worktreeRow($0) }
            if !trees.underWay.isEmpty {
                Menu {
                    ForEach(trees.underWay, id: \.id) { worktreeRow($0) }
                } label: {
                    Label("Work under way", systemImage: "hammer")
                    Text(count(trees.underWay.count))
                }
            }
            if !trees.others.isEmpty {
                Menu {
                    ForEach(trees.others, id: \.id) { worktreeRow($0) }
                } label: {
                    Label("Other worktrees", systemImage: "folder")
                    Text(count(trees.others.count))
                }
            }
        } label: {
            Label("Worktree", systemImage: inNewWorktree ? "plus.square.on.square" : "arrow.triangle.branch")
            Text(inNewWorktree ? "New worktree" : w.nameInRepo)
        }
    }

    private func count(_ n: Int) -> String { n == 1 ? "1 worktree" : "\(n) worktrees" }

    private func worktreeRow(_ w: Worktree) -> some View {
        Button { composer.pick(w) } label: {
            if !inNewWorktree && worktree?.id == w.id {
                Label(w.nameInRepo, systemImage: "checkmark")
            } else {
                Text(w.nameInRepo)
            }
            if !w.heldWords.isEmpty { Text(w.heldWords) }
        }
    }

    /// What New worktree says under its name, as the Mac's does (start.ts `newWorktreeDetail`):
    /// who makes it from which checkout, or why it can't be made from here.
    private func newWorktreeWords(_ from: Worktree) -> String {
        if takesNewWorktree, let by = composer.newWorktreeBy { return "\(by) makes one from \(from.nameInRepo)" }
        let who = composer.chosenAccount?.harness ?? "Its harness"
        return ["terminal", "background", "codealong"].contains(composer.place ?? "") ? "\(who) can't make one" : "The app has its own choice"
    }

    private func placeSymbol(_ id: String) -> String {
        switch id {
        case "terminal": "terminal"
        case "background": "square.stack.3d.up"
        case "codealong": "sparkles"
        default: "macwindow"
        }
    }

    // MARK: Starting

    /// Why nothing can start on the Mac chosen, when nothing can: in a few words under the
    /// capsule's title, and in full over it once there's a prompt to start.
    private var whyNot: (short: String, full: String)? {
        guard let mac else { return ("Choose a Mac to start on", "Choose a Mac to start on.") }
        let name = Names.short(mac.name)
        if !mac.online { return ("\(name) isn't connected", "\(name) isn't connected.") }
        if !mac.remoteControl { return ("Remote control is off on \(name)", "Remote control is off on \(name): turn it on there in Settings › Devices to start sessions from here.") }
        if store.improving != nil, worktree == nil { return ("Codealong’s source isn’t on \(name)", "Codealong’s source isn’t on \(name): pick another Mac, or a repo to start in.") }
        return nil
    }

    private var ready: Bool {
        // The place as the Mac offers it now, so what it takes is known: not while its choices
        // are asked for again.
        whyNot == nil && worktree != nil && composer.account != nil && composer.chosenPlace != nil && !acting
    }

    /// What starting does, in a sentence, as the Mac's panel says it: over the capsule's menu.
    private var happens: String {
        if let whyNot { return whyNot.full }
        guard let w = worktree else { return project.isEmpty ? "No worktrees on this Mac." : "No worktrees in \(project) on this Mac." }
        if let why = composer.choicesProblem { return "\(Names.short(mac?.name ?? "The Mac")) didn’t say where its accounts can start: \(why)" }
        if composer.account == nil || composer.place == nil { return "Asking \(Names.short(mac?.name ?? "the Mac")) where it can start…" }
        var out = composer.happens(in: w, newWorktree: takesNewWorktree && composer.newWorktree)
        if store.devices.count > 1, let mac { out = "On \(Names.short(mac.name)): " + out }
        return out
    }

    /// Where it starts, on one line under the capsule's title: the Mac where there are several, the
    /// worktree, the account, the model, and where it runs when that isn't where the account
    /// usually starts (the line is short; the menu has it all).
    private var whereWords: String {
        if let whyNot { return whyNot.short }
        guard let w = worktree else { return project.isEmpty ? "No worktrees on this Mac" : "No worktrees in \(project) on this Mac" }
        if composer.choicesProblem != nil { return "\(Names.short(mac?.name ?? "The Mac")) didn’t say where it can start" }
        guard let account = composer.account else { return "Asking \(Names.short(mac?.name ?? "the Mac")) where it can start…" }
        var parts: [String] = []
        if store.devices.count > 1, let mac { parts.append(Names.short(mac.name)) }
        parts.append(takesNewWorktree && composer.newWorktree ? "a new worktree of \(w.repo)" : worktreeName)
        parts.append(account)
        if composer.takesModel, let model = composer.modelLabel ?? composer.defaultModelLabel { parts.append(model) }
        if let a = composer.chosenAccount, composer.place != a.place, let place = a.places.first(where: { $0.id == composer.place })?.label { parts.append(place) }
        return parts.joined(separator: " · ")
    }

    /// A line over the capsule: a start that didn't go, why one can't, or a session that may
    /// already be doing what's typed.
    private var note: (text: String, symbol: String, color: Color)? {
        if let problem { return (problem, "exclamationmark.triangle.fill", .red) }
        guard !prompt.isEmpty else { return nil }
        switch mention {
        case let .picking(typed, picks) where picks.isEmpty: return ("No bot matches “@\(typed)”.", "cpu", .secondary)
        case let .blocked(_, why): return (why, "exclamationmark.triangle.fill", .orange)
        case .picking, .hands: return nil
        case nil: break
        }
        if let whyNot { return (whyNot.full, "exclamationmark.triangle.fill", .orange) }
        if let duplicate { return ("“\(duplicate.title)” (\(duplicate.account) · \(duplicate.worktree)) may already be doing this.", "square.on.square", .secondary) }
        return nil
    }

    private func pickAccount(_ name: String?) {
        composer.account = name
        lastAccount = name ?? ""
        let a = composer.chosenAccount
        composer.place = a?.places.first { $0.id == lastPlace }?.id ?? a?.place
        composer.model = nil
        composer.effort = nil
    }
}

/// Improve Codealong's picture of the screen under the quick search's input, as the Mac's panel
/// shows its pictures under its input: a thumbnail with a button to take it off, and where it
/// stands.
struct ImproveStrip: View {
    let improving: Store.Improving
    @Environment(Store.self) private var store

    var body: some View {
        HStack(spacing: 10) {
            if let thumb = improving.thumb {
                ZStack(alignment: .topTrailing) {
                    Image(uiImage: thumb)
                        .resizable()
                        .scaledToFill()
                        .frame(width: 44, height: 72)
                        .clipShape(.rect(cornerRadius: 6))
                        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(.separator))
                        .opacity(improving.keeping ? 0.5 : 1)
                    Button {
                        withAnimation(.snappy) {
                            store.improving?.thumb = nil
                            store.improving?.shot = nil
                        }
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.footnote)
                            .foregroundStyle(.white, .black.opacity(0.6))
                    }
                    .buttonStyle(.plain)
                    .offset(x: 6, y: -6)
                    .accessibilityLabel("Remove the picture")
                }
                .accessibilityLabel(improving.keeping ? "A picture of this screen, on its way to the Mac" : "A picture of this screen")
                .transition(.scale.combined(with: .opacity))
            }
            VStack(alignment: .leading, spacing: 2) {
                Text("Improving Codealong")
                    .font(.subheadline.weight(.semibold))
                Text(improving.problem ?? (improving.thumb == nil ? "Without a picture of the screen." : improving.keeping ? "Keeping a picture of the screen on the Mac…" : "With a picture of the screen as it was."))
                    .font(.footnote)
                    .foregroundStyle(improving.problem == nil ? .secondary : Color.red)
                    .lineLimit(2)
                    .contentTransition(.opacity)
            }
            Spacer(minLength: 0)
            Button("Cancel") { withAnimation(.snappy) { store.improving = nil } }
                .font(.footnote)
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
        }
    }
}
