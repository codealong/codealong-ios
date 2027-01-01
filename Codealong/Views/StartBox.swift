import SwiftUI

/// The box at the bottom of the quick search, over the list: what you write in it starts a session,
/// or looks for one. The box is the session it would start, as the Mac's quick panel's is: at rest
/// it says where that would be, and open, over the keyboard, each part of it (the repo, the
/// worktree in it, the Mac, the agent) is a menu of its own beside the arrow that starts it.
/// Over it, for a prompt, is who else could take it: the bots you write to most, whom the Mac
/// suggests, and any other bot or session. They ride above the keyboard with the box, where the
/// keyboard can't cover them, and scroll among themselves when the list leaves too little room for
/// them all. What a Mac suggests never changes what the arrow does.
struct StartBox<Above: View, Field: View>: View {
    @Binding var composer: Composer
    let project: String
    /// What's written in it, as it's written.
    let text: String
    /// It's being written in, or has something in it: open, with its settings and its arrow.
    let open: Bool
    /// It has the keyboard.
    let typing: Bool
    /// What it asks for while nothing is typed.
    let placeholder: String
    /// The bots a prompt is offered to whatever the Mac says, and before it does.
    let offered: [Suggestion]
    /// Where what's typed goes, as the Mac suggests it.
    let suggestions: [Suggestion]
    /// The suggestions are for what was typed before: shown dimmed, doing nothing, until the
    /// Mac answers for what's typed now.
    let stale: Bool
    /// The Mac is working out who could take it, or why it couldn't.
    let working: Bool
    let routeProblem: String?
    /// A bot named at the start of what's typed (`@ops …`), or being named: it goes there, and the
    /// Mac isn't asked where.
    let mention: BotMention?
    /// A session that may already be doing what's typed.
    let duplicate: SessionRow?
    let problem: String?
    let acting: Bool
    /// How tall the list under it is: the box leaves a little of it showing.
    let room: CGFloat
    /// Photos or files go with it: a prompt by themselves.
    let attachments: Bool
    /// Something goes with it, what's attached or Improve Codealong's picture of the screen, so a bot
    /// can be handed it with nothing written.
    let attached: Bool
    /// The prompt is being spoken into the box.
    let dictating: Bool
    /// What's up over it, which goes with it when Queue is asked for from outside the app: the
    /// camera, or a sheet of its own.
    @Binding var camera: Bool
    @Binding var sheet: StartSheet?
    /// Picks photos or files to go with it, and takes a photo the camera took.
    let attach: (AttachFrom) -> Void
    let took: (Data) -> Void
    /// Puts the cursor in it.
    let write: () -> Void
    let clear: () -> Void
    /// Starts with what's written.
    let start: () -> Void
    /// Does what a suggestion says.
    let suggest: (Suggestion) -> Void
    /// Names the bot picked in the box.
    let pick: (MentionPick) -> Void
    /// Hands a bot what's written after its name.
    let hand: (BotRow, String) -> Void
    /// Speaks the prompt into the box, or stops, and stops with nothing more of it to come.
    let dictate: () -> Void
    let hush: () -> Void
    /// What goes with it, over what's written.
    @ViewBuilder let above: Above
    /// Where it's written, given what the arrow does, for ⌘⏎ on a keyboard.
    @ViewBuilder let field: (_ go: @escaping () -> Void) -> Field

    @Environment(Store.self) private var store
    /// How tall the suggestions are, all of them, the line over the box, and the box.
    @State private var suggestionsHeight: CGFloat = 0
    @State private var noteHeight: CGFloat = 0
    @State private var boxHeight: CGFloat = 0
    @ScaledMetric(relativeTo: .body) private var size: CGFloat = 32
    /// The last account, place and Mac you started with, to start with again.
    @AppStorage("start.account") private var lastAccount = ""
    @AppStorage("start.place") private var lastPlace = ""
    @AppStorage("start.device") private var lastDevice = ""

    private var mac: DeviceRow? { store.devices.first { $0.key == composer.device } }
    private var worktree: Worktree? { composer.worktree(store: store, project: project) }
    private var prompt: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    /// What's in it is a prompt to start, not a search.
    private var asPrompt: Bool { readsAsPrompt(text: prompt, attached: attachments) }
    private var empty: Bool { prompt.isEmpty && !attachments }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if case let .picking(_, picks) = mention, !picks.isEmpty {
                picking(picks)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            } else if mention == nil && !empty && !composer.incognito && (asPrompt || !suggestions.isEmpty) {
                others
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if let note {
                Label(note.text, systemImage: note.symbol)
                    .font(.footnote)
                    .foregroundStyle(note.color)
                    .lineLimit(problem != nil && notApart != nil ? 5 : 3)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .glassEffect(.regular, in: .rect(cornerRadius: 16))
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { noteHeight = $0 }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            ReplyBox(open: open, size: size, attach: attach, took: took, attachDisabled: acting, tinted: true, beside: true, camera: $camera) {
                above
            } field: {
                written
            } tools: {
                tools
            } action: {
                action
            }
            // What's over it gives way before it does.
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { boxHeight = $0 }
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 4)
        .animation(.snappy, value: note?.text)
        .animation(.snappy, value: empty)
        .animation(.smooth, value: (offered + suggestions).map(\.key))
        .animation(.smooth, value: mention)
        // Another project's, or another Mac's, is its own; and once the one held is gone, or opened
        // before its Mac listed any, the one the box says in its place.
        .onChange(of: [open ? "open" : "", project, composer.device ?? "", worktree?.project ?? "", worktree?.repo ?? ""]) { composer.hold(open, store: store, project: project) }
        .sheet(item: $sheet) { up in
            NavigationStack {
                switch up {
                case .repo:
                    RepoPicker(
                        repos: composer.device.map { store.startRepos($0, project: "", isolatesIn: composer.isolatesIn) } ?? [],
                        worktrees: composer.device.map { store.worktrees($0) } ?? [],
                        chosen: worktree,
                        first: project.isEmpty ? nil : project,
                        newWorktree: composer.takesNewWorktree && composer.newWorktree,
                        pickRepo: { composer.pick($0) },
                        pickWorktree: { composer.pick($0) }
                    )
                case .sendTo:
                    SendToPicker(project: project, prompt: prompt, composer: composer, pick: suggest)
                }
            }
        }
    }

    // MARK: The box

    /// What's written, or what it asks for, and at rest where it would start.
    private var written: some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(alignment: .top, spacing: 6) {
                ZStack(alignment: .topLeading) {
                    if text.isEmpty {
                        Text(placeholder)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                    field(go)
                }
                if !text.isEmpty {
                    Button(action: clear) {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.tertiary)
                            .contentShape(.rect.inset(by: -8))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Clear")
                }
            }
            if !open {
                Text(whereWords)
                    .font(.footnote)
                    .foregroundStyle(whyNot == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.orange))
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
                    .onTapGesture(perform: write)
                    .accessibilityLabel("Starts in \(whereWords)")
            }
        }
        .padding(.vertical, open ? 4 : 2)
    }

    /// Beside the arrow: what it starts in, each part a menu of its own, or the bot it goes to instead.
    @ViewBuilder
    private var tools: some View {
        Group {
            switch mention {
            case let .hands(bot, words, why):
                HStack(spacing: 8) {
                    BotFace(bot: bot, size: 24)
                    Text("To \(bot.name)").fontWeight(.medium).layoutPriority(1)
                    Text(words.isEmpty && !attached ? "Write what it’s to do" : why).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
            case let .blocked(title, _):
                // The line over the box says why, and nothing starts in the bot's place.
                Label(title, systemImage: "cpu").foregroundStyle(.secondary)
            case .picking, nil:
                chips
            }
        }
        .font(.footnote)
        .lineLimit(1)
        .padding(.leading, 10)
        .frame(maxWidth: .infinity, minHeight: size, alignment: .leading)
        .layoutPriority(1)
        // More of a prompt you've begun can be said. The keyboard has a microphone of its own.
        if !empty && !dictating && !typing { microphone(quiet: true) }
    }

    /// The arrow, or with nothing written the microphone, which is its stop while it hears.
    @ViewBuilder
    private var action: some View {
        if dictating || empty { microphone(quiet: false) }
        if !empty || store.listening.on != nil { arrow }
    }

    @ViewBuilder
    private var arrow: some View {
        if case let .hands(bot, words, _) = mention {
            sendMark(ready: goes)
                .disabled(!goes)
                .accessibilityLabel("Hand it to \(bot.name)")
                .accessibilityValue(words.isEmpty && !attached ? "Write what it’s to do" : notApart ?? "")
        } else {
            // A search can be started too, but the arrow leaves the eye to what it found.
            sendMark(ready: goes && asPrompt)
                .disabled(!goes)
                .accessibilityLabel(composer.incognito ? "Start an incognito session with this prompt" : "Start a session with this prompt")
                .accessibilityValue(happens)
        }
    }

    /// The arrow can be pressed.
    private var goes: Bool {
        switch mention {
        case let .hands(_, words, _): !acting && (!words.isEmpty || attached)
        case .blocked: false
        // Not while it's still a bot's name being typed.
        case let .picking(_, picks): picks.isEmpty && !empty && ready
        case nil: !empty && ready
        }
    }

    /// Does what the arrow does, when it can.
    private func go() {
        guard goes else { return }
        if case let .hands(bot, words, _) = mention { hand(bot, words) } else { start() }
    }

    private func sendMark(ready: Bool) -> some View {
        Button(action: go) {
            SendMark(ready: ready || acting, sending: acting, size: size)
                .contentShape(.circle.inset(by: -replyInset))
        }
        .buttonStyle(.plain)
    }

    /// The microphone is a listening session's while there's one, over this with its Stop.
    @ViewBuilder
    private func microphone(quiet: Bool) -> some View {
        if store.listening.on == nil {
            Button(action: dictate) {
                Group {
                    if quiet {
                        Image(systemName: "mic")
                            .font(.system(size: size / 2, weight: .medium))
                            .foregroundStyle(.secondary)
                            .frame(width: size * 0.75, height: size)
                    } else {
                        MicMark(on: dictating, size: size)
                    }
                }
                .contentShape(.circle.inset(by: -replyInset))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(dictating ? "Stop dictating" : "Say a prompt")
            .sensoryFeedback(.start, trigger: dictating) { _, now in now }
        }
    }

    /// Opens a sheet of the box's, which has the keyboard while it's up; iOS gives it back to the box
    /// after. Nothing goes on being written into the box behind it, to be sent unread.
    private func opens(_ up: StartSheet) {
        hush()
        sheet = up
    }

    // MARK: Who else could take it

    /// Who else what's written could go to, each a tap from going there, and for a prompt anyone
    /// else; apart from those, what else could be started with it.
    private var others: some View {
        // The bots offered hold their places over whom the Mac suggests, as its answer comes.
        let to = asPrompt ? whoCouldTake(offered: offered, suggested: suggestions.filter { $0.kind != .start }, stale: stale) : suggestions
        let or = asPrompt ? suggestions.filter { $0.kind == .start } : []
        return card(asPrompt ? "Or send it to" : "Suggested") {
            ForEach(Array(to.enumerated()), id: \.element.key) { i, s in
                if i > 0 { Divider().padding(.leading, 52) }
                suggestion(s)
            }
            if asPrompt {
                if !to.isEmpty { Divider().padding(.leading, 52) }
                // With nobody offered, that it's being worked out; that it couldn't be, either way.
                if (to.isEmpty && working) || (suggestions.isEmpty && !working && routeProblem != nil) {
                    noneYet
                    Divider().padding(.leading, 52)
                }
                anyone
            }
            if !or.isEmpty {
                heading("Or")
                ForEach(Array(or.enumerated()), id: \.element.key) { i, s in
                    if i > 0 { Divider().padding(.leading, 52) }
                    suggestion(s)
                }
            }
        }
    }

    private func suggestion(_ s: Suggestion) -> some View {
        // A bot offered anyway is there for what's typed now, whatever the Mac last answered for.
        let stale = stale && !offered.contains { $0.key == s.key }
        return Button { suggest(s) } label: {
            SuggestionRow(suggestion: s, composer: composer, showDevice: store.devices.count > 1, named: asPrompt)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        // One at a time: a second tap while attachments go to the Mac would send twice. A
        // start waits for the place as the Mac offers it, as the box's does.
        .disabled(stale || (acting && s.kind != .open) || (s.kind == .start && composer.chosenPlace == nil))
        .opacity(stale ? 0.5 : 1)
    }

    /// Before the first answer, or with none, in a suggestion's place.
    private var noneYet: some View {
        HStack(spacing: 12) {
            Group {
                if working { ProgressView().controlSize(.small) } else { Image(systemName: "exclamationmark.triangle").foregroundStyle(.secondary) }
            }
            .frame(width: 28, height: 28)
            Text(working ? "Working out who could take it…" : "Couldn’t suggest who could take it: \(routeProblem ?? "")")
                .foregroundStyle(.secondary)
                .lineLimit(3)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
    }

    /// The way to any bot or session, not only the ones suggested.
    private var anyone: some View {
        Button { opens(.sendTo) } label: {
            HStack(spacing: 12) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary).frame(width: 28, height: 28)
                Text("Another bot or session")
                Spacer(minLength: 0)
                Image(systemName: "chevron.forward").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(acting)
        .accessibilityHint("Picks who gets this prompt")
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

    /// Rows in a glass card of their own over the box, under what they are. They take what room the
    /// list leaves, less the box (4 under it and 6 between), the line over it and a little of the
    /// list, and scroll within it past that. Never less than a row's start, though: with a long
    /// prompt on a small phone the box then reaches over the list rather than leave no suggestion to
    /// tap.
    private func card(_ label: String, @ViewBuilder rows: () -> some View) -> some View {
        let others = boxHeight + 4 + 6 + (note == nil ? 0 : noteHeight + 6)
        let most = room > 0 ? max(88, room - others - 24) : .infinity
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                heading(label)
                rows()
            }
            .padding(.bottom, 4)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { suggestionsHeight = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollDismissesKeyboard(.never)
        .frame(maxHeight: min(suggestionsHeight, most))
        .modifier(BoxGlass(tinted: true, radius: 22))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(label)
    }

    private func heading(_ words: String) -> some View {
        Text(words)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 14)
            .padding(.top, 10)
            .padding(.bottom, 2)
            .accessibilityAddTraits(.isHeader)
    }

    // MARK: Where it starts

    /// The repo and its worktree, the Mac where there are several, and the agent: every one there
    /// however little room there is, saying less as it runs out. The Mac is named to the last: the
    /// one seldom changed, and the one you'd want to know of.
    private var chips: some View {
        ViewThatFits(in: .horizontal) {
            chips(.init(account: true))
            chips(.init())
            chips(.init(symbols: false))
            chips(.init(symbols: false, worktree: false))
        }
    }

    /// What the chips have room for.
    private struct Said {
        /// The account before the model.
        var account = false
        /// Each one's symbol beside its words.
        var symbols = true
        /// The worktree's name, rather than a symbol in its place.
        var worktree = true
    }

    private func chips(_ said: Said) -> some View {
        HStack(spacing: said.worktree ? 14 : 10) {
            HStack(spacing: 6) {
                repoChip(symbol: said.symbols)
                if let w = worktree, !w.chat, let device = composer.device {
                    let new = composer.inNewWorktree(w)
                    Menu {
                        Apart { WorktreeChoices(composer: $composer, device: device, at: w) }
                    } label: {
                        if said.worktree {
                            chip(new ? "+ worktree" : w.nameInRepo, quiet: w.main && !new)
                        } else {
                            chip(symbol: new ? "plus.square.on.square" : "arrow.triangle.branch")
                        }
                    }
                    .accessibilityLabel("Worktree")
                    .accessibilityValue(new ? "A new worktree" : w.nameInRepo)
                }
            }
            if store.devices.count > 1 {
                Menu {
                    Apart { macs }
                } label: {
                    chip(mac.map { Names.short($0.name) } ?? "No Mac", symbol: said.symbols ? "laptopcomputer" : nil, quiet: true, wrong: mac.map { !$0.online || !$0.remoteControl } ?? true)
                }
                .accessibilityLabel("Mac")
                .accessibilityValue(mac.map { Names.short($0.name) } ?? "None")
            }
            Menu {
                Apart { agent }
            } label: {
                chip(agentWords(account: said.account), symbol: said.symbols ? "sparkles" : nil)
            }
            .accessibilityLabel("Agent")
            .accessibilityValue(agentWords(account: true))
            // Turned on in the agent's menu, it has a place of its own while it's on, to be seen and
            // turned off.
            if composer.incognito {
                Menu {
                    Section(Incognito.does) {
                        Button("Turn off Incognito", systemImage: "xmark") { composer.incognito = false }
                    }
                } label: {
                    chip(symbol: Incognito.symbol, wrong: mac?.notApart != nil)
                }
                .accessibilityLabel("Incognito")
                .accessibilityValue("On")
            }
        }
        // The box's words, not a link's accent.
        .tint(.primary)
    }

    private func repoChip(symbol: Bool) -> some View {
        Button { opens(.repo) } label: {
            chip(repoName, symbol: !symbol ? nil : worktree?.chat == true ? "bubble.left" : "folder")
        }
        .buttonStyle(.plain)
        .disabled(composer.device == nil)
        .accessibilityLabel("Repo")
        .accessibilityValue(repoName)
    }

    /// One part of what it starts in: its words, its symbol, or both. `quiet` is as it usually is,
    /// `wrong` keeps it from starting.
    private func chip(_ words: String? = nil, symbol: String? = nil, quiet: Bool = false, wrong: Bool = false) -> some View {
        HStack(spacing: 4) {
            if let symbol {
                Image(systemName: symbol).font(.caption).foregroundStyle(wrong ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
            }
            if let words {
                Text(words)
                    .fontWeight(quiet ? .regular : .medium)
                    .foregroundStyle(wrong ? AnyShapeStyle(.orange) : quiet ? AnyShapeStyle(.secondary) : AnyShapeStyle(.primary))
            }
        }
        .frame(minWidth: 16, minHeight: size)
        .contentShape(.rect.inset(by: -4))
    }

    private var macs: some View {
        Picker("Mac", selection: Binding(get: { composer.device }, set: { composer.move(to: $0, store: store, project: project); lastDevice = $0 ?? "" })) {
            // How busy each is, as the Mac's machine menu says it, for choosing where
            // to start: a strained one starts a session as slowly as it does everything.
            ForEach(store.devices, id: \.key) { d in
                Text(!d.online ? "\(d.name) (not connected)" : d.load.map { "\(d.name) · \($0.word)" } ?? d.name).tag(Optional(d.key))
            }
        }
        .pickerStyle(.inline)
    }

    /// The account, its model and effort, and where it runs, under what starting does in a sentence.
    @ViewBuilder
    private var agent: some View {
        Section(happens) {
            // Where its Mac keeps one apart, and to turn off wherever it's on.
            if mac?.notApart == nil || composer.incognito {
                Toggle(isOn: $composer.incognito) {
                    Label("Incognito", systemImage: Incognito.symbol)
                    Text("Kept apart from your other sessions")
                }
            }
            if let choices = composer.choices {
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
    }

    /// The model it starts on, after its account with room for both; the account alone where it
    /// chooses its own model.
    private func agentWords(account named: Bool) -> String {
        guard let account = composer.account else { return "Agent" }
        guard composer.takesModel, let model = composer.modelLabel ?? composer.defaultModelLabel else { return account }
        return named ? "\(account) · \(model)" : model
    }

    private var repoName: String {
        guard let w = worktree else { return composer.device == nil ? "No Mac" : "No repo" }
        return w.chat ? "General chat" : w.repo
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

    /// Why nothing can start on the Mac chosen, when nothing can: in a few words in the box at
    /// rest, and in full over it once there's a prompt to start.
    private var whyNot: (short: String, full: String)? {
        guard let mac else { return ("Choose a Mac to start on", "Choose a Mac to start on.") }
        let name = Names.short(mac.name)
        if !mac.online { return ("\(name) isn't connected", "\(name) isn't connected.") }
        if !mac.remoteControl { return ("Remote control is off on \(name)", "Remote control is off on \(name): turn it on there in Settings › Devices to start sessions from here.") }
        if composer.incognito, let why = mac.notApart { return ("\(name) can’t start one incognito yet", why) }
        if store.improving != nil, worktree == nil { return ("Codealong’s source isn’t on \(name)", "Codealong’s source isn’t on \(name): pick another Mac, or a repo to start in.") }
        return nil
    }

    private var ready: Bool {
        // The place as the Mac offers it now, so what it takes is known: not while its choices
        // are asked for again.
        whyNot == nil && worktree != nil && composer.account != nil && composer.chosenPlace != nil && !acting
    }

    /// What starting does, in a sentence, as the Mac's panel says it: over the agent's menu.
    private var happens: String {
        if let whyNot { return whyNot.full }
        guard let w = worktree else { return project.isEmpty ? "No worktrees on this Mac." : "No worktrees in \(project) on this Mac." }
        if let why = composer.choicesProblem { return "\(Names.short(mac?.name ?? "The Mac")) didn’t say where its accounts can start: \(why)" }
        if let none = noAccount { return none }
        if composer.account == nil || composer.place == nil { return "Asking \(Names.short(mac?.name ?? "the Mac")) where it can start…" }
        var out = composer.happens(in: w, newWorktree: composer.inNewWorktree(w))
        if store.devices.count > 1, let mac { out = "On \(Names.short(mac.name)): " + out }
        if composer.incognito { out += " It’s kept apart from your other sessions." }
        return out
    }

    /// None of the Mac's accounts can start a session there, and why, as it says of the first: known
    /// once its choices are.
    private var noAccount: String? {
        guard composer.account == nil, let accounts = composer.choices?.accounts, accounts.allSatisfy({ $0.unavailable != nil }) else { return nil }
        guard let first = accounts.first, let why = first.unavailable else { return "No account on \(Names.short(mac?.name ?? "the Mac")) can start a session." }
        return "\(first.name) can’t start a session on \(Names.short(mac?.name ?? "the Mac")): \(why)"
    }

    /// Where it starts, on one line of the box at rest: the repo and the worktree, the Mac where
    /// there are several, the model, and where it runs when that isn't where the account usually
    /// starts (the line is short; the box, open, has it all).
    private var whereWords: String {
        if let whyNot { return whyNot.short }
        guard let w = worktree else { return project.isEmpty ? "No worktrees on this Mac" : "No worktrees in \(project) on this Mac" }
        if composer.choicesProblem != nil { return "\(Names.short(mac?.name ?? "The Mac")) didn’t say where it can start" }
        if noAccount != nil { return "No account on \(Names.short(mac?.name ?? "the Mac")) can start a session" }
        guard composer.account != nil else { return "Asking \(Names.short(mac?.name ?? "the Mac")) where it can start…" }
        var parts = w.chat ? ["General chat"] : composer.inNewWorktree(w) ? ["a new worktree of \(w.repo)"] : [w.repo, w.nameInRepo]
        if store.devices.count > 1, let mac { parts.append(Names.short(mac.name)) }
        parts.append(agentWords(account: false))
        if composer.incognito { parts.insert("Incognito", at: 0) }
        if let a = composer.chosenAccount, composer.place != a.place, let place = a.places.first(where: { $0.id == composer.place })?.label { parts.append(place) }
        return parts.joined(separator: " · ")
    }

    /// A line over the box: a start that didn't go, why one can't, or a session that may
    /// already be doing what's typed.
    private var note: (text: String, symbol: String, color: Color)? {
        // Whatever went wrong before, a prompt meant to be kept apart isn't sent on without saying so.
        if let problem { return ([notApart, problem].compactMap { $0 }.joined(separator: " "), "exclamationmark.triangle.fill", .red) }
        guard !empty else { return nil }
        switch mention {
        case let .picking(typed, picks) where picks.isEmpty: return ("No bot matches “@\(typed)”.", "cpu", .secondary)
        case let .blocked(_, why): return (why, "exclamationmark.triangle.fill", .orange)
        case .picking, .hands: return notApart.map { ($0, Incognito.symbol, .orange) }
        case nil: break
        }
        if whyNot != nil || worktree == nil || composer.choicesProblem != nil || noAccount != nil { return (happens, "exclamationmark.triangle.fill", .orange) }
        if composer.incognito { return (Incognito.does, Incognito.symbol, .secondary) }
        if let duplicate { return ("“\(duplicate.title)” (\(duplicate.account) · \(duplicate.worktree)) may already be doing this.", "square.on.square", .secondary) }
        return nil
    }

    /// With Incognito on, that the bot named takes the prompt in its own session, whatever the box is.
    private var notApart: String? {
        guard composer.incognito, case let .hands(bot, _, _) = mention else { return nil }
        // That first: a bot's name can be as long as it likes.
        return "This isn’t incognito: it goes to \(bot.name)."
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

/// What starting incognito comes to, and the mark of a session that is (the Mac's IncognitoBits.tsx,
/// whose hat and glasses Apple has no symbol of).
enum Incognito {
    static let symbol = "sunglasses.fill"
    static let does = "Incognito: its agent isn’t shown your other sessions, nor theirs this one."
}

/// A sheet the start box opens over it.
enum StartSheet: Identifiable {
    case repo, sendTo

    var id: Self { self }
}

/// The repo's worktrees, as the Mac's worktree menu lists them (the core's `repo_worktrees`):
/// the main checkout first, the one you know the repo by, then New worktree and the ones ready
/// for new work, and the ones that hold other work in menus of their own, as the Mac folds them
/// away.
private struct WorktreeChoices: View {
    @Binding var composer: Composer
    let device: String
    let at: Worktree
    @Environment(Store.self) private var store

    var body: some View {
        if let trees = store.repoWorktrees(device, of: at.id) {
            if let main = trees.main { row(main) }
            if let from = trees.from {
                Button { composer.newWorktree = true } label: {
                    Label("New worktree", systemImage: composer.inNewWorktree(at) ? "checkmark" : "plus")
                    Text(newWorktreeWords(from))
                }
                .disabled(!composer.takesNewWorktree)
            }
            ForEach(trees.ready, id: \.id) { row($0) }
            if !trees.underWay.isEmpty {
                Menu {
                    ForEach(trees.underWay, id: \.id) { row($0) }
                } label: {
                    Label("Work under way", systemImage: "hammer")
                    Text(count(trees.underWay.count))
                }
            }
            if !trees.others.isEmpty {
                Menu {
                    ForEach(trees.others, id: \.id) { row($0) }
                } label: {
                    Label("Other worktrees", systemImage: "folder")
                    Text(count(trees.others.count))
                }
            }
        }
    }

    private func count(_ n: Int) -> String { n == 1 ? "1 worktree" : "\(n) worktrees" }

    private func row(_ w: Worktree) -> some View {
        Button { composer.pick(w) } label: {
            if !composer.inNewWorktree(at) && at.id == w.id {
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
        if let by = composer.newWorktreeBy { return "\(by) makes one from \(from.nameInRepo)" }
        let who = composer.chosenAccount?.harness ?? "Its harness"
        return ["terminal", "background", "codealong"].contains(composer.place ?? "") ? "\(who) can't make one" : "The app has its own choice"
    }
}

/// Every bot and session a prompt can be sent to, as the Mac's Send to lists them (the core's
/// `send_targets`): picked here, it goes at once.
private struct SendToPicker: View {
    let project: String
    let prompt: String
    let composer: Composer
    let pick: (Suggestion) -> Void
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""

    var body: some View {
        let targets = store.sendTargets(project: project, query: search)
        List {
            section("Bots", targets.filter { $0.kind == .bot })
            section("Sessions", targets.filter { $0.kind != .bot })
        }
        .listStyle(.plain)
        .overlay {
            if targets.isEmpty {
                if search.isEmpty {
                    ContentUnavailableView("No bots or sessions", systemImage: "paperplane", description: Text("None on your Macs could take this."))
                } else {
                    ContentUnavailableView.search(text: search)
                }
            }
        }
        .searchable(text: $search, prompt: "Bot or session")
        .navigationTitle("Send to")
        .navigationSubtitle(prompt)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() } }
        }
    }

    @ViewBuilder
    private func section(_ title: String, _ rows: [Suggestion]) -> some View {
        if !rows.isEmpty {
            Section(title) {
                ForEach(rows, id: \.key) { s in
                    Button {
                        dismiss()
                        pick(s)
                    } label: {
                        SuggestionRow(suggestion: s, composer: composer, showDevice: store.devices.count > 1, named: true, handle: true).contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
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
