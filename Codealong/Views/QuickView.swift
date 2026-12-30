import PhotosUI
import SwiftUI

/// The app opens on the page it was last on, at first Queue: the same sessions and PRs a swipe
/// goes through. The menu above the input also lists all sessions, PRs, bots or todos. The pills
/// narrow the list to one project. Typed words find sessions by title or conversation, and PRs. A
/// Mac suggests where the prompt goes, above the bar that starts a new session with it.
struct QuickView: View {
    @Environment(Store.self) private var store
    @Environment(\.openURL) private var openURL
    @State private var showingMacs = false
    /// Prompts begun as Queue was asked for from outside the app (`showQueue`), the last one last.
    @State private var setAside: [Begun] = []
    /// One taken up again whose project the list is just going back to, for where it starts.
    @State private var takenUp: Begun?
    /// The prompt in the box, which a photo still loading belongs to.
    @State private var writing = UUID()
    /// The camera, for a photo to go with what's written.
    @State private var taking = false
    /// The Mac whose accounts the Macs sheet opens to (`OPEN=macs:<short>`), for a check of them.
    @State private var macsOpening: String?
    /// Pick a time… in a row's Snooze menu, asking for the time.
    @State private var snoozing: SnoozePick?
    /// The prompt being spoken into the box.
    @State private var dictation = Dictation()
    @Environment(\.scenePhase) private var scenePhase
    /// The todo that's due open over Queue.
    @State private var openDue: DueRow?
    @State private var path: [String] = []
    /// Keep the full list while a detail page covers it. Streaming replies change the store
    /// several times a second, and each read decodes every unarchived session.
    @State private var coveredSessions: Listed?
    /// The copy a row's Fork opens once it's listed, while the list stays where it was.
    @State private var rowFork: String?
    /// Kept for the next time the app opens, rather than an `@AppStorage`, which would turn the
    /// page in every window on an iPad.
    @State private var page = Page.kept
    @AppStorage("order") private var order = Order.recent
    /// Whose PRs the PRs page lists, as the Mac's PRs view's tabs: yours, others' or every one.
    @AppStorage("prs.tab") private var prTab = PrTabPick.all
    /// The project the list is narrowed to, as the Macs line projects up; empty for all of them.
    @AppStorage("project") private var project = ""
    /// Worktrees folded away in the list by project, by their ids, a line each.
    @AppStorage("folded") private var foldedLines = ""
    /// Searches list archived sessions too, after the others that match as closely: kept, as the
    /// Mac's quick panel keeps its Archived box.
    @AppStorage("search.archived") private var withArchived = false
    /// Merged and closed PRs shown, which start folded.
    @State private var showingDone = false
    /// The snoozed pins listed in Pinned, sessions' and PRs', which start out of sight each time the
    /// app opens, as the Mac's do (the core's `asleep_pins`, `asleep_pr_pins`).
    @State private var snoozedPinsShown = false
    @State private var snoozedPrPinsShown = false
    /// By the parent session's key, so the choice follows it as it moves between sections.
    @State private var expandedHelpers = Set<String>()
    /// How tall the list is, which the start bar over it mustn't outgrow.
    @State private var listHeight: CGFloat = 0

    @State private var text = ""
    @State private var typing = false
    /// What the Macs' text search found for what's typed, and whether one is still reading.
    @State private var said: [SaidHit] = []
    @State private var saidBuilding = false
    /// A Mac's suggestions for what's typed, and the text they're for.
    @State private var route: RouteAnswer?
    @State private var routedFor = ""
    /// The project and Mac the suggestions are for: they're let go when either changes.
    @State private var routedWhere = ""
    @State private var routing = false
    @State private var routeProblem: String?
    /// The bot named at the start of what's typed, or the ones it could be while it's being named.
    @State private var mention: BotMention?
    /// Where the cursor was last in the box, and in what words: at the end of any put there since.
    @State private var cursor: (at: Int, in: String)?
    /// Where it's to go, past the name of a bot picked.
    @State private var cursorTo: Int?

    @State private var composer = Composer()
    /// Photos for the prompt, held here until it starts: then they're kept on its Mac, and go
    /// before what's written, as a reply's do.
    @State private var photos: [AttachedImage] = []
    /// The photo picker is open, and what was picked in it.
    @State private var picking = false
    @State private var picked: [PhotosPickerItem] = []
    /// Photos picked or pasted and still being read: a start waits for them.
    @State private var loadingPhotos = 0
    @State private var problem: String?
    @State private var acting = false
    /// Starts that went, for the haptic.
    @State private var started = 0
    /// A row's Rename… being asked, and the session it names.
    @State private var renaming: Renaming?
    @State private var renamed: String?
    /// When a row's Mark as done or Archive was held by work under way, by which and the session
    /// (`heldKey`): the same again soon after ends that too, and each is held for itself, as the
    /// Mac's are (menus/done.ts `hold`).
    @State private var doneHeld: [String: Date] = [:]
    /// A row's Mark as done asks what becomes of the session's helpers whose work isn't over, as
    /// the Mac's does: the session, what it asks, and whether it's Archive's.
    @State private var helpersAsk: (row: SessionRow, ask: DoneHelpersAsk, stop: Bool, cleanUp: Bool)?
    /// What a row's menu asked of a Mac and waits on its answer for, as `<what>:<key>`: asked again
    /// meanwhile, it would go twice (two approvals, two forks).
    @State private var asking: Set<String> = []
    /// The last account, place and Mac you started on, to start with again.
    @AppStorage("start.account") private var lastAccount = ""
    @AppStorage("start.place") private var lastPlace = ""
    @AppStorage("start.device") private var lastDevice = ""

    @Namespace private var pills

    /// A prompt begun and not started.
    private struct Begun: Identifiable {
        let id: UUID
        let text: String
        var photos: [AttachedImage]
        let project: String
        /// Where it was to start: the worktree or the repo picked, on this Mac.
        let device: String?
        let worktree: String?
        let repo: (project: String, repo: String)?
        /// The improving of Codealong it was for.
        let improving: UUID?

        var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    }

    enum Page: String, CaseIterable {
        case queue, sessions, prs, bots, todos

        private static let key = "page"

        /// The page the app was last on.
        static var kept: Page { UserDefaults.standard.string(forKey: key).flatMap(Page.init) ?? .queue }

        func keep() { UserDefaults.standard.set(rawValue, forKey: Self.key) }

        var title: String {
            switch self {
            case .queue: "Queue"
            case .sessions: "Sessions"
            case .prs: "PRs"
            case .bots: "Bots"
            case .todos: "Todos"
            }
        }

        var symbol: String {
            switch self {
            case .queue: "tray"
            case .sessions: "bubble.left.and.text.bubble.right"
            case .prs: "arrow.triangle.pull"
            case .bots: "cpu"
            case .todos: "checklist"
            }
        }
    }
    enum Order: String { case needs, project, recent }
    /// The PRs page's tab as it's kept (the core's `PrTab`), in the order the page shows them, which
    /// is the Mac's, as their words are (its `whose.ts`): yours first and everyone's last.
    enum PrTabPick: String, CaseIterable {
        case mine, others, all

        var tab: PrTab {
            switch self {
            case .all: .all
            case .mine: .mine
            case .others: .others
            }
        }

        var title: String {
            switch self {
            case .all: "All"
            case .mine: "Mine"
            case .others: "Others"
            }
        }

        func moves(_ m: PrMoves) -> UInt32 {
            switch self {
            case .all: m.all
            case .mine: m.mine
            case .others: m.others
            }
        }
    }

    private var query: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    /// What the list looks for: nothing while what's typed names a bot, which it goes to.
    private var searched: String { mention == nil ? query : "" }

    /// Where new work goes: the list's project, or Codealong's own while it's being improved.
    private var startProject: String { store.improving?.target.project ?? project }

    var body: some View {
        let waiting = store.queueRows(project: project)
        let firstWaiting = Array(waiting.lazy.compactMap { item -> String? in
            if case .session(let row, _) = item.row { return row.key }
            return nil
        }.prefix(2))
        let content = path.isEmpty ? listed(waiting) : coveredSessions ?? listed(waiting)
        NavigationStack(path: $path) {
            VStack(spacing: 0) {
                // The input takes the lines it needs before the list gets any: with the keyboard
                // up, an even split leaves it too short, and it scrolls its first lines away.
                header.layoutPriority(1)
                Divider()
                list(content)
                    .safeAreaBar(edge: .bottom) {
                        if !store.devices.isEmpty {
                            // The suggestions for what's typed go over the capsule, above the
                            // keyboard with it, rather than in the list it covers. While the next
                            // answer is worked out, the last one's stay (its suggestions dimmed),
                            // so the bar doesn't jump with each key.
                            VStack(spacing: 8) {
                                ListeningPill { path.append($0) }
                                CallPill { path.append($0) }
                                if let note = dictation.note {
                                    Note(text: note, symbol: "waveform").padding(.horizontal, 24)
                                }
                                StartBar(composer: $composer, project: startProject, prompt: query, suggestions: suggestions(route), stale: routedFor != query, mention: mention, duplicate: route?.duplicate, problem: problem, acting: acting, room: listHeight, attached: !photos.isEmpty || store.improving?.shot != nil, dictating: dictation.on) {
                                    // Nothing typed yet: the box is where the prompt goes.
                                    if query.isEmpty {
                                        typing = true
                                    } else {
                                        dictation.leave()
                                        Task { await start() }
                                    }
                                } suggest: { s in
                                    dictation.leave()
                                    Task { await act(s) }
                                } pick: { p in
                                    dictation.leave()
                                    // Read at once: a name that was whole already changes no words.
                                    (text, cursorTo, cursor) = (p.text, Int(p.cursor), (Int(p.cursor), p.text))
                                    typing = true
                                    readMention()
                                } hand: { bot, words in
                                    dictation.leave()
                                    Task { await hand(words, to: bot) }
                                } dictate: {
                                    dictate()
                                }
                                // Nothing goes on being written into a box you don't see.
                                .onDisappear { dictation.leave() }
                            }
                        }
                    }
                    // How tall the list is with the bar over it, above the keyboard: what the
                    // bar can take. Measured inside, the list is less what the bar covers.
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { listHeight = $0 }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: String.self) { key in destination(key) }
            .sheet(item: $snoozing) { SnoozePicker(pick: $0) }
            .sheet(item: $openDue) { todo in
                DueTodoSheet(due: todo) { path.append($0) }
            }
            // Not over one you're writing, which it would take the place of.
            .onChange(of: store.writingTodo ? nil : store.dueAsked, initial: true) { _, key in
                guard let key else { return }
                store.dueAsked = nil
                if let todo = store.dueTodo(key) { openDue = todo }
            }
            .sheet(isPresented: $showingMacs) {
                DevicesView(opening: macsOpening)
            }
            // A session started here, or a link to one, opens once its Mac lists it: at any change
            // the Macs send, since one that isn't in the list (an older or archived session)
            // changes neither its sessions nor its PRs as it comes.
            .onChange(of: store.tick) { _, _ in openListed() }
            // Asked for before there was a list, by a tap on a notification that opened the app, too.
            .onChange(of: store.openWhenListed, initial: true) { _, _ in openListed() }
            .onChange(of: store.queueAsked && !store.writingTodo, initial: true) { _, asked in if asked { showQueue() } }
            // A Focus come on narrows Queue, and a project picked before it isn't one picked past it.
            .onChange(of: store.focus, initial: true) { _, focus in
                if !focus.isEmpty, !project.isEmpty, !focus.contains(project) { project = "" }
            }
            .onChange(of: path) { _, _ in dropRowFork() }
            // The first that wait on you are the likeliest to be opened: read them ahead, so they
            // show at once. Again as they change, and once a Mac connects.
            .task(id: "\(firstWaiting)\(store.devices.filter(\.online).count)") {
                for key in firstWaiting { store.prefetch(key) }
            }
            .onChange(of: path, initial: true) { _, now in
                // Back at the list, swiping back starts again from the next session opened.
                if now.isEmpty {
                    store.backAtList()
                    coveredSessions = nil
                } else if page == .sessions, searched.isEmpty, coveredSessions == nil {
                    coveredSessions = content
                }
                // A session a search found outside the list (an older or archived one) has its
                // row read for its page while it's open.
                store.follow(now)
            }
            // Improve Codealong pressed on this or any other screen: the list takes it up. Over, or
            // cancelled, the next start isn't in Codealong's source for having been.
            .onChange(of: store.improving?.id) { _, id in
                if id != nil, let target = store.improving?.target { takeUpImprove(target) } else { composer.pick(worktree: nil) }
            }
            // Read again as the Macs and their bots change: one can go away while it's being written to.
            .onChange(of: "\(startProject)\u{1}\(text)", initial: true) { _, _ in readMention() }
            .onChange(of: store.tick) { _, _ in readMention() }
            .task(id: searched) { await searchSaid() }
            .task(id: "\(searched)\u{1}\(startProject)\u{1}\(routeDevice ?? "")\u{1}\(composer.isolatesIn)") { await suggest() }
            .onAppear {
                // Text typed for a test at launch (`QUERY=<text> scripts/run.sh`), the cursor in
                // the box as it would be, so the keyboard is up as it is while you write.
                if let q = ProcessInfo.processInfo.environment["CODEALONG_QUERY"], !q.isEmpty, text.isEmpty {
                    text = q
                    typing = true
                }
                // New worktree turned on for a test at launch (`NEW_WORKTREE=1 scripts/run.sh`).
                if ProcessInfo.processInfo.environment["CODEALONG_NEW_WORKTREE"] == "1" { composer.newWorktree = true }
            }
            // A worktree picked in one project isn't where the next project's work goes. Improving
            // Codealong, it starts in Codealong's whichever the list shows.
            .onChange(of: project) { _, _ in
                if let begun = takenUp {
                    takenUp = nil
                    pickAgain(begun)
                } else if store.improving == nil {
                    composer.pick(worktree: nil)
                }
            }
            .sensoryFeedback(.selection, trigger: project)
            .onChange(of: page) { _, now in now.keep() }
            .sensoryFeedback(.selection, trigger: page)
            .sensoryFeedback(.selection, trigger: order)
            .sensoryFeedback(.impact(weight: .light), trigger: foldedLines)
            .sensoryFeedback(.success, trigger: started)
            .modifier(DoneHelpersDialog(asked: $helpersAsk, ask: { $0.ask }) { asked, answer in markDone(asked.row, helpers: answer, stop: asked.stop, cleanUp: asked.cleanUp) })
            .asksName($renaming) { name, ask in
                if let r = renamed { act { try await store.rename(r, to: name, asked: ask) } }
            }
        }
        // Nor behind a locked screen or another app, where nothing would say it hears.
        .onChange(of: scenePhase) { _, phase in if phase == .background { dictation.leave() } }
        // Talking with the queue, over everything until it's put away, when the pill goes on with it.
        .fullScreenCover(isPresented: Binding { store.calling.showing } set: { store.calling.showing = $0 }) { TalkView() }
        .asksToCall(Calling.queueKey)
        .background { Color.clear.camera($taking) { hold($0) } }
        // What the app tells you and asks you, over whatever page or sheet is showing.
        .background { StoreAlerts() }
        // The Mac to start on and what it can start, read on the stack rather than the list,
        // whose tasks stop while a session covers it: back at the list, the chips are as they were.
        .onAppear { chooseDevice() }
        .onChange(of: store.devices.map(\.key)) { _, _ in chooseDevice() }
        // Again once the Mac connects: at launch it's chosen before it is.
        .task(id: "\(composer.device ?? "")\(mac?.online == true)") { await loadChoices() }
    }

    @ViewBuilder
    private func destination(_ key: String) -> some View {
        // A view of its own per session: going from one to another by a link keeps nothing. Next
        // puts what's next, a session or a PR, in this one's place, so Back is still this list.
        // A session a swipe slid in starts as the swipe drew it, and a PR's page with what was
        // last read of it. A PR's is `pr:` and its key. Going on from the last that waits goes to
        // the end of it.
        if key == EndView.key {
            EndView(go: goOn).id(key)
        } else if key.hasPrefix(PrView.prefix) {
            let pr = String(key.dropFirst(PrView.prefix.count))
            PrView(key: pr, kept: store.prDetails[pr], go: goOn).id(key)
        } else if key.hasPrefix(BotView.prefix) {
            // A bot's is `bot:` and its key, opened from its face; it isn't among what waits.
            BotView(key: String(key.dropFirst(BotView.prefix.count)), follow: follow).id(key)
        } else {
            // Swapped for another in its own place, the pages under it stay (a move's copy).
            SessionView(key: key, opening: store.slidIn.flatMap { $0.key == key ? $0.opening : nil }, go: goOn, follow: follow, swap: { next in
                if store.cameByQueue(key) { store.openedInQueue(next) }
                if let at = path.lastIndex(of: key) { path[at] = next } else { path = [next] }
            }).id(key)
        }
    }

    /// Opens a session a link on this page names, over it.
    private func follow(_ next: String) {
        store.openedByLink(next)
        path.append(next)
    }

    /// Goes on to `next`, or back to it, in this one's place.
    private func goOn(to next: String) {
        store.openedInQueue(next)
        path = [next]
    }

    /// Asks a Mac for something from a row's menu, saying what went wrong if it didn't go.
    private func act(_ ask: @escaping () async throws -> Void) {
        Task {
            do { try await ask() } catch { store.notice = words(error) }
        }
    }

    /// Asks as `act` does, but not again while the same ask (`what`) waits on its Mac's answer.
    private func actOnce(_ what: String, _ ask: @escaping () async throws -> Void) {
        guard asking.insert(what).inserted else { return }
        act {
            defer { asking.remove(what) }
            try await ask()
        }
    }

    // MARK: The input

    private var header: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                pageMenu
                Spacer(minLength: 0)
                // Offered where there's something to go through, and while it's on, to go back to it.
                if page == .queue, store.calling.on?.queue == true || !store.queueRows(project: project).isEmpty {
                    let talking = store.calling.on?.queue == true
                    Button { talk() } label: {
                        Image(systemName: "waveform")
                            .font(.body.weight(.medium))
                            .symbolEffect(.variableColor.iterative, isActive: store.calling.looking == Calling.queueKey)
                            .frame(width: 36, height: 32)
                    }
                    .buttonStyle(.glass)
                    .tint(talking ? .green : nil)
                    .accessibilityLabel(talking ? "Talking with your queue" : "Talk with your queue")
                }
                ImproveButton(glass: true)
                Button { showingMacs = true } label: {
                    Image(systemName: "laptopcomputer")
                        .font(.body.weight(.medium))
                        .frame(width: 36, height: 32)
                }
                .buttonStyle(.glass)
                .tint(macsNeedAttention ? .orange : nil)
                .accessibilityLabel("Macs")
            }
            // Its top is the field's: a field of several lines reports its baseline below its words.
            HStack(alignment: .top, spacing: 8) {
                // Photos go with what starts from here, as the reply box's + adds them to a reply.
                if !store.devices.isEmpty {
                    AttachMenu(library: { picking = true }, camera: { taking = true }) {
                        // A line of the field's font, so it sits on the field's first line.
                        Text(Image(systemName: "plus"))
                            .font(.title3.weight(.medium))
                            .foregroundStyle(.secondary)
                            .contentShape(.rect.inset(by: -8))
                    }
                    .disabled(acting)
                    .accessibilityLabel("Attach photos")
                    .accessibilityHint("They go with the session you start")
                }
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    let placeholder = store.improving == nil ? "Search or prompt…" : "Describe how to improve Codealong…"
                    ZStack(alignment: .topLeading) {
                        if text.isEmpty {
                            Text(placeholder)
                                .font(.title3)
                                .foregroundStyle(.tertiary)
                                .allowsHitTesting(false)
                                .accessibilityHidden(true)
                        }
                        // A copied image pasted here goes with the session, as a photo picked with + does.
                        let box = writing
                        WritingField(text: $text, focused: $typing, label: placeholder, style: .title3, pasted: store.devices.isEmpty || acting ? nil : { data in
                            if let data { hold(data, for: box) } else { problem = "The image you copied couldn't be read." }
                        }, reading: $loadingPhotos, cursor: { at, words in
                            // Only a name being typed goes by it.
                            guard words.contains("@") else { return }
                            cursor = (at, words)
                            if words == text { readMention() }
                        }, cursorTo: $cursorTo)
                    }
                    if !text.isEmpty {
                        Button {
                            text = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.tertiary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Clear")
                    }
                }
            }
            if !photos.isEmpty {
                AttachedRow(images: photos) { id in
                    withAnimation(.snappy) { photos.removeAll { $0.id == id } }
                }
                .disabled(acting)
            }
            if let improving = store.improving {
                ImproveStrip(improving: improving)
                    .padding(.top, 2)
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .padding(.bottom, 12)
        .photosPicker(isPresented: $picking, selection: $picked, maxSelectionCount: 6, matching: .images)
        .onChange(of: picked) { _, items in
            guard !items.isEmpty else { return }
            picked = []
            loadingPhotos += items.count
            let prompt = writing
            // One after another, so they're in the prompt as they were picked.
            Task {
                for item in items {
                    let data = try? await item.loadTransferable(type: Data.self)
                    loadingPhotos -= 1
                    if let data { hold(data, for: prompt) } else { problem = "That photo couldn't be read from your library." }
                }
            }
        }
    }

    /// The prompt `box` with the words `asked` went to its Mac, with its photos: it leaves the box,
    /// or what was set aside meanwhile. Words written since didn't go, so they stay.
    private func went(_ asked: String, from box: UUID) {
        setAside.removeAll { $0.id == box && $0.words == asked }
        if let at = setAside.firstIndex(where: { $0.id == box }) { setAside[at].photos = [] }
        guard writing == box else { return }
        if query == asked { text = "" }
        photos = []
    }

    /// Holds a photo, picked or pasted, for the prompt in the box, or for the one it was picked
    /// for, set aside since.
    private func hold(_ data: Data, for prompt: UUID? = nil) {
        if let image = AttachedImage.held(data) {
            if let at = setAside.firstIndex(where: { $0.id == prompt }) {
                setAside[at].photos.append(image)
            } else if prompt == nil || prompt == writing {
                withAnimation(.snappy) { photos.append(image) }
            }
        } else {
            problem = "That isn't an image."
        }
    }

    /// The page, and the choices for that page.
    private var pageMenu: some View {
        let reviews = reviewCount
        return Menu {
            Picker("Page", selection: animated($page)) {
                ForEach(Page.allCases, id: \.self) { choice in
                    Label {
                        Text(choice.title)
                        if choice == .prs && reviews > 0 { Text("\(reviews) waiting on your review") }
                    } icon: {
                        Image(systemName: choice.symbol)
                    }
                    .tag(choice)
                }
            }
            .pickerStyle(.inline)
            if page == .sessions {
                Section("Order") {
                    Picker("Order", selection: animated($order)) {
                        Label("Recent", systemImage: "clock").tag(Order.recent)
                        Label("By project", systemImage: "folder").tag(Order.project)
                        Label("Needs you first", systemImage: "bell").tag(Order.needs)
                    }
                    .pickerStyle(.inline)
                }
            } else if page == .prs && store.github.count > 1 {
                // Macs signed in as other accounts, a bot's say: which ones are you.
                Section("Your GitHub accounts") {
                    ForEach(store.github, id: \.login) { a in
                        Toggle(isOn: Binding(get: { a.yours }, set: { on in withAnimation(.smooth) { store.setYours(a.login, on) } })) {
                            Text(a.login)
                            Text(a.macs.formatted(.list(type: .and)))
                        }
                        .disabled(a.yours && store.github.filter(\.yours).count == 1)
                    }
                }
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: page.symbol)
                    .font(.subheadline)
                Text(page.title)
                    .font(.subheadline.weight(.semibold))
                    .contentTransition(.interpolate)
                // Reviews waiting on you, while the PRs that list them are out of sight.
                if page != .prs && reviews > 0 {
                    Text(verbatim: "\(reviews)")
                        .font(.caption2.weight(.bold))
                        .monospacedDigit()
                        .foregroundStyle(.white)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(.orange, in: .capsule)
                }
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(.fill.tertiary, in: .rect(cornerRadius: 10))
            .foregroundStyle(.primary)
        }
        .tint(.primary)
        .accessibilityLabel(page != .prs && reviews > 0 ? "\(page.title), \(reviews == 1 ? "a PR waits" : "\(reviews) PRs wait") on your review" : page.title)
        .accessibilityHint("Switches between the queue, sessions, PRs, bots and todos")
    }

    /// A binding whose changes animate, so a menu's pick moves the list rather than swapping it.
    private func animated<T>(_ binding: Binding<T>) -> Binding<T> {
        Binding(get: { binding.wrappedValue }, set: { v in withAnimation(.smooth) { binding.wrappedValue = v } })
    }

    /// A worktree's ✎ in the list by project: the start bar goes to it, and the input asks for
    /// the work.
    private func startIn(_ worktree: Worktree) {
        composer.device = worktree.device
        composer.pick(worktree: worktree.id)
        typing = true
    }

    // MARK: The list

    @ViewBuilder
    private func list(_ content: Listed) -> some View {
        if case .todos = content, !store.devices.isEmpty {
            TodosView(project: project, open: { path.append($0) }) { names in
                listHeader(names)
            }
        } else {
            feedList(content)
        }
    }

    @ViewBuilder
    private func listHeader(_ names: [String]) -> some View {
        if !store.devices.isEmpty {
            pillsRow(names)
        }
        if query.isEmpty, photos.isEmpty, let begun {
            HStack(spacing: 6) {
                Label(begun.words.isEmpty ? "Your photos" : begun.words, systemImage: "square.and.pencil")
                    .lineLimit(1)
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
                Button("Go on") { withAnimation(.snappy) { takeUp(begun) } }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Go on with your prompt")
                    // One still loading is for this prompt, or for the box this takes.
                    .disabled(loadingPhotos > 0)
            }
            .font(.footnote)
            .listRowSeparator(.hidden)
        }
        // Queue is short of what a Focus leaves out, so it says so.
        if page == .queue, searched.isEmpty, project.isEmpty, !store.focus.isEmpty {
            HStack(spacing: 6) {
                Label("Your Focus shows only \(store.focus.map(projectTitle).formatted())", systemImage: "moon.fill")
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
                Button("Show all") { withAnimation(.snappy) { store.showAllProjects() } }
                    .buttonStyle(.borderless)
            }
            .font(.footnote)
            .listRowSeparator(.hidden)
        }
        // A Mac that dropped this phone still shows what it last sent, so say why it's old.
        if !forgotten.isEmpty {
            Button { showingMacs = true } label: {
                Label("\(forgotten.map { Names.short($0.name) }.formatted()) no longer has this phone linked. Link again", systemImage: "exclamationmark.triangle.fill")
                    .font(.subheadline)
                    .foregroundStyle(.orange)
            }
            .listRowSeparator(.hidden)
        }
    }

    private func feedList(_ content: Listed) -> some View {
        let suggested = routedFor == query ? suggestions(route) : []
        return List {
            listHeader(projects(for: content))
            if !store.devices.isEmpty {
                notes(content, suggested: suggested)
            }
            switch content {
            case let .quick(quick):
                quickSections(quick)
            case let .projects(leads, groups):
                leadSections(leads)
                projectSections(groups)
            case let .recent(leads, rows):
                leadSections(leads)
                if !rows.isEmpty {
                    Section {
                        ForEach(rows, id: \.key) { sessionRow($0) }
                    } header: {
                        GroupHeading(title: "Recent", count: rows.count)
                    }
                }
            case let .prs(page):
                prTabsRow(page.moves)
                prSections(page.sections)
            case let .bots(list):
                ForEach(list.bots, id: \.key) { bot in
                    NavigationLink(value: BotView.prefix + bot.key) {
                        BotHeader(bot: bot, compact: true)
                    }
                }
                ForEach(list.rows, id: \.key) { sessionRow($0) }
            case .todos:
                EmptyView()
            }
        }
        .listStyle(.plain)
        .contentMargins(.top, 4, for: .scrollContent)
        // Dragging the list puts the keyboard away, so what it covers can be reached. (Interactively,
        // it went only once the drag reached the keyboard, past the start bar, which a drag on the
        // little of the list left over it rarely did.)
        .scrollDismissesKeyboard(.immediately)
        .overlay { emptyState(content) }
        // Rows that come, go or move as the Macs report animate there, as a pick of yours does.
        .animation(.snappy, value: content.ids)
    }

    /// The sessions By project and Recent lead with apart from the rest: the orchestrators', then
    /// the ones hearing a meeting, then the pinned ones.
    private struct Leads {
        /// The bots the Macs share, whose faces lead the list.
        var bots: [BotRow]
        var orchestrators: [SessionRow]
        var listening: [SessionRow]
        var pinned: [SessionRow]

        /// What they list, by their keys in the list's path: a bot's face by its page's.
        var keys: [String] { bots.map { BotView.prefix + $0.key } + (orchestrators + listening + pinned).flatMap(\.listIDs) }
    }

    /// What the list shows now: the core's lists for the page, the order and what's typed.
    private enum Listed {
        case quick(QuickList)
        /// The sessions that lead apart, and the rest by project.
        case projects(Leads, [ProjectGroup])
        case recent(Leads, [SessionRow])
        case prs(PrPage)
        case bots(BotPage)
        case todos

        var ids: [String] {
            switch self {
            case let .quick(q): q.sections.flatMap { $0.rows.flatMap(\.listIDs) }
            case let .projects(leads, p): leads.keys + p.flatMap { $0.worktrees.flatMap { [$0.id] + $0.sessions.flatMap(\.listIDs) } }
            case let .recent(leads, r): leads.keys + r.flatMap(\.listIDs)
            case let .prs(p): p.sections.flatMap { $0.rows.map(\.key) }
            case let .bots(list): list.bots.map { BotView.prefix + $0.key } + list.rows.map(\.key)
            case .todos: []
            }
        }

        var isEmpty: Bool { ids.isEmpty }
    }

    /// Typed words search, whatever the page; with none, the page in its order.
    private func listed(_ waiting: [(place: QueuePlace, row: QuickRow)]) -> Listed {
        if !searched.isEmpty {
            return .quick(store.quick(project: project, query: searched, said: said, ranked: routedFor == searched ? route?.ranked ?? [] : [], archived: withArchived))
        }
        switch page {
        case .queue: return .quick(queueList(waiting))
        case .prs: return .prs(store.prList(project: project, tab: prTab.tab))
        case .bots: return .bots(store.botList(project: project))
        case .todos: return .todos
        case .sessions: break
        }
        switch order {
        case .needs: return .quick(store.quick(project: project, query: "", said: [], ranked: []))
        case .project: return .projects(leads, store.byProject(project: project))
        case .recent: return .recent(leads, store.recent(project: project))
        }
    }

    /// Give the swipe queue headings without changing its order. A helper with a question opens
    /// directly here, even when its parent is working or pinned in Sessions.
    private func queueList(_ waiting: [(place: QueuePlace, row: QuickRow)]) -> QuickList {
        let sections = queueSections(places: waiting.map(\.place)).map { section in
            let rows = section.indices.map { waiting[Int($0)].row }
            return QuickSection(group: section.group, count: UInt32(rows.count), rows: rows)
        }
        let working = waiting.isEmpty ? store.workingCount(project: project) : 0
        return QuickList(sections: sections, nothingWaits: waiting.isEmpty, working: working, archivedFound: 0)
    }

    /// Talks with what Queue shows, from its button, Siri or Control Center: the project picked, or
    /// with none, those the Focus on leaves in. What a session hears isn't cut off unasked.
    private func talk() {
        guard store.listening.on == nil else { return store.notice = "A session is listening through this phone. Stop that first." }
        dictation.leave()
        Task { await store.calling.startWithQueue(project.isEmpty ? store.focus : [project]) }
    }

    /// Speaks the prompt into the box, or stops: what it's for is suggested as it's heard, a session
    /// that has it already or a new one, as for one typed.
    private func dictate() {
        Task {
            if dictation.on { return await dictation.stop() }
            guard store.calling.on == nil else { return store.notice = "You're talking with \(store.calling.on?.name ?? "one"), which has the microphone. End that first." }
            typing = false
            await dictation.start(into: $text, hints: store.listeningHints("")) { store.notice = $0 }
        }
    }

    /// The projects as pills that scroll sideways, the one picked lit, the light sliding over as
    /// you pick another.
    private func pillsRow(_ names: [String]) -> some View {
        let projects = project.isEmpty || names.contains(project) ? names : [project] + names
        return ScrollView(.horizontal) {
            HStack(spacing: 4) {
                pill("All", value: "")
                ForEach(projects, id: \.self) { name in
                    pill(projectTitle(name), value: name)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 2)
        }
        .scrollIndicators(.hidden)
        .listRowInsets(EdgeInsets())
        .listRowSeparator(.hidden)
        .listRowBackground(Color.clear)
    }

    private func pill(_ title: String, value: String) -> some View {
        let on = project == value
        return Button {
            withAnimation(.snappy) { project = value }
        } label: {
            Text(title)
                .font(.subheadline.weight(on ? .semibold : .regular))
                .foregroundStyle(on ? .primary : .secondary)
                .padding(.horizontal, 14)
                .frame(height: 34)
                .background {
                    if on {
                        Capsule()
                            .fill(.fill.secondary)
                            .matchedGeometryEffect(id: "pill", in: pills)
                    }
                }
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    @ViewBuilder
    private func notes(_ content: Listed, suggested: [Suggestion]) -> some View {
        Group {
            if page == .queue, searched.isEmpty, case let .quick(quick) = content, quick.nothingWaits {
                Note(text: "Nothing needs you\(quick.working > 0 ? " · \(quick.working) working" : "").")
            }
            if routing {
                Note(text: "Working out where this goes…", symbol: "sparkles")
            }
            if let routeProblem, !searched.isEmpty {
                Note(text: "Couldn’t suggest where this goes: \(routeProblem)")
            }
            // Archived sessions match where no other session does: a tap lists them.
            if case let .quick(quick) = content, !searched.isEmpty, !withArchived, quick.archivedFound > 0, !quick.sections.contains(where: { $0.group == .sessions }) {
                let n = Int(quick.archivedFound)
                Button { listArchived(true) } label: {
                    let archived = n == 1 ? "1 archived \(content.isEmpty ? "session does" : "one does")" : "\(n) archived \(content.isEmpty ? "sessions do" : "ones do")"
                    Text("\(content.isEmpty ? "No sessions or PRs match" : "No session matches"), but \(archived). \(Text(n == 1 ? "Show it" : "Show them").foregroundStyle(.tint))")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
            } else if !searched.isEmpty && content.isEmpty && suggested.isEmpty && !routing && !saidBuilding {
                Note(text: "No sessions or PRs match. Start a session with this prompt below.")
            }
            if !searched.isEmpty && saidBuilding {
                Note(text: "Still reading what recent sessions said, so more may match in a moment.")
            }
        }
        .listRowSeparator(.hidden)
    }

    @ViewBuilder
    private func quickSections(_ quick: QuickList) -> some View {
        ForEach(quick.sections, id: \.group) { section in
            // Pinned's snoozed ones are out of sight until asked for, as in By project; a search
            // lists them, as the Mac's does.
            let asleep = section.group == .pinned && searched.isEmpty ? Set(asleepPins(rows: section.rows.compactMap { if case let .session(r, _) = $0 { r } else { nil } })) : []
            Section {
                ForEach(section.rows.filter { snoozedPinsShown || asleep.isEmpty || !asleep.contains($0.id) }, id: \.id) { row in
                    switch row {
                    case let .session(r, hit): sessionRow(r, said: hit)
                    case let .pr(pr): prRow(pr)
                    case let .todo(todo): dueRow(todo)
                    }
                }
            } header: {
                HStack {
                    GroupHeading(title: section.group.title, count: Int(section.count), symbol: section.group.symbol)
                    if !asleep.isEmpty {
                        Spacer()
                        snoozedToggle(count: asleep.count, shown: $snoozedPinsShown)
                    }
                    if section.group == .sessions && (withArchived || quick.archivedFound > 0) {
                        Spacer()
                        archivedToggle(found: Int(quick.archivedFound))
                    }
                }
            }
        }
    }

    /// Under the sessions a search finds: archived ones listed too, or left out, from now on, as
    /// the Mac's quick panel's Archived box does it. Lit and checked while they're listed; how many
    /// the words find either way.
    private func archivedToggle(found: Int) -> some View {
        Button { listArchived(!withArchived) } label: {
            HStack(spacing: 4) {
                Image(systemName: withArchived ? "checkmark" : "archivebox")
                Text("Archived")
                if found > 0 {
                    Text("\(found)").monospacedDigit()
                }
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(withArchived ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .padding(.horizontal, 10)
            .frame(minHeight: 28)
            .background(withArchived ? AnyShapeStyle(.tint.opacity(0.18)) : AnyShapeStyle(.fill.tertiary), in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(found == 1 ? "Archived, 1 session" : "Archived, \(found) sessions")
        .accessibilityValue(withArchived ? "Listed" : "Left out")
        .accessibilityAddTraits(withArchived ? .isSelected : [])
        .accessibilityHint(withArchived ? "Leaves archived sessions out of searches" : "Lists archived sessions in searches")
    }

    private func listArchived(_ on: Bool) {
        withAnimation(.snappy) { withArchived = on }
    }

    private var leads: Leads {
        let bots = store.botLeads(project: project)
        return Leads(bots: bots.bots, orchestrators: bots.rows, listening: store.listening(project: project), pinned: store.pinned(project: project))
    }

    @ViewBuilder
    private func leadSections(_ leads: Leads) -> some View {
        orchestratorSection(leads.orchestrators, faces: leads.bots)
        listeningSection(leads.listening)
        pinnedSection(leads.pinned)
    }

    /// The orchestrators' sessions, leading By project and Recent above everything, as they lead
    /// the Mac's Sessions: each keeps watch over the sessions of a project, or of every project
    /// without one of its own, and is never listed among them. The sessions bots keep going lead
    /// them, and the heading says Bots once one is there, as the Mac's does. A Mac that shares its
    /// bots has their faces lead the section, as its band of faces leads its Sessions, a tap on
    /// one opening its page; of those bots, only the active ones' sessions are listed in rows under
    /// them (the core's `orchestrators`).
    @ViewBuilder
    private func orchestratorSection(_ rows: [SessionRow], faces: [BotRow]) -> some View {
        if !rows.isEmpty || !faces.isEmpty {
            let bots = !faces.isEmpty || rows.contains { $0.bot != nil }
            // Each bot once: a face, and a row only for one whose bot has no face.
            let count = faces.count + rows.filter { r in !faces.contains { $0.session == r.key } }.count
            Section {
                if !faces.isEmpty {
                    BotFaces(bots: faces) { path.append(BotView.prefix + $0.key) }
                        .listRowInsets(EdgeInsets(top: 6, leading: 0, bottom: 6, trailing: 0))
                }
                ForEach(rows, id: \.key) { sessionRow($0) }
            } header: {
                if bots {
                    GroupHeading(title: count == 1 ? "Bot" : "Bots", count: count, symbol: Page.bots.symbol)
                } else {
                    GroupHeading(title: rows.count == 1 ? "Orchestrator" : "Orchestrators", count: rows.count, symbol: "safari")
                }
            }
        }
    }

    /// The sessions hearing a meeting now, leading By project and Recent above the pinned ones as
    /// they lead the rest.
    @ViewBuilder
    private func listeningSection(_ rows: [SessionRow]) -> some View {
        if !rows.isEmpty {
            Section {
                ForEach(rows, id: \.key) { sessionRow($0) }
            } header: {
                GroupHeading(title: QuickGroup.listening.title, count: rows.count, symbol: QuickGroup.listening.symbol)
            }
        }
    }

    /// The sessions pinned on their Macs, leading By project and Recent as they lead the rest. A
    /// snoozed one is out of sight there until Show N snoozed lists it, the heading counting it.
    @ViewBuilder
    private func pinnedSection(_ rows: [SessionRow]) -> some View {
        if !rows.isEmpty {
            let asleep = Set(asleepPins(rows: rows))
            Section {
                ForEach(rows.filter { snoozedPinsShown || !asleep.contains($0.key) }, id: \.key) { sessionRow($0) }
            } header: {
                HStack {
                    GroupHeading(title: "Pinned", count: rows.count, symbol: "pin.fill")
                    if !asleep.isEmpty {
                        Spacer()
                        snoozedToggle(count: asleep.count, shown: $snoozedPinsShown)
                    }
                }
            }
        }
    }

    /// Beside Pinned's heading while pins are snoozed: lists them in their places, or puts them out
    /// of sight again, as the Mac's Show N snoozed does.
    private func snoozedToggle(count: Int, shown: Binding<Bool>) -> some View {
        Button {
            withAnimation(.snappy) { shown.wrappedValue.toggle() }
        } label: {
            Text(shown.wrappedValue ? "Hide snoozed" : "Show \(count) snoozed")
                .font(.caption.weight(.semibold))
                .frame(minHeight: 28)
                .contentShape(.rect)
        }
        .buttonStyle(.borderless)
        .accessibilityHint(shown.wrappedValue ? "Puts the snoozed pins out of sight until they're back" : "Lists the snoozed pins in their places")
    }

    // MARK: By project

    private var folded: Set<String> {
        Set(foldedLines.split(separator: "\n").map(String.init))
    }

    private func toggleFold(_ id: String) {
        var now = folded
        if now.contains(id) { now.remove(id) } else { now.insert(id) }
        withAnimation(.snappy) { foldedLines = now.sorted().joined(separator: "\n") }
    }

    @ViewBuilder
    private func projectSections(_ groups: [ProjectGroup]) -> some View {
        let folded = folded
        ForEach(groups, id: \.project) { p in
            Section {
                ForEach(p.worktrees, id: \.id) { w in
                    worktreeRow(w, folded: folded.contains(w.id))
                    if !folded.contains(w.id) {
                        ForEach(w.sessions, id: \.key) { s in
                            sessionRow(s, compact: true)
                        }
                    }
                }
            } header: {
                GroupHeading(title: p.project == "Elsewhere" ? "No project" : p.project, count: p.worktrees.reduce(0) { $0 + $1.sessions.count })
            }
        }
    }

    /// A worktree's row: a tap folds its sessions away or brings them back; its PR's badge opens
    /// that, and its ✎ points the start bar at it.
    private func worktreeRow(_ w: WorktreeGroup, folded: Bool) -> some View {
        HStack(spacing: 6) {
            Button { toggleFold(w.id) } label: {
                HStack(spacing: 10) {
                    Image(systemName: "folder")
                        .font(.body)
                        .foregroundStyle(.secondary)
                        .frame(width: 24)
                    let name = Text(w.name).font(.headline).lineLimit(1)
                    if let branch = w.branch, branch != w.name {
                        // Its branch gives way to its name, and goes where too little of it would
                        // show to read.
                        ViewThatFits(in: .horizontal) {
                            HStack(spacing: 10) {
                                name.fixedSize()
                                Text(branch)
                                    .font(.footnote.monospaced())
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .frame(minWidth: 50, idealWidth: 50, alignment: .leading)
                            }
                            name
                        }
                    } else {
                        name
                    }
                    if store.devices.count > 1 {
                        Text(Names.short(w.deviceName))
                            .font(.footnote)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    if folded {
                        Text("\(w.sessions.count)")
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .transition(.opacity)
                    }
                }
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(w.name), \(w.sessions.count) sessions")
            .accessibilityValue(folded ? "Folded" : "Open")
            .accessibilityHint(folded ? "Shows its sessions" : "Folds its sessions away")
            if let its = w.pr, let pr = store.pr(its.key) {
                Button { openPr(its) } label: {
                    PrBadge(pr: pr)
                        .frame(minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityHint("Opens the PR")
            }
            // Past the PR, so the chevrons line up down the list whichever have one.
            Button { toggleFold(w.id) } label: {
                Image(systemName: "chevron.down")
                    .font(.caption.weight(.bold))
                    .foregroundStyle(.tertiary)
                    .rotationEffect(.degrees(folded ? -90 : 0))
                    .frame(minWidth: 24, minHeight: 44)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHidden(true)
            if let worktree = w.worktree {
                Button { startIn(worktree) } label: {
                    Image(systemName: "square.and.pencil")
                        .font(.body)
                        .foregroundStyle(.secondary)
                        .frame(width: 44, height: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Start a session in \(w.name)")
            }
        }
        .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 6))
        .listRowSeparator(.hidden)
    }

    // MARK: PRs

    /// The PRs page's tabs, as the Mac's PRs view has them over its list: yours, others' or
    /// all the PRs, each counting the PRs in it that are your move.
    private func prTabsRow(_ moves: PrMoves) -> some View {
        Picker("Whose PRs", selection: animated($prTab)) {
            ForEach(PrTabPick.allCases, id: \.self) { t in
                let n = t.moves(moves)
                Text(n > 0 ? "\(t.title) \(n)" : t.title)
                    .accessibilityLabel(n > 0 ? "\(t.title), \(n == 1 ? "1 is" : "\(n) are") your move" : t.title)
                    .tag(t)
            }
        }
        .pickerStyle(.segmented)
        .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 4, trailing: 16))
        .listRowSeparator(.hidden)
        .listRowBackground(Color.clear)
    }

    @ViewBuilder
    private func prSections(_ sections: [PrSection]) -> some View {
        ForEach(sections, id: \.group) { s in
            // A pinned PR whose review or merge you snoozed is out of sight until asked for.
            let asleep = s.group == .pinned ? Set(asleepPrPins(rows: s.rows)) : []
            Section {
                if !asleep.isEmpty && !snoozedPrPinsShown {
                    ForEach(s.rows.filter { !asleep.contains($0.key) }, id: \.key) { prRow($0) }
                } else if s.group == .done && !showingDone {
                    Button { withAnimation(.snappy) { showingDone = true } } label: {
                        HStack {
                            Text("Show \(s.rows.count) merged or closed")
                                .foregroundStyle(.secondary)
                            Spacer()
                            Image(systemName: "chevron.down")
                                .font(.caption.weight(.bold))
                                .foregroundStyle(.tertiary)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                } else {
                    ForEach(s.rows, id: \.key) { prRow($0) }
                }
            } header: {
                HStack {
                    GroupHeading(title: s.group.title, count: s.rows.count, symbol: s.group == .pinned ? "pin.fill" : nil)
                    if !asleep.isEmpty {
                        Spacer()
                        snoozedToggle(count: asleep.count, shown: $snoozedPrPinsShown)
                    }
                }
            }
        }
    }

    /// How many PRs wait on your review, for the menu.
    /// The reviews that wait on you, pinned ones too, which the list puts with the pinned.
    private var reviewCount: Int {
        store.prList(project: project, tab: .all).sections.flatMap(\.rows).filter(\.waits).count
    }

    // MARK: Rows

    /// Each helper has a tap, menu and swipes of its own. The disclosure only changes which
    /// finished helpers are in sight, so a question can never fold away with them.
    @ViewBuilder
    private func sessionRow(_ r: SessionRow, said hit: SaidHit? = nil, compact: Bool = false) -> some View {
        let insets = EdgeInsets(top: 0, leading: compact ? 48 : 16, bottom: 0, trailing: 16)
        sessionButton(r, said: hit, compact: compact)
            .listRowInsets(compact ? insets : nil)
            .listRowSeparator(r.helpers.isEmpty ? .automatic : .hidden, edges: .bottom)
        if !r.helpers.isEmpty {
            let expanded = expandedHelpers.contains(r.key)
            let branches = HelperBranch.branches(r.helpers, expanded: expanded)
            let count = r.helpers.count(where: \.folded)
            ForEach(branches) { branch in
                sessionButton(branch.line.row, compact: true, branch: branch)
                    .listRowInsets(insets)
                    .listRowBackground(branch.thread().padding(.leading, insets.leading))
                    .accessibilityHint("Opens the helper’s conversation")
                    .alignmentGuide(.listRowSeparatorLeading) { _ in 20 }
                    .listRowSeparator(.hidden, edges: .top)
                    .listRowSeparator(count == 0 && branches.last?.id == branch.id ? .automatic : .hidden, edges: .bottom)
            }
            if count > 0 {
                Button {
                    withAnimation(.snappy) {
                        if expanded { expandedHelpers.remove(r.key) } else { expandedHelpers.insert(r.key) }
                    }
                } label: {
                    HStack(spacing: 7) {
                        Image(systemName: expanded ? "chevron.up" : "chevron.down")
                            .font(.caption2.weight(.bold))
                            .accessibilityHidden(true)
                        Text(expanded ? (count == 1 ? "Hide finished helper" : "Hide finished helpers") :
                                (count == 1 ? "Show 1 finished helper" : "Show \(count) finished helpers"))
                            .font(.subheadline.weight(.medium))
                    }
                    .padding(.leading, 40)
                    .foregroundStyle(Color.accentColor)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(.rect)
                }
                .listRowInsets(insets)
                .alignmentGuide(.listRowSeparatorLeading) { _ in 20 }
                .listRowSeparator(.hidden, edges: .top)
            }
        }
    }

    /// A session's row: a tap opens it; its menu and swipes are a session's right-click menu on
    /// the Mac.
    private func sessionButton(_ r: SessionRow, said hit: SaidHit? = nil, compact: Bool = false, branch: HelperBranch? = nil) -> some View {
        // A compact one that isn't a helper's is under its worktree's heading.
        let prs = branch != nil ? [] : store.prs(of: compact ? r.prsInWorktree : r.rowPrs)
        return Button {
            if page == .queue, searched.isEmpty { store.openedInQueue(r.key) }
            path.append(r.key)
        } label: {
            QuickSessionRow(row: r, said: hit, words: matching, showDevice: store.devices.count > 1, showProject: project.isEmpty, compact: compact, helper: branch?.line, prs: prs)
                .padding(.leading, branch?.inset ?? 0)
                .frame(minHeight: branch == nil ? nil : 44)
                .contentShape(.rect)
        }
        .tint(.primary)
        .contextMenu { sessionMenu(r) }
        .swipeActions(edge: .trailing) {
            if r.archived {
                Button("Unarchive", systemImage: "tray.and.arrow.up") { act { try await store.unarchive(r.key) } }
                    .tint(.gray)
            } else if !r.keptByOrchestrator {
                // A session an orchestrator keeps going itself isn't archived: its next look would
                // start another. Its bot's is, as any bot's.
                Button("Archive", systemImage: "archivebox") { archive(r) }
                    .tint(.gray)
            }
        }
        .swipeActions(edge: .leading) {
            if r.status == .unread {
                Button("Seen", systemImage: "checkmark") { store.markSeen(r.key) }
                    .tint(.accentColor)
            }
        }
    }

    /// A PR's row: a tap opens it here, or on GitHub when its Mac can't read it there.
    private func prRow(_ pr: PrRow) -> some View {
        Button {
            if !pr.slug.isEmpty {
                path.append(PrView.prefix + pr.key)
            } else if let url = URL(string: pr.url) {
                openURL(url)
            }
        } label: {
            QuickPrRow(pr: pr, words: matching)
                .contentShape(.rect)
        }
        .tint(.primary)
        .contextMenu { prMenu(pr) }
    }

    private func dueRow(_ todo: DueRow) -> some View {
        Button { openDue = todo } label: {
            QuickDueRow(todo: todo).contentShape(.rect)
        }
        .tint(.primary)
    }

    /// A session's menu, in the order of its right-click menu on the Mac, less what a phone can't
    /// do: opening its PR and starting from it; what it is to you; copying it.
    @ViewBuilder
    private func sessionMenu(_ r: SessionRow) -> some View {
        // Renaming it and marking it done wait on its Mac, so they need it connected; forking it
        // needs remote control on there too.
        let online = store.devices.contains { $0.key == r.device && $0.online }
        Section {
            OpenPrs(prs: r.rowPrs, open: openPr)
            if let worktree = store.worktrees(r.device).first(where: { $0.id == r.worktreeId }) {
                Button("New session here…", systemImage: "square.and.pencil") { startIn(worktree) }
            }
            if r.fork != .notOffered {
                Button("Fork", systemImage: "arrow.triangle.branch") { fork(r) }
                    .disabled(store.cannotReach(r) != nil || asking.contains("fork:" + r.key))
            }
        }
        Section {
            // Where its harness keeps a name Codealong can set, as the Mac's menu offers it.
            if let ask = r.rename {
                Button("Rename…", systemImage: "pencil") {
                    renamed = r.key
                    renaming = Renaming(ask)
                }
                .disabled(!online)
            }
            if r.seenable {
                Button("Mark as seen", systemImage: "eye") { store.markSeen(r.key) }
            }
            if r.unreadable {
                Button("Mark as unread", systemImage: "envelope.badge") { act { try await store.markUnread(r.key) } }
            }
            // Pinned on its Mac, which lists it first there and here. An archived one is in no list
            // to lead or wait in: unarchived, it can be. An orchestrator's session is neither
            // pinned, snoozed, marked done nor archived, as its Mac's menu has it: it leads the
            // list on its own and is quiet unless it asks you something, and marked done or
            // archived its next look would only start another. Turning it off is its Mac's.
            let orchestrating = r.orchestrator != nil
            if !r.archived, !orchestrating {
                Button(r.pinned == nil ? "Pin" : "Unpin", systemImage: r.pinned == nil ? "pin" : "pin.slash") {
                    act { try await store.pin(r.key, r.pinned == nil) }
                }
            }
            if !r.archived {
                Button(r.outOfLine ? "Back in line" : "Move to top", systemImage: r.outOfLine ? "arrow.uturn.down" : "arrow.up.to.line") {
                    act { try await store.raise(r.key, !r.outOfLine) }
                }
                .disabled(!online)
                // Its agent's word, which you can only clear: yours is Loud.
                if r.clearsUrgent {
                    Toggle("Urgent", systemImage: "light.beacon.max", isOn: Binding(get: { true }, set: { _ in act { try await store.clearUrgent(r.key) } }))
                        .disabled(!online)
                }
            }
            if !r.archived, !orchestrating {
                Menu("Snooze", systemImage: "moon.zzz") {
                    // Auto snooze first and apart, as on the Mac (0.38 and later); from a Mac
                    // before, the time its limit lifts (or until its account has room), or its
                    // last reply says the work goes on.
                    if let auto = store.autoSnooze(r.key) {
                        Section {
                            Button {
                                // Picked again as it's pressed, from now, rather than when the menu was
                                // drawn; none where Auto no longer applies.
                                guard let now = store.autoSnooze(r.key) else { return }
                                act { try await store.snooze(r.key, until: Date(ms: now.until), wake: now.wake) }
                            } label: {
                                Text(Snooze.auto(auto))
                                Text(auto.why)
                            }
                        }
                    } else if let suggested = r.suggestedSnooze, Date.now.ms < suggested.offeredTill {
                        Section {
                            Button(Snooze.suggested(suggested)) { act { try await store.snooze(r.key, until: Date(ms: suggested.until), wake: suggested.why == .room ? .room : nil) } }
                        }
                    }
                    ForEach(Snooze.choices()) { c in
                        Button(c.label) { act { try await store.snooze(r.key, until: c.until) } }
                    }
                    Button("Pick a time…", systemImage: "calendar") {
                        snoozing = SnoozePick(id: r.key, title: "Snooze") { until in act { try await store.snooze(r.key, until: until) } }
                    }
                    if r.snoozed {
                        Button("Wake now", systemImage: "sun.max") { act { try await store.snooze(r.key, until: nil) } }
                    }
                }
            }
            Toggle(isOn: Binding(get: { store.isQuiet(r) }, set: { on in act { try await store.quiet(r.key, on) } })) {
                Label("Quiet", systemImage: "speaker.slash")
            }
            if store.canBeLoud(r) {
                Toggle("Loud", systemImage: "speaker.wave.2", isOn: Binding(get: { r.loud }, set: { on in act { try await store.loud(r.key, on) } }))
            }
            // An archived one has nothing left to end, as the Mac's menu has it.
            if !orchestrating, !r.archived {
                Button("Mark as done", systemImage: "checkmark.circle") { markDone(r) }
                    .disabled(!online || asking.contains("finish:" + r.key))
            }
            // Its row's chip says it's on.
            if r.armsDone {
                DoneAfterButton(note: r.doneAfter) { armed in actOnce("doneafter:" + r.key) { try await store.doneAfter(r.key, armed) } }
                    .disabled(store.cannotReach(r) != nil || asking.contains("doneafter:" + r.key))
            }
            if r.archived {
                Button("Unarchive", systemImage: "tray.and.arrow.up") { act { try await store.unarchive(r.key) } }
                    .disabled(!online)
            } else if !r.keptByOrchestrator {
                Button("Archive", systemImage: "archivebox") { archive(r) }
                    .disabled(asking.contains("finish:" + r.key))
            }
        }
        Section {
            if !r.id.isEmpty {
                Button("Copy session ID", systemImage: "doc.on.doc") { UIPasteboard.general.string = r.id }
            }
        }
    }

    /// A PR's menu, in the order of its menu on the Mac, less what a phone can't do: opening it and
    /// its sessions; approving it and snoozing your review; copying its link and branch.
    @ViewBuilder
    private func prMenu(_ pr: PrRow) -> some View {
        // The sessions that worked on it that the list has: an archived one has no page here.
        let sessions = pr.sessions.compactMap { key in store.sessions.first { $0.key == key } }
        Section {
            if let url = URL(string: pr.url) {
                Button("Open on GitHub", systemImage: "safari") { openURL(url) }
            }
            if sessions.count == 1 {
                Button("Open its session", systemImage: "bubble.left") { path.append(sessions[0].key) }
            } else if sessions.count > 1 {
                Menu("Open its session", systemImage: "bubble.left") {
                    ForEach(sessions, id: \.key) { s in
                        Button(s.title) { path.append(s.key) }
                    }
                }
            }
        }
        Section {
            // Where the review box would take an approval: an open PR its Mac didn't open.
            if !pr.slug.isEmpty && reviewBox(pr: pr, draft: nil, reviews: []).reviewable {
                Button("Approve #\(String(pr.number))", systemImage: "checkmark") { approve(pr) }
                    .disabled(PrView.whyNot(pr, store: store) != nil || asking.contains("approve:" + pr.key))
            }
            if pr.reviewRequested && !pr.slug.isEmpty {
                Menu("Snooze review", systemImage: "moon.zzz") {
                    // Auto snooze first and apart, as on the Mac (0.38 and later).
                    if let auto = store.autoSnooze(pr) {
                        Section {
                            Button {
                                guard let current = store.pr(pr.key), let now = store.autoSnooze(current) else { return }
                                act { try await store.prSnooze(current, until: Date(ms: now.until), wake: now.wake) }
                            } label: {
                                Text(Snooze.auto(auto))
                                Text(auto.why)
                            }
                        }
                    }
                    ForEach(Snooze.choices()) { c in
                        Button(c.label) { act { try await store.prSnooze(pr, until: c.until) } }
                    }
                    Button("Pick a time…", systemImage: "calendar") {
                        snoozing = SnoozePick(id: pr.key, title: "Snooze review") { until in act { try await store.prSnooze(pr, until: until) } }
                    }
                    if pr.snoozedUntil != nil {
                        Button("Wake now", systemImage: "sun.max") { act { try await store.prSnooze(pr, until: nil) } }
                    }
                }
            }
        }
        Section {
            if !pr.url.isEmpty {
                Button("Copy link", systemImage: "link") { UIPasteboard.general.string = pr.url }
            }
            if let branch = pr.branch, !branch.isEmpty {
                Button("Copy branch name", systemImage: "arrow.triangle.branch") { UIPasteboard.general.string = branch }
            }
        }
    }

    /// A session's PR: its page here where the PRs listed have it and its Mac can read it there,
    /// as a PR's row opens, else on GitHub.
    private func openPr(_ wp: SessionPr) {
        if let pr = store.pr(wp.key), !pr.slug.isEmpty {
            path.append(PrView.prefix + pr.key)
        } else if let url = URL(string: wp.url) {
            openURL(url)
        }
    }

    /// Forks a session into a copy that goes on in the background on its Mac, as its own Fork
    /// does. The copy waits for a prompt, so it opens once its Mac lists it, as a start here does.
    private func fork(_ r: SessionRow) {
        actOnce("fork:" + r.key) {
            // From a Mac of 0.58 or later a copy that waits for your next message, as its windows'
            // Fork opens; in the background on one before.
            let opens = r.fork == .opens
            let from = path
            let started = opens ? try await store.forkAt(r.key, at: .latest) : try await store.fork(r.key, prompt: "")
            // What its Mac says of it (a worktree it made again, another folder) is told either way.
            if let message = started.message { store.notice = message }
            if let key = started.key {
                // Only from where you forked it, and while you stay there: a page opened
                // meanwhile isn't taken from you.
                if path == from {
                    rowFork = key
                    store.openCopyWhenListed(key)
                }
            } else if started.message == nil {
                store.notice = opens ? "Forked “\(r.title)”: its Mac didn’t say which session the copy is." : "Forked “\(r.title)”: the copy waits for a prompt in the background on its Mac."
            }
        }
    }

    /// Done with a session, as the Mac's Mark as done and its own: it closes where its Mac can
    /// close it, and is marked seen and archived. Work under way holds it, and done again soon
    /// after ends that too.
    /// `helpers` and `stop`: how its question about helpers was answered, and whether the Mark as
    /// done that asked it ends work under way too, decided before it was read.
    /// With `cleanUp` it's Archive, as the Mac's own (menus/done.ts `finishSession`): it ends
    /// alike, and what was made for it goes now rather than in a few days.
    private func markDone(_ r: SessionRow, helpers: HelpersAnswer? = nil, stop decided: Bool? = nil, cleanUp: Bool = false) {
        let held = heldKey(r.key, cleanUp: cleanUp)
        let again = cleanUp ? "Archive it again to end that too." : "Mark it done again to end that too."
        // Asking uses the hold up, as the Mac's does (menus/done.ts `held`).
        let stop = decided ?? doneHeld.removeValue(forKey: held).map { Date.now.timeIntervalSince($0) < 15 } ?? false
        if !stop && r.status == .working {
            doneHeld[held] = .now
            store.notice = "“\(r.title)” is still working. \(again)"
            return
        }
        // Its helpers whose work isn't over are asked about first, once; cancelled, nothing is
        // done.
        if helpers == nil, let ask = store.doneHelpers(r.key, cleanUp: cleanUp) {
            helpersAsk = (r, ask, stop, cleanUp)
            return
        }
        // One at a time, Mark as done or Archive: they differ in what they keep.
        let waited = store.waiting(r.key)?.since
        actOnce("finish:" + r.key) {
            let outcome = try await store.done(r.key, stop: stop, helpers: helpers, cleanUp: cleanUp)
            guard outcome.done else {
                doneHeld[held] = .now
                store.notice = "\(outcome.message) \(again)"
                return
            }
            doneHeld[held] = nil
            // Only what it waited on as it was asked: one that came while its Mac took its time
            // still waits.
            store.dealtWith(r.key, since: waited)
            if outcome.noted { store.notice = outcome.message }
        }
    }

    /// Archives a session from its row, as the Mac's Archive: where its Mac ends what it archives
    /// (`Store.archiveEnds`), as Mark as done ends it, the worktree made for it removed now; an
    /// older Mac only archives it.
    private func archive(_ r: SessionRow) {
        if store.archiveEnds(r.key) {
            markDone(r, cleanUp: true)
        } else {
            store.archive(r.key)
        }
    }

    /// Which of a row's holds on work under way is Mark as done's and which Archive's.
    private func heldKey(_ key: String, cleanUp: Bool) -> String { (cleanUp ? "archive " : "done ") + key }

    /// Approves a PR as you on GitHub, through its Mac, as its review box's Approve does with
    /// nothing written. A draft review of yours on it holds that back: its Mac says to open it.
    private func approve(_ pr: PrRow) {
        actOnce("approve:" + pr.key) {
            let went = try await store.prReview(pr, verdict: .approve, body: "", draft: nil)
            store.dealtWith(PrView.prefix + pr.key)
            store.notice = reviewedWords(verdict: .approve, number: pr.number, draft: went)
        }
    }

    @ViewBuilder
    private func emptyState(_ content: Listed) -> some View {
        if store.devices.isEmpty {
            ContentUnavailableView {
                Label("Link a Mac", systemImage: "laptopcomputer.and.iphone")
            } description: {
                Text("Make a link code on your Mac in Codealong's Settings › Devices, then scan it or enter it here.")
            } actions: {
                Button("Link a Mac") { showingMacs = true }
                    .buttonStyle(.glassProminent)
            }
        } else if content.isEmpty, searched.isEmpty {
            switch content {
            case .bots:
                ContentUnavailableView("No bots", systemImage: Page.bots.symbol, description: Text(project.isEmpty ? "Your Macs haven’t shared any bots." : "No bots in \(project)."))
                    .allowsHitTesting(false)
            case .prs:
                // Under the tabs, which stay to be picked through it.
                let whose = prTab == .mine ? " of yours" : prTab == .others ? " of others" : ""
                ContentUnavailableView("No PRs", systemImage: "arrow.triangle.pull", description: Text(project.isEmpty ? "Your Macs know no open PRs\(whose)." : "Your Macs know no open PRs\(whose) in \(project)."))
                    .allowsHitTesting(false)
            case .projects, .recent, .quick:
                if page == .sessions {
                    let description = switch project {
                    case "": "Your Macs have no open sessions."
                    case "Elsewhere": "No sessions to show outside a project."
                    default: "No open sessions in \(project)."
                    }
                    ContentUnavailableView("No sessions", systemImage: Page.sessions.symbol, description: Text(description))
                        .allowsHitTesting(false)
                }
            case .todos:
                EmptyView()
            }
        }
    }

    private var matching: [String] {
        searched.lowercased().split(whereSeparator: \.isWhitespace).map(String.init)
    }

    // MARK: Searching and suggesting

    /// Looks for what's typed in what sessions said, a moment after typing pauses. What the last
    /// search found stays while its line still has every word, so a row doesn't blink out with
    /// each key and come back when the answer comes.
    private func searchSaid() async {
        let query = searched
        said = stillSaid(hits: said, query: query)
        guard worthSearchingSaid(query: query) else {
            said = []
            saidBuilding = false
            return
        }
        try? await Task.sleep(for: .milliseconds(150))
        if Task.isCancelled { return }
        let found = await store.searchSaid(query)
        if Task.isCancelled { return }
        said = found.hits
        saidBuilding = found.building
    }

    /// Asks the Mac chosen below where what's typed goes, once typing pauses on a few words.
    /// Improving Codealong, it suggests among Codealong's own project's worktrees.
    private func suggest() async {
        routeProblem = nil
        guard worthRouting(text: searched), let device = routeDevice else {
            routing = false
            route = nil
            return
        }
        // What was suggested for another project or Mac isn't kept while this one answers.
        // Nor, at a place that moves sessions out of a checkout or doesn't, where the other starts.
        let place = "\(startProject)\u{1}\(device)\u{1}\(composer.isolatesIn)"
        if routedWhere != place { route = nil }
        try? await Task.sleep(for: .milliseconds(350))
        if Task.isCancelled { return }
        routing = true
        let asked = query
        do {
            let got = try await store.route(device: device, project: startProject, text: asked, isolatesIn: composer.isolatesIn)
            if Task.isCancelled { return }
            route = got
            routedFor = asked
            routedWhere = place
            takeForTest()
        } catch {
            if Task.isCancelled { return }
            route = nil
            routeProblem = words(error)
        }
        routing = false
    }

    /// Takes the suggestion a test named (`QUERY=<text> SUGGEST=<key> scripts/run.sh`), once: by name,
    /// so that one that isn't listed starts nothing in its place.
    private func takeForTest() {
        guard let asked = ProcessInfo.processInfo.environment["CODEALONG_SUGGEST"], !asked.isEmpty, !Self.tookForTest,
              let named = suggestions(route).first(where: { s in s.key == asked || s.bot.map { "bot:\($0.slug)" == asked } == true }) else { return }
        Self.tookForTest = true
        Task { await act(named) }
    }
    private static var tookForTest = false

    /// A Mac's suggestions for what's typed, but the start the capsule under them makes already:
    /// listed over it, the same start was there twice.
    private func suggestions(_ route: RouteAnswer?) -> [Suggestion] {
        (route?.suggestions ?? []).filter { !composer.startsAs($0, store: store, project: startProject) }
    }

    /// The Mac that suggests: the one new sessions start on, else any that's connected.
    private var routeDevice: String? {
        if let d = composer.device, store.devices.contains(where: { $0.key == d && $0.online }) { return d }
        return store.devices.first { $0.online }?.key
    }

    // MARK: Acting

    private func act(_ s: Suggestion) async {
        switch s.kind {
        case .open:
            if let key = s.session?.key { path.append(key) }
        case .send:
            // It goes as a reply in the session's screen goes: shown there at once, back in its
            // box if it doesn't go.
            guard let row = s.session, !acting else { return }
            // What's typed as it's tapped: the box stays open while the photos go to the Mac.
            let asked = query
            let improving = store.improving
            let box = writing
            acting = true
            problem = nil
            let prompt = await makePrompt(asked, improving: improving, on: row.device)
            acting = false
            guard let prompt else { return }
            // Another app can have taken it since it was suggested: its Mac would send it nothing, and
            // its page has no box for the words to come back to. They stay here.
            guard store.rows([row.key]).first?.hostApp == nil else {
                path.append(row.key)
                return
            }
            store.post(row.key, title: row.title, text: prompt, how: .send(now: false))
            went(asked, from: box)
            leaveImproving(improving)
            store.dealtWith(row.key)
            path.append(row.key)
        case .start:
            guard let w = s.worktree else { return }
            await start(in: w, newWorktree: s.newWorktree)
        case .bot:
            if let bot = s.bot { await hand(query, to: bot) }
        }
    }

    /// What an `@` at the start of the box comes to now.
    private func readMention() {
        let now = store.botMention(text, cursor: cursor.flatMap { $0.in == text ? $0.at : nil }, project: startProject)
        if mention != now { mention = now }
        // Hands it over for a test that named the bot (`takeForTest`).
        if case let .hands(bot, words, _) = now, !words.isEmpty, !Self.tookForTest, ProcessInfo.processInfo.environment["CODEALONG_SUGGEST"] == "bot:\(bot.slug)" {
            Self.tookForTest = true
            Task { await hand(words, to: bot) }
        }
    }

    /// Hands a bot `words`: all that's typed, or what's after its name there. Its page opens once its
    /// Mac has them, where they show with the rest it was told: until then they stay in the box here.
    private func hand(_ words: String, to bot: BotRow) async {
        guard !acting else { return }
        let asked = query
        let improving = store.improving
        let box = writing
        acting = true
        problem = nil
        defer { acting = false }
        guard let prompt = await makePrompt(words, improving: improving, on: bot.device) else { return }
        do {
            _ = try await store.hand(prompt, to: bot.key)
        } catch {
            problem = Codealong.words(error)
            return
        }
        went(asked, from: box)
        typing = false
        leaveImproving(improving)
        path.append(BotView.prefix + bot.key)
    }

    /// Starts a session with what's typed: in the worktree chosen below, or where a suggestion says.
    private func start(in over: Worktree? = nil, newWorktree over2: Bool? = nil) async {
        let worktree = over ?? composer.startWorktree(store: store, project: startProject)
        // The place as the Mac offers it now, so a model picked goes where it takes one.
        guard !acting, let worktree, let account = composer.account, let place = composer.chosenPlace?.id else { return }
        let newTree = composer.takesNewWorktree && !worktree.chat && (over2 ?? composer.newWorktree)
        // What starts is what's written and chosen as it's tapped: the box and the menu stay open
        // while the photos go to the Mac.
        let asked = query
        let (model, effort) = composer.takesModel ? (composer.model, composer.effort) : (nil, nil)
        let improving = store.improving
        let box = writing
        acting = true
        problem = nil
        guard let prompt = await makePrompt(asked, improving: improving, on: worktree.device) else {
            acting = false
            return
        }
        do {
            let sentAt = Date.now
            let begun = try await store.startSession(device: worktree.device, worktree: worktree.id, account: account, place: place, prompt: prompt, model: model, effort: effort, newWorktree: newTree)
            acting = false
            started += 1
            went(asked, from: box)
            typing = false
            leaveImproving(improving)
            // What its Mac says of it, with a key too: where it went instead, or that its prompt
            // waits in the Codex app to be sent from there (its first turn didn't go).
            if let message = begun.message {
                store.notice = message
            }
            // It opens once its Mac lists it; a start whose id the Mac doesn't know yet says what's next.
            if let key = begun.key {
                // What its Mac says of a start can be that the prompt waits in an app's box, or may
                // not have got there: then it isn't shown as sent.
                if begun.message == nil { store.startedWith(prompt, key: key, at: sentAt) }
                store.openWhenListed = key
                // One its Mac doesn't list (it went offline, or the terminal's command failed)
                // says so, still opening if it turns up.
                try? await Task.sleep(for: .seconds(30))
                if store.openWhenListed == key {
                    problem = "It started, but \(macName(worktree.device)) hasn’t listed it yet. It opens once it does."
                }
            }
        } catch {
            acting = false
            problem = words(error)
        }
    }

    /// What's typed as the prompt of a start or a send on `mac`: the photos attached, kept there
    /// first, and improving Codealong, the picture of the screen after them, as the Mac's panel
    /// writes it for either (the core's rule). That picture is kept on the Mac improving began
    /// with, whose reference means nothing to another, so a prompt for another gets a copy kept
    /// there. Nil, saying why, when something can't go yet or can't be kept.
    private func makePrompt(_ asked: String, improving: Store.Improving?, on mac: String) async -> String? {
        // The picture is still on its way to the Mac: the prompt would go without it.
        if improving?.keeping == true {
            problem = "The picture of the screen is still on its way to the Mac. Try again in a moment."
            return nil
        }
        guard let images = await keptPhotos(on: mac) else { return nil }
        let typed = ImagePrep.prompt(images: images, text: asked)
        guard let improving else { return typed }
        var shots = improving.shot.map { [$0] } ?? []
        if let shot = improving.shot, mac != improving.target.device {
            do {
                shots = [try await store.keepImproveShot(shot, picture: improving.thumb, on: mac)]
            } catch {
                problem = "The picture of the screen couldn’t be kept on \(macName(mac)): \(words(error))"
                return nil
            }
        }
        return improvePrompt(text: typed, shots: shots)
    }

    /// Improving done with once its prompt went: the lightbulb pressed again while it was on its
    /// way began another, which stays.
    private func leaveImproving(_ improving: Store.Improving?) {
        if let improving, store.improving?.id == improving.id { store.improving = nil }
    }

    /// The photos attached, kept on `mac` for the prompt, in order; nil, saying why, when they
    /// can't be.
    private func keptPhotos(on mac: String) async -> [String]? {
        if loadingPhotos > 0 {
            problem = "A photo is still being read. Try again in a moment."
            return nil
        }
        do {
            return try await store.keep(photos, on: mac)
        } catch {
            problem = "The photos couldn’t be kept on \(macName(mac)): \(words(error))"
            return nil
        }
    }

    /// A Mac's short name, for what's said about it.
    private func macName(_ key: String) -> String {
        store.devices.first { $0.key == key }.map { Names.short($0.name) } ?? "the Mac"
    }

    private var mac: DeviceRow? { store.devices.first { $0.key == composer.device } }

    /// The Mac to start on: the last one, else one that takes remote control.
    private func chooseDevice() {
        guard composer.device == nil, !store.devices.isEmpty else { return }
        let online = store.devices.filter(\.online)
        composer.device = (online.first { $0.key == lastDevice } ?? online.first { $0.remoteControl } ?? store.devices.first)?.key
    }

    /// What the Mac chosen can start, for the chips; the account and place you last chose, where
    /// they can go there.
    private func loadChoices() async {
        composer.choices = nil
        composer.choicesProblem = nil
        guard let device = composer.device, mac?.online == true else { return }
        do {
            let got = try await store.startChoices(device)
            // Another Mac picked meanwhile has its own choices on the way: these aren't its.
            guard composer.device == device, !Task.isCancelled else { return }
            composer.choices = got
            let usable = got.accounts.filter { $0.unavailable == nil }
            let first = usable.first { $0.name == lastAccount } ?? usable.first { $0.preferred } ?? usable.first
            composer.account = first?.name
            // The place you last chose, where this account can go there; else where the core says
            // a start from the phone goes.
            composer.place = first?.places.first { $0.id == lastPlace }?.id ?? first?.place
            composer.model = nil
            composer.effort = nil
        } catch {
            guard composer.device == device, !Task.isCancelled else { return }
            composer.choicesProblem = words(error)
        }
    }

    /// Improve Codealong pressed, on any screen (`Store.improveCodealong`, with the picture of
    /// that screen already taken): the list comes back to the front, the start bar onto
    /// Codealong's own source on the Mac the core picked, and its input asks what to change.
    private func takeUpImprove(_ target: ImproveTarget) {
        path = []
        showingMacs = false
        composer.device = target.device
        composer.pick(worktree: target.worktree)
        typing = true
    }

    /// A row's fork not listed yet doesn't take you from a page you opened meanwhile.
    private func dropRowFork() {
        if let copy = rowFork, store.openWhenListed == copy { store.openWhenListed = nil }
        rowFork = nil
    }

    /// Queue, asked for from the lock screen or a widget: the list, on every project it shows,
    /// with nothing over it. A prompt you'd begun is set aside, for the line above the list to go
    /// on with (`takeUp`).
    private func showQueue() {
        store.queueAsked = false
        (path, showingMacs, typing, page) = ([], false, false, .queue)
        (picking, taking) = (false, false)
        if !query.isEmpty || !photos.isEmpty || loadingPhotos > 0 {
            setAside.append(Begun(id: writing, text: text, photos: photos, project: project, device: composer.device, worktree: composer.worktreeID, repo: composer.repo, improving: store.improving?.id))
            (text, photos, writing) = ("", [], UUID())
        }
        project = ""
        if store.talkAsked {
            store.talkAsked = false
            talk()
        }
    }

    /// The last prompt set aside for Queue that can go back in the box: improving Codealong, only
    /// one that's for that.
    private var begun: Begun? {
        let improving = store.improving?.id
        return setAside.last { (improving == nil || $0.improving == improving) && !($0.words.isEmpty && $0.photos.isEmpty) }
    }

    /// `begun` in the empty box again, with its photos, its project and where it was to start.
    private func takeUp(_ begun: Begun) {
        setAside.removeAll { $0.id == begun.id }
        (text, photos, writing) = (begun.text, begun.photos, begun.id)
        if project == begun.project {
            pickAgain(begun)
        } else {
            (takenUp, project) = (begun, begun.project)
        }
        typing = true
    }

    /// Where the prompt taken up was to start, while that's still the Mac picked.
    private func pickAgain(_ begun: Begun) {
        guard begun.improving == store.improving?.id, begun.device == composer.device else { return }
        (composer.worktreeID, composer.repo) = (begun.worktree, begun.repo)
    }

    private func openListed() {
        guard let wanted = store.openWhenListed else { return }
        // A page of the list, for a check of it (`OPEN=sessions scripts/run.sh`).
        if let asked = Page(rawValue: wanted) {
            store.openWhenListed = nil
            page = asked
            return
        }
        // Talking with the queue, for a check of it, once a Mac is connected (`OPEN=talk`).
        if wanted == "talk" {
            guard store.devices.contains(where: \.online) else { return }
            store.openWhenListed = nil
            Task { await store.calling.startWithQueueForTest() }
            return
        }
        if wanted == "talk:shown" || wanted == "talk:aside" {
            guard let first = store.queue(after: "", project: project).first else { return }
            store.openWhenListed = nil
            store.calling.showForTest(first, page: wanted == "talk:shown")
            return
        }
        // A bot's page, for a check of it (`OPEN=bot:<slug> scripts/run.sh`), once its Mac lists it.
        if wanted.hasPrefix(BotView.prefix) {
            guard let bot = store.bot(String(wanted.dropFirst(BotView.prefix.count))) else { return }
            store.openWhenListed = nil
            path = [BotView.prefix + bot.key]
            return
        }
        // The Macs sheet, for a check of it (`OPEN=macs scripts/run.sh`), or a Mac's accounts
        // there (`OPEN=macs:<short>`).
        if wanted == "macs" || wanted.hasPrefix("macs:") {
            store.openWhenListed = nil
            macsOpening = wanted.hasPrefix("macs:") ? String(wanted.dropFirst("macs:".count)) : nil
            showingMacs = true
            return
        }
        // As a tap on its row in Queue opens it, for a check of going on (`OPEN=queue:<key>`).
        let inQueue = wanted.hasPrefix("queue:")
        guard let key = store.listedKey(inQueue ? String(wanted.dropFirst("queue:".count)) : wanted) else { return }
        let listed = key.hasPrefix(PrView.prefix) ? store.pr(String(key.dropFirst(PrView.prefix.count))) != nil : store.has(key)
        if listed {
            store.openWhenListed = nil
            // A start that hadn't been listed yet has been now.
            problem = nil
            inQueue ? store.openedInQueue(key) : store.openedByLink(key)
            path = [key]
        }
    }

    // MARK: Macs and projects

    /// The Macs button: a Mac that isn't connected, or dropped this phone, turns it orange.
    private var macsNeedAttention: Bool {
        store.devices.contains { !$0.online || !$0.linkedBack }
    }

    /// Connected Macs that don't have this phone on their list.
    private var forgotten: [DeviceRow] {
        store.devices.filter { $0.online && !$0.linkedBack }
    }

    /// The projects the list can narrow to, including bots without sessions.
    private func projects(for content: Listed) -> [String] {
        switch content {
        case .prs: store.prProjects
        case let .bots(list): list.projects
        default: store.projects
        }
    }
}

/// A project as the app names it: the Macs call what's in none of yours Elsewhere.
func projectTitle(_ name: String) -> String { name == "Elsewhere" ? "No project" : name }

extension QuickGroup {
    var title: String {
        switch self {
        case .listening: "Listening"
        case .pinned: "Pinned"
        case .top: "Ahead of the rest"
        case .needsYou: "Needs you"
        case .yourTurn: "Your turn"
        case .reviews, .firstReviews: "Review requested"
        case .merges: "Ready to merge"
        case .due: "Due"
        case .working: "Working"
        case .sessions: "Sessions"
        case .prs: "PRs"
        case .recent: "Other sessions"
        }
    }

    /// The heading's symbol, for the groups that lead apart.
    var symbol: String? {
        switch self {
        case .listening: "mic.fill"
        case .pinned: "pin.fill"
        case .top: "arrow.up"
        default: nil
        }
    }
}

extension PrGroup {
    var title: String {
        switch self {
        case .pinned: "Pinned"
        case .requested: "Review requested"
        case .ready: "Ready to merge"
        case .work: "Needs work"
        case .agent: "Agent reviewing"
        case .fixing: "Fixing"
        case .working: "Working"
        // As their tabs are called (`PrTabPick`).
        case .yours: "Mine"
        case .others: "Others"
        case .waiting: "Waiting on others"
        case .drafts: "Drafts"
        case .unasked: "Not asking you"
        case .snoozed: "Snoozed"
        case .done: "Merged and closed"
        }
    }
}

private extension SessionRow {
    /// A Mac can add, move or finish helpers while their parent's place stays the same.
    /// Include those changes in the list animation. The disclosure animates its own taps.
    var listIDs: [String] {
        [key] + helpers.map { $0.folded ? "folded:" + $0.row.key : $0.row.key }
    }
}

extension QuickRow {
    fileprivate var listIDs: [String] {
        if case let .session(row, _) = self { return row.listIDs }
        return [id]
    }

    var id: String {
        switch self {
        case let .session(row, _): row.key
        case let .pr(pr): "pr:\(pr.key)"
        case let .todo(todo): todo.key
        }
    }
}

extension DueRow: Identifiable {}

/// A group's heading, as the Mac's panel has it: small capitals and how many there are, after
/// the group's symbol where it has one (Pinned's pin).
struct GroupHeading: View {
    let title: String
    let count: Int
    var symbol: String?

    var body: some View {
        HStack(spacing: 6) {
            if let symbol {
                Image(systemName: symbol)
                    .imageScale(.small)
            }
            Text(title.uppercased())
            Text("\(count)")
                .foregroundStyle(.tertiary)
                .contentTransition(.numericText(value: Double(count)))
        }
        .font(.caption.weight(.semibold).monospaced())
        .tracking(0.8)
        .foregroundStyle(.secondary)
        .textCase(nil)
    }
}

/// A line of what's going on above the list.
private struct Note: View {
    let text: String
    var symbol: String?

    var body: some View {
        HStack(spacing: 6) {
            if let symbol {
                Image(systemName: symbol).symbolEffect(.pulse, options: .repeating)
            }
            Text(text)
        }
        .font(.subheadline)
        .foregroundStyle(.secondary)
    }
}

/// What's typed, with the words that matched in bold.
enum Marked {
    static func text(_ s: String, words: [String]) -> AttributedString {
        var out = AttributedString(s)
        for w in words where !w.isEmpty {
            guard let r = s.range(of: w, options: [.caseInsensitive, .diacriticInsensitive]), let lo = AttributedString.Index(r.lowerBound, within: out), let hi = AttributedString.Index(r.upperBound, within: out) else { continue }
            out[lo..<hi].inlinePresentationIntent = .stronglyEmphasized
            out[lo..<hi].underlineStyle = .single
        }
        return out
    }
}

/// How a Mac's name reads where space is short: without its owner ("Sam’s MacBook Pro" is
/// "MacBook Pro"), since every Mac here is yours.
enum Names {
    static func short(_ name: String) -> String {
        for mark in ["’s ", "'s "] {
            if let r = name.range(of: mark), r.lowerBound > name.startIndex {
                let rest = name[r.upperBound...]
                if !rest.isEmpty { return String(rest) }
            }
        }
        return name
    }
}

/// What the app tells you (`Store.notice`), and its asking whether to link with a Mac whose code
/// you opened (`Store.offeredLink`), over whatever is showing (`AlertOnTop`): over a session they
/// came up only once you went back to the list.
private struct StoreAlerts: View {
    @Environment(Store.self) private var store

    var body: some View {
        AlertOnTop(alert: asked)
    }

    private var asked: OnTopAlert? {
        if let code = store.offeredLink {
            return OnTopAlert(id: "link:" + code, title: "Link with this Mac?", message: "This phone will see the sessions on the Mac that showed this code, and the Mac will list it as a phone.", actions: [
                .init(title: "Cancel", style: .cancel) { store.offeredLink = nil },
                .init(title: "Link") {
                    store.offeredLink = nil
                    // Said here, as the Macs sheet that says why otherwise is likely closed.
                    Task {
                        guard let why = await store.link(code) else { return }
                        // After any notice still waiting, rather than in its place.
                        store.notice = [store.notice, "This phone didn’t link with that Mac: \(why)"].compactMap { $0 }.joined(separator: "\n\n")
                    }
                },
            ])
        }
        if let notice = store.notice {
            return OnTopAlert(id: "notice", title: notice, actions: [.init(title: "OK", style: .cancel) { store.notice = nil }])
        }
        return nil
    }
}
