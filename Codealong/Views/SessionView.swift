import SwiftUI

/// One session: its conversation, what it waits on you to allow, and a box to reply. It follows the
/// session as it goes: a change in the Mac's feed brings in what came since.
///
/// It also works through what waits on you, as the Mac's session panel does with ⌘⏎, PRs waiting
/// on your review among the sessions, in the Mac's order (`Store.queue`): while something else
/// waits on you, a line under the box says what a swipe does to this one and how many more wait, and
/// a swipe goes on, to a PR's page as to a session's screen, or on the last to the end of what
/// waits. Holding Send sends and goes on at once. Going on marks it seen, so a turn that ended
/// leaves Your turn and a reply that asks you something leaves Needs you; opening it, or a turn
/// ending while it's open, doesn't, so one read and gone back from is where it was. A finished
/// turn whose Mac is sure its work is done (its Finished note) is marked done instead. The caret in
/// the box offers leaving it as it is, marking it seen or done, archiving it or snoozing it
/// instead, and goes on as it does it (`SwipeOn`). One you replied to here, or one at work, is left
/// as it is, and one skipped while it waits on a call to allow comes round again after the rest
/// (`Going`).
///
/// The box says how a message gets there, as its Mac says (typed into its terminal, its
/// background job, a message from Codealong), once you write: until then it's folded to a line
/// saying who a message goes to, and while a turn runs, stop is in send's place, as in Codex's
/// app. While it waits on a call that can be answered here, what you send denies the call and
/// tells it that instead, as Claude Code's own "No, and tell Claude what to do differently" does.
/// One that isn't running goes on where you pick, on the model you pick, where its Mac offers a
/// choice; a running one says its model beside the box, and switches it where its Mac can. Where
/// its turn can take a message at once, the bolt beside Send sends it into the turn.
/// `/fork [prompt]` forks it into a copy that goes on in the background on its Mac, and you stay
/// where you are, as on the Mac. `/side [question]` (or `/btw`) asks it on the side, as its menu's
/// Ask on the side does (`SideSheet`): a throwaway copy of its conversation answers, and the
/// session never hears of it.
///
/// A message goes as the Mac's windows send one: the box clears at once and the message shows at
/// the end of the conversation as sending, then sent, until the session's record has it, so you
/// can go on writing the next; messages to one session go in the order you sent them. One that
/// doesn't go is back in the box, with why. Swiping across the conversation goes along what waits
/// on you (`Paged`): to the left the next, as the Mac's ⌘] does, doing what that line says, or from
/// the last, the end of what waits (`EndView`), and to the right back to what you came from. The screen follows the finger, with what it goes to
/// beside it, drawn from what the phone keeps (the next is read ahead); let go, it slides the rest
/// of the way, and Next slides the same way. Dragging the conversation, or tapping it, puts the
/// keyboard away.
///
/// As on the Mac, it opens at the newest and reads older pages as you scroll up, holding your
/// place. The prompt behind what's in view, once it's gone off the top, stays pinned there, two
/// lines of it, so what you asked stays in mind while you read what came of it; a tap brings it
/// up. A long turn can write more than a page, so when the first page doesn't start with a prompt,
/// the core reads back for the one before it, and it's pinned from the start. Scrolled up more
/// than half a screen, a button over the foot goes back down to the newest. A drag down on its title
/// brings down what the Mac has in its header (`SessionDetailsView`).
struct SessionView: View {
    let key: String
    /// Shows another session in this one's place.
    var go: (String) -> Void = { _ in }
    /// Opens another session over this one, to come back from: one a link in it names.
    var follow: (String) -> Void = { _ in }
    /// Shows another session in this one's own place, the pages it was opened over kept: the copy
    /// a move allowed here made.
    var swap: (String) -> Void = { _ in }
    @Environment(Store.self) private var store
    /// The inbox's project: what's next stays in it.
    @AppStorage("project") private var project = ""
    /// What the caret's menu picked to do to this one as it went on; nil for what a swipe does
    /// (`swipeDoes`).
    @State private var doing: SwipeOn?
    /// You replied or answered here: going on leaves it to the turn you gave it.
    @State private var acted = false
    /// You're going through what waits on you here (`Store.goingThrough`), as you were once: with
    /// nothing else waiting, going on goes to the end of it, still after you've answered it here
    /// and it no longer waits.
    @State private var goingThrough = false
    @Environment(\.dismiss) private var dismiss
    @State private var conversation: Conversation?
    /// A link tapped here to a session its Mac is being asked for, with whether it was tapped on
    /// the side: it opens once the Mac answers.
    @State private var linkAsked: (url: URL, fromSide: Bool)?
    @State private var items: [Item] = []
    /// The repo it's about, for the PRs and commits its messages name (`Conversation.repoHere`).
    @State private var repoHere: RepoHere?
    /// The conversation's rows as the core lays them out (`ConversationRows`), and the finished
    /// turns opened from their lines.
    @State private var laid = RowsMemo()
    @State private var turnsOpen: Set<String> = []
    /// The item `PRESS=output` shows the whole output of.
    @State private var pressedOutput: String?
    @State private var hasOlder = false
    @State private var loadingOlder = false
    /// Your prompt before the pages read, when the first doesn't start with one.
    @State private var earlier: Item?
    /// Where each of your prompts read so far is against the top of what's in view. Kept as where
    /// they are on screen, not in the conversation, so a page going in above changes nothing.
    @State private var promptPlaces: [String: PromptPlace] = [:]
    /// Where what's in view starts on screen, below the bars: the top your prompts go off.
    @State private var viewTop: CGFloat = 0
    /// Moves the conversation to hold your place as a page goes in above.
    @State private var position = ScrollPosition(edge: .bottom)
    /// The prompt pinned over the top of the conversation.
    @State private var pinned: String?
    /// Where it's scrolled to, kept apart from what's drawn: it changes every frame of a scroll, and
    /// only what it means (a page to read, a prompt to pin) should redraw.
    @State private var scroll = ScrollSpot()
    @State private var pending: Pending?
    /// The questions card is open, not folded to its line.
    @State private var questionsOpen = false
    /// Why an agent moved it to the top shows whole (`RaisedCard`).
    @State private var raisedOpen = false
    /// You're writing your own answer in the questions card, so the keyboard is up for it.
    @State private var writingAnswer = false
    /// An answer on its way to the Mac: the card takes no other until it's there, so a second tap
    /// can't send another whose failure hides how the first went.
    @State private var answering: Choice?
    /// You allowed its agent's move here: the page goes on as the copy once its Mac lists it, as
    /// the Mac's window follows a move confirmed there (c6cd11d8, useMoveFollow.ts).
    @State private var moveFollow: MoveFollow?
    /// The call last answered here. The Mac can still say it waits on it for a moment after, by the
    /// same id or another (`promptClosing`), and it isn't offered again.
    @State private var answered: AnsweredPrompt?
    /// Held messages discarded here whose Mac hasn't answered yet: they're out of the card
    /// meanwhile, and back if it refuses.
    @State private var discarded: Set<String> = []
    /// How many discards its Mac refused here: an answer waiting on one that was doesn't go.
    @State private var discardsRefused = 0
    /// The held message being used as the answer, while it is.
    @State private var usingHeld: String?
    /// The latest read of what it waits on you for (`readPending`).
    @State private var pendingRead = 0
    @State private var problem: String?
    @State private var loading = true
    /// A swipe across the screen, while it goes, and what's beside it.
    @State private var swipe = Swipe()
    /// Its details, pulled down from its title, and the open todos it's on, read as they are.
    @State private var pull = DetailsPull()
    @State private var todos: [TodoRow] = []
    /// One of those, opened, and how many times one has been, which can have changed it.
    @State private var todoShown: DueRow?
    @State private var todosChanged = 0
    /// It's read what it shows: what a swipe goes to is read after.
    @State private var opened = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var sending = false
    @State private var said: String?
    /// What's said when a link an MCP server asks it to open doesn't open, cleared once one does.
    static let linkUnread = "That link couldn’t be opened: it isn’t one this phone can read."
    static let linkUnopened = "That link couldn’t be opened here."
    /// Its bot's asks to you still open, where it's the session its bot keeps going, read as the
    /// core reports changes: they show over the box (`BotAskTray`).
    @State private var botAsk: BotAskOver?
    /// What waits to go to the bot, where it's the session its bot keeps going.
    @State private var botWaits: String?
    /// You're writing an answer of your own to one, so the keyboard is up for it.
    @State private var writingAsk = false
    /// How many commands its Mac has said its shell takes, for Run on the blocks with no language
    /// in what its agent wrote: they look again as it changes.
    @State private var commands: UInt32 = 0
    /// How the page gone on from to this one went, until something else is said here, or for a
    /// moment where it went as asked (`Outcome`).
    @State private var outcomes: [Outcome] = []
    /// What it said as you replied or answered here: going on with it still said, it goes along as
    /// how this one went, for a moment; said after (a snooze that didn't go, say), it stays.
    @State private var actedSaid: String?
    /// A message held for it was answered here, and another its harness holds may come up next
    /// with nothing on its row to say so: the read that shows one, whichever that is, puts it back
    /// among what waits on you.
    @State private var heldNext = false
    /// The reply it's writing, while it takes a turn Codealong runs on its Mac.
    @State private var live: Live?
    /// The call opened on the line at the conversation's end as it ran (`WorkingLine`).
    @State private var runningOpened: String?
    @State private var watching = false
    /// What its Mac gave back while what's in the box was on its way (`takeReturned`).
    @State private var returnedWaiting: [HeldMessage] = []
    /// It's on screen, not covered by another session's page: a watch that comes back after it
    /// went lets go again (`follow`).
    @State private var here = false
    /// This page's own number for what it follows of its session while it's shown (the core's
    /// `Conversation::watch`), so letting go here leaves another page's, of the same session too.
    /// A new one each time it goes: a letting go of the last time that's late can't take the
    /// next time's with it.
    @State private var lease = UInt64.random(in: 1...UInt64.max)
    @State private var stopping = false
    /// Scrolled to the newest: new items keep it there. Scrolled up to read, it stays put.
    @State private var atBottom = true
    /// Scrolled up more than half a screen from the newest: a button over the foot goes back to it.
    @State private var scrolledUp = false
    /// How a message gets to it, as its Mac last said.
    @State private var way: Way?
    /// Where it goes on, and on what, while it isn't running: nil for what its Mac offers first.
    @State private var resumePlace: String?
    @State private var resumeModel: String?
    @State private var resumeEffort: String?
    /// The mode picked for it to go on in, by its id where it goes on.
    @State private var resumeMode: String?
    @State private var switching = false
    /// A prompt of yours being edited, to go on from just before it (Edit from here).
    @State private var editing: Item?
    /// A message Fork from here asks for your prompt for, before it forks.
    @State private var forkAsking: ForkAsk?
    /// The copy a fork from here opens once it's listed, while this page is still shown.
    @State private var forkCopy: String?
    /// Pick a time… in its Snooze menu, asking for the time.
    @State private var snoozing: SnoozePick?
    /// Its account being signed in on its Mac from beside its signed-out note (`SignInSheet`).
    @State private var signingIn: MacAccount?
    /// Its side conversations are up, with a question to ask as they open.
    @State private var aside: SideAsk?
    /// What its agent left running in the background is listed (`BackgroundSheet`); with the
    /// first's output shown, for a test (`PRESS=tasks`).
    @State private var background: BackgroundShown?
    /// Its terminals on its Mac as this phone watches them, for the card over the box and the
    /// Terminal sheet, and the sheet when it's up.
    @State private var terminals = TerminalFeed()
    @State private var terminalShown: TerminalShown?
    /// The mode picked here, until its Mac's feed says the one it's in.
    @State private var modePicked: String?
    /// Accept all as turned on or off here, until its Mac's feed has it.
    @State private var acceptAllPicked: Bool?
    /// A queued message Send now, Edit or Remove didn't do what it says for, and why.
    @State private var unheld: Unheld?
    /// When it came up here, or came forward: what a side conversation answered by then comes up.
    @State private var came: Int64 = 0
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.openURL) private var openURL
    /// When Mark as done (false) or Archive (true) was last held here by work under way: the same
    /// again soon after ends that too. Each is held for itself, as the Mac's are (menus/done.ts
    /// `hold`): one's warning doesn't let the other end the work.
    @State private var heldAt: [Bool: Date] = [:]
    @State private var finishing = false
    /// Done after turn is being asked of its Mac, or called off.
    @State private var settingDoneAfter = false
    @State private var archiving = false
    /// Mark as done asks what becomes of its helpers whose work isn't over, as the Mac's does.
    @State private var helpersAsk: HelpersAsked?
    /// You marked it unread here: it's left Your turn, and the screen goes back to the list.
    @State private var markedUnread = false
    @State private var renaming: Renaming?
    /// Asking what it should do with what it hears.
    @State private var listenAsking = false
    /// New label… is asking for its name.
    @State private var naming = false
    @State private var newLabel = ""
    @State private var typing = false
    /// What the + picks from, while its picker is up.
    @State private var attachFrom: AttachFrom?
    /// Images pasted and still being read: the reply waits for them.
    @State private var reading = 0
    /// The files its words link to, as a tap opens them, and those it showed you.
    @State private var files = FileLinks()
    /// The send button's size, which a line of the reply box matches; it grows with the text size.
    @ScaledMetric(relativeTo: .body) private var sendSize: CGFloat = 32
    /// Reads the page before once you're this close to the top, so it's usually in before you
    /// get there: a page comes from the Mac, which can take a moment.
    private let nearTop: CGFloat = 900

    /// Opened by a swipe, it starts as the swipe drew it.
    init(key: String, opening: Opening? = nil, go: @escaping (String) -> Void = { _ in }, follow: @escaping (String) -> Void = { _ in }, swap: @escaping (String) -> Void = { _ in }) {
        self.key = key
        self.go = go
        self.follow = follow
        self.swap = swap
        if let opening {
            _items = State(initialValue: opening.kept.items)
            _hasOlder = State(initialValue: opening.kept.hasOlder)
            _loading = State(initialValue: opening.kept.items.isEmpty)
            _outcomes = State(initialValue: opening.outcome.map { [$0] } ?? [])
            _pending = State(initialValue: opening.kept.pending)
            _way = State(initialValue: opening.kept.way)
        }
    }

    private var row: SessionRow? { store.row(key) }
    /// What you've written here and not sent: the store keeps it, so it's still here when you come
    /// back, and a message that didn't go comes back to it.
    private var draft: String {
        get { store.drafts[key] ?? "" }
        nonmutating set { store.drafts[key] = newValue.isEmpty ? nil : newValue }
    }
    /// The session or PR you went on from to this one: swiping back goes there.
    private var before: Waiting? { store.previous(of: key) }
    /// What waits on you after this one, sessions and PRs; the first is next.
    private var after: [Waiting] { store.queue(after: key, project: project) }
    /// Where going on goes: the next, or on the last, the end of what waits.
    private var onward: Onward? { Onward.of(after, goingThrough: goingThrough) }

    /// Its side conversations, whose links are named on this session's Mac too.
    private func sideSheet(_ ask: SideAsk) -> some View {
        SideSheet(key: key, question: ask.question, reading: ask.reading, sentAt: ask.sentAt)
            .environment(\.repoHere, repoHere)
            .environment(\.openURL, OpenURLAction { openLink($0, fromSide: true) })
    }

    /// A link tapped in the conversation, or in a side conversation's answer (`fromSide`), whose
    /// sheet goes away for it: one to a session an agent named (`codealong://session/…`) opens it,
    /// named as this session's Mac names its sessions (the core's `sessionNamed`, the Mac's
    /// codealongLinks.ts), and one to a bot (`codealong://bot/…`) the session it keeps going on
    /// that Mac, as a Mac opens one in another Mac's conversation; one to a local file linked in an
    /// agent reply (`codealong://sent/…`) downloads it from its Mac and opens it here; one
    /// to a PR this phone lists (on its host) opens its page here, as the Mac shows one it lists
    /// (PrLink.tsx); one to its side conversation (a message one sent's head, the core's
    /// `side_link`) shows it, as the Mac shows it above the box; the web's open as they would
    /// anywhere.
    private func openLink(_ url: URL, fromSide: Bool = false) -> OpenURLAction.Result {
        if let side = sideLink(url: url.absoluteString) {
            aside = side.id.map { SideAsk(reading: $0) } ?? SideAsk(sentAt: side.at)
            return .handled
        }
        if let prompt = followUpPrompt(url: url.absoluteString) {
            if fromSide { aside = nil }
            putInBox(prompt)
            return .handled
        }
        if let linked = sentLink(url: url.absoluteString) {
            if fromSide { aside = nil }
            openLinkedFile(linked)
            return .handled
        }
        if let pr = prKeyOf(url: url.absoluteString).flatMap({ store.pr($0) }), !pr.slug.isEmpty, URL(string: pr.url)?.host()?.lowercased() == url.host()?.lowercased() {
            if fromSide { aside = nil }
            openPr(pr)
            return .handled
        }
        guard url.scheme?.lowercased() == "codealong", ["session", "bot"].contains(url.host()?.lowercased()) else { return .systemAction }
        followNamed(url, fromSide: fromSide)
        return .handled
    }

    /// A follow-up Codex offers, tapped in its reply, goes in the box after what's written there, to
    /// send or change, as a click on it does on the Mac.
    private func putInBox(_ prompt: String) {
        guard canAct, !boxless else {
            store.notice = whyNot ?? row?.hostApp.map { "It runs in \($0): follow up there." } ?? "This session moved on as a copy: open that to follow up."
            return
        }
        guard !sending else { return }
        draft = draft.allSatisfy(\.isWhitespace) ? prompt : draft + "\n\n" + prompt
        typing = true
    }

    /// Follows the session a link names; while its Mac is being asked for it (an archived one it
    /// keeps off its feed), once that Mac answers (`openAsked`); else says it names none.
    private func followNamed(_ url: URL, fromSide: Bool) {
        // Read again once the asking's over: the answer may have come between the two reads.
        for _ in 0..<2 {
            // A bot's goes by this session's Mac, whether or not the list has it now.
            let bot = url.host()?.lowercased() == "bot"
            // A bot its Mac shares opens its page, as a Mac opens its panel.
            if bot, let page = store.botLinked(url, from: key) {
                linkAsked = nil
                if fromSide { aside = nil }
                follow(BotView.prefix + page.key)
                return
            }
            if let named = bot ? store.botNamed(url, from: key) : store.sessionNamed(url, on: row?.device) {
                linkAsked = nil
                if fromSide { aside = nil }
                if named != key { follow(named) }
                return
            }
            if store.sessionNamedAsked(url, on: row?.device) {
                linkAsked = (url, fromSide)
                return
            }
        }
        linkAsked = nil
        let mac = row.map { "on \(Names.short($0.deviceName))" } ?? "here"
        store.notice = store.sessionNamedFailed(url, on: row?.device)
            ? "The Mac with the session that link names didn't answer. Try it again in a moment."
            : url.host()?.lowercased() == "bot" ? "That link names no bot with a session \(mac)." : "That link names no session \(mac)."
    }

    /// The link waiting on its Mac's answer, read again with each change the core reports.
    private func openAsked() {
        guard let asked = linkAsked else { return }
        followNamed(asked.url, fromSide: asked.fromSide)
    }

    /// Downloads a file an agent linked in its reply (`codealong://sent/…`) from its Mac and opens
    /// it here, showing live progress while it transfers.
    private func openLinkedFile(_ ref: SentLink) {
        // In what it said, or in what its bot asks you over its box.
        let named = items.lazy.flatMap(\.files).first(where: ref.names) ?? botAsk?.asks.lazy.flatMap(\.files).first(where: ref.names)
        guard let file = named else {
            store.notice = "That file is no longer in the conversation."
            return
        }
        files.open(file, at: ref.line, of: key, on: row?.device, store: store)
    }

    var body: some View {
        // The screen follows a swipe, and what it goes to comes in beside it.
        Paged(swipe: swipe, key: key, next: onward, back: before, leaves: [.done, .archive].contains(going(doing ?? swipeDoes)), ready: opened) {
            page.environment(\.imageMac, row?.device)
                .environment(\.repoHere, repoHere)
                .environment(\.conversationKey, key)
                .environment(\.pressedOutput, pressedOutput)
                .environment(\.openURL, OpenURLAction { openLink($0) })
                .modifier(OpensFiles(links: files, key: key, mac: row?.device, reads: opened && online ? conversation : nil, moved: row?.lastActivity ?? 0))
        }
        .overlay {
            PulledDown(pull: pull) {
                if let row { SessionDetailsView(row: row, files: files.shown.all?.words, todos: todos) { tapped($0) } }
            }
        }
        // Its keyboard would take the room they open in.
        .onChange(of: pull.showing) { _, now in
            if now { typing = false }
        }
        // Again once its Mac is there, and once one is changed.
        .task(id: "\(pull.showing) \(online) \(todosChanged)") {
            guard pull.showing, online, let row else { return }
            let read = await store.todos(of: key, on: row.device)
            // Called off, it says nothing.
            if !Task.isCancelled { todos = read }
        }
        .onDisappear { pull.drop() }
        .sheet(item: $todoShown, onDismiss: { todosChanged += 1 }) { todo in
            DueTodoSheet(due: todo) { if $0 != key { follow($0) } }
        }
        // What's next is in the menu and a swipe away; on a keyboard, ⌘] as on the Mac.
        .background {
            if let onward {
                // Unseen, at no size: one that takes no touches takes no keys either.
                Button("Next") { goOn(to: onward) }
                    .keyboardShortcut("]", modifiers: .command)
                    .frame(width: 0, height: 0)
                    .opacity(0)
                    .accessibilityHidden(true)
            }
        }
        .navigationTitle(row?.title ?? "Session")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                TitleBlock(key: swipe.to?.key ?? key, pull: pull)
            }
            ToolbarItem(placement: .topBarTrailing) {
                ImproveButton()
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Apart { sessionMenu }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
            }
        }
        .task(id: key) { await open() }
        .onChange(of: store.goingThrough(key, project: project), initial: true) { _, now in
            if now { goingThrough = true }
        }
        // How a message gets there changes as it starts and stops running somewhere.
        .task(id: "\(row?.live == true)\(row?.inApp == true)\(online)") { await readWay() }
        .sheet(item: $editing) { prompt in
            EditFromSheet(title: title, mac: row?.device ?? "", prompt: prompt) { text in
                Task { await editFrom(prompt, text) }
            }
        }
        .sheet(item: $forkAsking) { ask in
            EditFromSheet(title: title, mac: row?.device ?? "", prompt: ask.item, heading: "Fork from here", first: ask.first) { text in
                Task { await openFork(at: ask.fork.at, prompt: text) }
            }
        }
        .sheet(item: $snoozing) { SnoozePicker(pick: $0) }
        .sheet(item: $aside) { sideSheet($0) }
        .sheet(item: $signingIn) { account in
            if let macRow {
                SignInSheet(device: macRow, account: account)
            }
        }
        .sheet(item: $background) { BackgroundSheet(key: key, showFirst: $0.showFirst) }
        .sheet(item: $terminalShown) { shown in
            TerminalSheet(feed: terminals, mac: Names.short(row?.deviceName ?? ""), canAct: canAct, why: whyNot, picked: shown.first)
        }
        .asksName($renaming) { name, ask in Task { await rename(name, ask) } }
        .asksWhatToHear(for: key, $listenAsking)
        .asksToCall(key)
        .alert("New label", isPresented: $naming) {
            TextField("Name", text: $newLabel)
            Button("Add") { Task { await relabel(newLabel, on: true) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Its Mac keeps it with the labels its todos wear. A name it has already is that label.")
        }
        // The Mac's feed says the session moved: bring in what came since.
        .onChange(of: row?.lastActivity) { _, _ in Task { await refresh() } }
        // What it asks can reach its Mac after it says it waits, and a command's request to run in
        // your terminal comes back under a new id once a relaunched Mac is up. Neither moves
        // `lastActivity`: when it began waiting and its line do, as the Mac's own box goes by
        // (SessionReply.tsx `Approval`). So does what Codealong holds for it while it waits on
        // you, as one comes, goes or is replaced (`heldStamp`): its card shows them as they are.
        // And as it starts or stops running, which a held wake's card says (Resume & send, or
        // Deliver once it's running again).
        .onChange(of: "\(row?.statusSince ?? 0) \(row?.detail ?? "") \(row?.heldStamp ?? "") \(row?.live == true)") { _, _ in Task { await readPending() } }
        // A message its Mac took: read for it at once.
        .task(id: awaitingRecord) { await followSent() }
        // Opened from the feeds saved before its Mac connected, or back after it went away: read
        // what it couldn't.
        .onChange(of: online) { _, now in
            if now {
                Task { await reconnected() }
                bringUpAnswer()
            }
        }
        // One from before you came that its Mac's feed has only now caught up with. Not one that
        // comes in after, with what you're doing here: it waits until you come to it.
        .onChange(of: row?.sideAnswer?.at) { _, at in
            if let at, opened, at <= came { bringUpAnswer() }
        }
        .onChange(of: scenePhase) { _, now in
            guard now == .active else { return }
            came = Int64(Date.now.timeIntervalSince1970 * 1000)
            bringUpAnswer()
        }
        // Its Mac says the mode it's in now: that's the one shown.
        .onChange(of: row?.mode?.id) { _, _ in modePicked = nil }
        .onChange(of: row?.acceptsAll) { _, _ in acceptAllPicked = nil }
        // What its Mac gives back of what Codealong held for it goes in the box as it comes.
        .task(id: "\(row?.returned.map(\.id) ?? [])\(canAct)\(conversation != nil)\(sending)") { takeReturned() }
        // Its bot, if it's the session one keeps going, whose asks to you show over its box.
        .onChange(of: store.tick, initial: true) { _, _ in readBotAsk() }
        // One answered or dismissed on its bot's page, or in another window, goes from here too.
        .onChange(of: store.asksClosed) { _, _ in readBotAsk() }
        .task(id: "\(botAsk?.asks.map(\.key) ?? []) \(online)") { await findNamedInAsk() }
        // A reply being written comes as a change the core reports.
        .onChange(of: store.tick) { _, _ in
            openAsked()
            guard watching, let conv = conversation else { return }
            let now = liveNow(conv)
            // The turn ended: the reply stays up until the conversation has it, so the list never
            // shrinks under where it's scrolled to.
            if now == nil, live != nil {
                Task {
                    await refresh()
                    live = liveNow(conv)
                }
            } else {
                live = now
            }
        }
        .onDisappear {
            here = false
            moveFollow = nil
            dropForkCopy()
            if store.showing == key { store.showing = nil }
            let gone = lease
            lease = UInt64.random(in: 1...UInt64.max)
            if watching, let conv = conversation {
                Task.detached { conv.unwatch(lease: gone) }
                watching = false
            }
        }
        // A message that didn't go is back in the box, and one to a bot's old session is its bot's
        // in another: say so.
        .onChange(of: store.sendNotes[key]) { _, _ in saySent() }
        // Why something attached can't go with the reply.
        .onChange(of: store.unattached[key], initial: true) { _, why in
            guard let why else { return }
            store.unattached[key] = nil
            said = why
        }
        // How what a swipe did to the session gone on from went, once its Mac says.
        .onChange(of: store.lateOutcomes) { _, _ in takeLateOutcome() }
        .lettingGo(of: $outcomes, saying: said, writing: draft)
    }

    /// The conversation, with the reply box over its foot.
    private var page: some View {
        ScrollViewReader { proxy in
            ScrollView {
                // Not lazy: a lazy stack scrolled to its end by the bottom anchor or `scrollTo` goes
                // by row heights it guessed, and on a phone it could stop there with no rows built
                // for what's on screen, a blank page until you dragged it. What's shown is the pages
                // of 60 items read so far, a few unless you scroll a long way back.
                VStack(alignment: .leading, spacing: 14) {
                    if hasOlder {
                        ProgressView()
                            .controlSize(.small)
                            .frame(maxWidth: .infinity)
                            .accessibilityLabel("Loading earlier")
                    } else if !loading && !items.isEmpty {
                        // Nothing says it's the start, as on the Mac: the first prompt does.
                        if let origin = row?.origin {
                            // Where it came from: a fork of another session, moved from it, or
                            // started by one, as its Mac's panel says it. It opens over this page
                            // while its Mac has it, archived or not.
                            if origin.title != nil {
                                Button(origin.words) { follow(origin.key) }
                                    .font(.caption)
                                    .frame(maxWidth: .infinity)
                            } else {
                                Text(origin.words).font(.caption).foregroundStyle(.tertiary).frame(maxWidth: .infinity)
                            }
                        }
                    }
                    // The call the card below shows has no line here: the card stands in its place
                    // at the conversation's end.
                    ConversationRows(shown: worksLine ? laidOut.filter { $0.row.kind != .running } : laidOut, open: $turnsOpen, opened: $runningOpened) { item in
                        if item.kind == .you {
                            ItemView(item: item, putBack: canAct && !boxless ? { putBack($0) } : nil, editFrom: canAct && item.editable && row?.edits == true ? { editing = item } : nil, forkFrom: canAct ? { forking(item, $0) } : nil)
                                .onGeometryChange(for: PromptPlace.self) { [viewTop] geo in
                                    PromptPlace(geo.frame(in: .global), top: viewTop)
                                } action: { place in
                                    promptPlaces[item.id] = place
                                }
                                .id(item.id)
                        } else {
                            // A message the session took back can go back in the box, whoever sent it.
                            ItemView(item: item, putBack: canAct && item.withdrawn && !boxless ? { putBack($0) } : nil, forkFrom: canAct ? { forking(item, $0) } : nil)
                        }
                    }
                    // A prompt on its way that starts a turn, over what comes of it, as it is once
                    // the conversation has it.
                    ForEach(outgoingShown.filter(\.beginsTurn)) { outgoingView($0) }
                    // A reply being written, each part a row of this stack, so it stays where it is
                    // as the conversation comes to have it.
                    if let live {
                        ForEach(live.left, id: \.id) { MarkdownText(text: $0.text) }
                        if !live.text.isEmpty { MarkdownText(text: live.text) }
                    }
                    // What it waits on, or what it's doing, for as long as its turn goes on, where
                    // the Mac's thread has its working line.
                    if let waits = row?.waitsOn, !(loading && items.isEmpty) {
                        WaitsOnLine(waits: waits)
                    } else if worksLine {
                        WorkingLine(call: laidOut.last { $0.row.kind == .running }?.items.first, tool: live?.tool, writes: live?.text.isEmpty == false, opened: $runningOpened)
                    }
                    // After the turn that's running, which these go into or wait on.
                    ForEach(outgoingShown.filter { !$0.beginsTurn }) { outgoingView($0) }
                    ForEach(heldShown, id: \.id) { m in
                        heldView(m)
                    }
                    // One taken out that's no longer held to say why under: its words are still
                    // yours to write again.
                    if let unheld, unheld.removing, !heldShown.contains(where: { $0.id == unheld.id }) {
                        UnheldView(unheld: unheld, putInBox: boxless ? nil : unheld.words.map { w in { addToBox(w) } }) { self.unheld = nil }
                    }
                    // Moved to another account: the conversation goes on in the copy there (on its
                    // Mac's board, or the core wouldn't name it), which opens over this page, as the
                    // Mac's row goes to it from its Moved to chip. Where its Mac says it goes on as
                    // that copy, the line in place of the box says so.
                    if let moved = row?.movedTo, row?.goesOnAs == nil, !(loading && items.isEmpty) {
                        Button(moved.says) { follow(moved.key) }
                            .font(.caption)
                            .frame(maxWidth: .infinity)
                    }
                    if loading && items.isEmpty {
                        ProgressView().frame(maxWidth: .infinity).padding(.top, 40)
                    }
                    if let problem {
                        Text(problem).font(.footnote).foregroundStyle(.red)
                    }
                    Color.clear.frame(height: 1).id("end")
                        // A move allowed here: on as the copy once the row names it.
                        .onChange(of: row?.movedTo?.key) { _, _ in followMove() }
                }
                .padding(.horizontal)
                .padding(.vertical, 12)
                .environment(\.runPlace, runPlace)
            }
            .scrollPosition($position)
            .defaultScrollAnchor(.bottom)
            // Dragging the conversation puts the keyboard away, and so does a tap on it, which still
            // reaches what was tapped. (Interactively, as Messages does it, it went only once the
            // drag reached the keyboard, which reading back rarely does.)
            .scrollDismissesKeyboard(.immediately)
            .accessibilityIdentifier("conversation")
            // Remote control turned on there, say: its Mac's commands are asked for now.
            .onChange(of: canAct) { _, now in
                if now { Task { await learnCommands() } }
            }
            .simultaneousGesture(TapGesture().onEnded {
                typing = false
                scroll.tapped = .now
            })
            .gesture(QueueSwipe(back: before != nil, moved: { swipe.moved($0) }, ended: swiped))
            .onScrollGeometryChange(for: Bool.self) { geo in
                geo.atEnd
            } action: { _, now in
                atBottom = now
            }
            // The top of what's in view, below the bars, in the conversation's coordinates. Its
            // height goes with it: a page too short to scroll is near the top without moving.
            .onScrollGeometryChange(for: ScrollSpot.Place.self) { geo in
                .init(offset: geo.contentOffset.y, inset: geo.contentInsets.top, bottom: geo.contentInsets.bottom, height: geo.contentSize.height, atEnd: geo.atEnd, scrolledUp: geo.scrolledUp)
            } action: { was, place in
                scrolled(from: was, to: place, proxy: proxy)
            }
            // A page that went in above while it scrolled goes in once it's still.
            .onScrollPhaseChange { _, phase in
                scroll.still = phase == .idle
                // You took it from there yourself, and how the page before went has had its say.
                if phase == .interacting {
                    scroll.follows = false
                    scroll.dragged = .now
                    scroll.settling = false
                    scroll.backToEnd = false
                    scroll.covered = false
                    outcomes.letGo()
                }
                if scroll.still, let waiting = scroll.waiting { show(waiting) }
                // More came in while it was on its way to the end.
                if scroll.still, scroll.late || (scroll.follows && !atBottom) { follow(proxy) }
            }
            .onChange(of: items.count) { _, _ in
                if atBottom || scroll.follows { proxy.scrollTo("end", anchor: .bottom) }
            }
            .onChange(of: [live?.left.last?.text, live?.text]) { _, _ in
                if atBottom || scroll.follows { proxy.scrollTo("end", anchor: .bottom) }
            }
            // The strip over the box is tall enough to put the newest out of view as it comes, with
            // the first of what's said coming in at once. Talking from here, as sending does, goes to
            // the newest, which is followed from then.
            .onChange(of: store.listening.on?.key == key) { _, now in
                guard now else { return }
                let (trip, began) = (scroll.trip, Date.now)
                Task {
                    try? await Task.sleep(for: .milliseconds(300))
                    // Unless you've scrolled since, or it stopped at once.
                    if scroll.trip == trip, scroll.dragged < began, store.listening.on?.key == key { toNewest(proxy: proxy) }
                }
            }
            .onChange(of: promptPlaces) { _, _ in repin() }
            .onChange(of: earlier?.id) { _, _ in repin() }
            // Another call's questions start folded, as the card did when it had its own state:
            // the card isn't there between the two to see it change.
            .onChange(of: pending?.id) { _, _ in questionsOpen = false }
            // So does another move to the top: it's another comment.
            .onChange(of: row?.raised?.at) { _, _ in raisedOpen = false }
            // It and the keyboard don't fit over a small screen's conversation together: opening
            // it puts the keyboard away, and writing folds it. Nor do it and the questions, whose
            // own answers bring up the keyboard too: opening either folds the other.
            .onChange(of: raisedOpen) { _, open in
                guard open else { return }
                (typing, questionsOpen) = (false, false)
                // Its bot's question has a field of its own (`AskCard`), whose focus isn't kept here.
                UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
            }
            .onChange(of: typing) { _, on in
                if on { raisedOpen = false }
            }
            // Opening the questions puts the reply box's keyboard away, and what's written there
            // stays: it would decline them, and with the keyboard up the card had only the room
            // between it and the top, a line or two of the question and none of its choices.
            .onChange(of: questionsOpen) { _, open in
                if open { (typing, raisedOpen) = (false, false) }
            }
            // Takes no room: it floats over the top of the conversation while it has a prompt.
            .overlay(alignment: .top) {
                VStack(spacing: 0) {
                    Color.clear
                        .frame(height: 0)
                        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { viewTop = $0 }
                    if let prompt = pinnedPrompt {
                        // A command you ran is pinned as it was typed, not as the report its Mac
                        // keeps of it (SessionThread.tsx `pinText`).
                        PinnedPrompt(text: prompt.input.map { "! \($0)" } ?? prompt.text) {
                            Task { await bringUp(prompt.id, proxy: proxy) }
                        }
                        .padding(.horizontal)
                        .padding(.top, 4)
                        .transition(.move(edge: .top).combined(with: .opacity))
                    }
                    if let opening = files.opening {
                        FileDownloadPill(file: opening.file, key: key) { files.cancel() }
                        .padding(.horizontal)
                        .padding(.top, 6)
                        .transition(.move(edge: .top).combined(with: .opacity))
                    }
                }
                .animation(.snappy, value: pinned)
                .animation(.snappy, value: files.opening?.id)
            }
            // Over the foot of the conversation, above the box, while you read back up it.
            .overlay(alignment: .bottom) {
                if scrolledUp {
                    ToNewest(size: sendSize + 8) { toNewest(proxy: proxy) }
                        .padding(.bottom, 10)
                        .transition(.scale(scale: 0.6).combined(with: .opacity))
                }
            }
            .animation(.snappy, value: scrolledUp)
            // A bar with a hard edge, as a PR's review box is: the conversation goes under it
            // rather than reading through what's over the box (how the last one went, which has
            // no glass of its own, was written over its words). The edge is the bar's own solid
            // ground, not `safeAreaBar` with a hard scroll edge: with an open question's keyboard
            // up, the conversation is squeezed to almost nothing, and the scroll pocket iOS puts
            // around it for such a bar shifted it down at each step of the keyboard's slide and
            // never back. Once answered, it was drawn far below where it was laid out, under the
            // box, with an empty screen above.
            .safeAreaInset(edge: .bottom) {
                bottom.background(.background, ignoresSafeAreaEdges: .bottom)
            }
        }
    }

    /// The session's menu: stop, rename, fork, where it came from, labels, done, move to top, snooze,
    /// quiet, seen or unread, pin, archive; then copying its ID, as the Mac's menu does.
    @ViewBuilder
    private var sessionMenu: some View {
        // Read once: each read is another copy of all its row has on the stack (`Apart`).
        let row = self.row
        // A swipe across the screen does it too, and what the line under the box says goes with it.
        if let onward {
            Button { goOn(to: onward) } label: {
                if let next = onward.waiting {
                    Label("Go to next", systemImage: "arrow.forward")
                    Text(next.title)
                } else {
                    Label("Finish", systemImage: "checkmark.circle")
                    Text("Nothing else waits on you")
                }
            }
            Divider()
        }
        if canStop {
            Button("Stop", systemImage: "stop.circle") { Task { await stop() } }
        }
        OpenPrs(prs: row?.prs ?? []) { pr in
            if let listed = store.pr(pr.key) { openPr(listed) } else if let url = URL(string: pr.url) { openURL(url) }
        }
        if row?.sides == true {
            Button("Ask on the side", systemImage: "bubble.left.and.text.bubble.right") { aside = SideAsk() }
                .disabled(!online)
        }
        CallButton(key: key)
        // While it works or you write, the box has no microphone: it listens from here then.
        if store.listening.on?.key == key {
            Button("Stop listening", systemImage: "mic.slash") { Task { await store.listening.stop() } }
        } else if store.canListen(key) {
            Menu("Listen", systemImage: "mic") { ListenKinds(key: key, asking: $listenAsking) }
        }
        // Its terminals of Codealong's own there, from a Mac that can show them.
        if online && terminals.known {
            Button("Terminal", systemImage: "terminal") { terminalShown = TerminalShown() }
        }
        // What it showed you, as the Mac's header has it on a chip.
        if let words = files.shown.all?.words {
            Button { files.shown.open = FilesOpen() } label: {
                Label("Files", systemImage: "paperclip")
                Text(words)
            }
        }
        // Where its harness keeps a name Codealong can set, or its bot has one, as the Mac's menu
        // offers it.
        if let ask = row?.rename {
            Button("Rename…", systemImage: "pencil") {
                renaming = Renaming(ask)
            }
            .disabled(!online)
        }
        // A copy that waits for your next message, shown once it's listed, from a Mac of 0.58 or
        // later; in the background on its Mac from one before.
        switch row?.fork {
        case .opens?:
            Button("Fork", systemImage: "arrow.triangle.branch") { Task { await openFork(at: .latest) } }
                .disabled(!canAct)
        case .notOffered?:
            EmptyView()
        default:
            Button("Fork", systemImage: "arrow.triangle.branch") { Task { await fork("") } }
                .disabled(!canAct)
        }
        // A running Claude Code session the Claude app reaches through its Remote Control: what
        // you type there goes to it where it runs, as the Mac's Open in Claude app does.
        if let url = row?.remoteControl.flatMap({ URL(string: $0) }) {
            Link(destination: url) {
                Label("Open in the Claude app", systemImage: "arrow.up.forward.app")
            }
        }
        // A full session a bot started opens the bot, as the Mac's Started by chip shows it: its
        // page has the session it keeps going and its earlier ones.
        if let by = row?.startedBy {
            Button(by.words, systemImage: "arrow.turn.left.up") { follow(BotView.prefix + by.bot) }
        } else if let origin = row?.origin, origin.title != nil {
            Button(origin.words, systemImage: "arrow.turn.left.up") { follow(origin.key) }
        }
        if let moved = row?.movedTo {
            Button(moved.says, systemImage: "arrow.turn.right.up") { follow(moved.key) }
        }
        // The sessions it has been messaging lately, and another that owns its PR, each opening
        // over the page where its Mac lists it, as the Mac's header has them on chips.
        ForEach(row?.peers ?? [], id: \.key) { p in
            Button { follow(p.key) } label: {
                Label(p.words, systemImage: p.pingPong ? "arrow.left.arrow.right.circle.fill" : "arrow.left.arrow.right")
                Text(Clock.text(p.detail, now: .now))
            }
            .disabled(!p.listed)
        }
        if let row {
            // Named as their Macs have them, archived ones too; one nothing here names isn't listed.
            ForEach(Array(store.prOwners(row).enumerated()), id: \.offset) { _, owner in
                // The core's words for its PRs ("#12 and #13"): a localized number would be #1,244.
                Button("\(owner.what)’s owner: “\(owner.title)”", systemImage: "person.crop.circle.badge.checkmark") { follow(owner.key) }
            }
        }
        // The browser tabs it works in or opened, as the Mac's header has them on chips, saying
        // where and when: a web page opens here, as the Mac's chip on another device opens it; one
        // on its Mac itself is only named.
        if let tabs = row?.browserTabs, !tabs.isEmpty {
            Section("Browser tabs") {
                ForEach(Array(tabs.enumerated()), id: \.offset) { _, tab in
                    Button {
                        if let url = URL(string: tab.url) { openURL(url) }
                    } label: {
                        Label(tab.label, systemImage: "globe")
                        Text(Clock.text(tab.says, now: .now))
                    }
                    .disabled(!tab.opens)
                }
            }
        }
        // The labels its Mac's sessions wear, each checked where it wears it, as the Mac's Labels ›.
        Menu("Labels", systemImage: "tag") {
            ForEach(store.labelChoices(key), id: \.by) { choice in
                Toggle(isOn: Binding(get: { choice.worn }, set: { on in Task { await relabel(choice.label.name, by: choice.by, on: on) } })) {
                    Label {
                        Text(verbatim: choice.label.name)
                    } icon: {
                        LabelTint.square(choice.label.color)
                    }
                }
            }
            Button("New label…", systemImage: "plus") {
                newLabel = ""
                naming = true
            }
        }
        .disabled(!online)
        // An orchestrator's session is neither marked done nor archived nor pinned, as its Mac's menu
        // has it: marked done or archived, its next look would only start another, and it leads the
        // list on its own. Turning it off is its Mac's.
        let orchestrating = row?.orchestrator != nil
        // An archived one has nothing left to end, as the Mac's menu has it: marked done, it would
        // only be Done again for days with nothing kept.
        if !orchestrating, row?.archived != true {
            Button(finishing ? "Wrapping up…" : "Mark as done", systemImage: "checkmark.circle") { Task { await markDone() } }
                .disabled(!online || finishing || archiving)
        }
        if row?.armsDone == true {
            DoneAfterButton(note: row?.doneAfter) { armed in Task { await setDoneAfter(armed) } }
                .disabled(!canAct || settingDoneAfter)
        }
        // An archived one is in no list to wait in or lead: unarchived, it can be.
        if row?.archived != true {
            // It joins the top of what waits on you rather than leaving it, so you stay here.
            Button(row?.outOfLine == true ? "Back in line" : "Move to top", systemImage: row?.outOfLine == true ? "arrow.uturn.down" : "arrow.up.to.line") { Task { await raise() } }
                .disabled(!online)
            // Its agent's word, which you can only clear: yours is Loud.
            if row?.clearsUrgent == true {
                Toggle("Urgent", systemImage: "light.beacon.max", isOn: Binding(get: { true }, set: { _ in Task { await clearUrgent() } }))
                    .disabled(!online)
            }
            if let raised = row?.raised, let by = raised.by, store.commentHidden(key, raised) {
                Button("Show \(by.name)’s comment", systemImage: "text.bubble") { hideComment(raised, false) }
            }
        }
        if let row, row.snoozes {
            SnoozeMenu(row: row, auto: { store.autoSnooze(key) }) { until, wake in
                Task { await snooze(until: until, wake: wake) }
            } pick: {
                snoozing = SnoozePick(id: key, title: "Snooze") { until in Task { await snooze(until: until) } }
            }
            .disabled(!online)
        }
        // Checked while it is, as on the Mac: its turns don't wait on you. Asked of the row as it is
        // then, which its Mac can change while the menu is open.
        Toggle(isOn: Binding(get: { self.row.map(store.isQuiet) == true }, set: { on in Task { await setQuiet(on) } })) {
            Label("Quiet", systemImage: "speaker.slash")
        }
        .disabled(!online)
        if let row, store.canBeLoud(row) {
            Toggle("Loud", systemImage: "speaker.wave.2", isOn: Binding(get: { row.loud }, set: { on in Task { await setLoud(on) } }))
        }
        // Opening it doesn't mark it seen, going on from it does: this does it and stays.
        if row?.seenable == true {
            Button("Mark as seen", systemImage: "eye") { store.markSeen(key) }
                .disabled(!online)
        }
        if row?.unreadable == true {
            Button("Mark as unread", systemImage: "envelope.badge") { Task { await markUnread() } }
                .disabled(!online)
        }
        if row?.archived == true {
            // Back in the lists, here and on its Mac; a message sent to it brings it back too.
            Button("Unarchive", systemImage: "tray.and.arrow.up") { Task { await unarchive() } }
                .disabled(!online)
        } else {
            if !orchestrating {
                // Pinned on its Mac, which lists it first there and here.
                Button(row?.pinned == nil ? "Pin" : "Unpin", systemImage: row?.pinned == nil ? "pin" : "pin.slash") { Task { await pin() } }
                    .disabled(!online)
            }
            // An orchestrator's bot's session is archived as any bot's: its next look starts
            // another from its notes. One an orchestrator keeps going itself isn't.
            if row?.keptByOrchestrator != true {
                // Where its Mac ends what it archives, as its own Archive does, it goes as Mark as
                // done goes, the worktree made for it removed now; an older Mac only archives it.
                Button(archiving ? "Archiving…" : "Archive", systemImage: "archivebox") { archive() }
                .disabled(archiving || finishing)
            }
        }
        if let id = row?.id, !id.isEmpty {
            Section {
                Button("Copy session ID", systemImage: "doc.on.doc") { UIPasteboard.general.string = id }
            }
        }
    }

    @ViewBuilder
    private var bottom: some View {
        Apart { bottomNotes }
            .modifier(DoneHelpersDialog(asked: $helpersAsk, ask: { $0.ask }) { asked, answer in
                if asked.goingOn != nil {
                    // What's next is read again as it's answered, leaving out the helpers it ends
                    // (for this choice alone: one its Mac doesn't end still waits), and one
                    // answered elsewhere meanwhile; with none, the end of what waits.
                    let ended = Set(answer.end)
                    let onward = Onward.of(after.filter { !ended.contains($0.key) }, goingThrough: true) ?? .end
                    if asked.cleanUp {
                        archiveGoingOn(to: onward, helpers: answer, speed: asked.speed)
                    } else {
                        doneGoingOn(to: onward, helpers: answer, speed: asked.speed)
                    }
                } else {
                    Task { await markDone(helpers: answer, stop: asked.stop, cleanUp: asked.cleanUp) }
                }
            })
    }

    @ViewBuilder
    private var bottomNotes: some View {
        // Read once, as in `sessionMenu`.
        let row = self.row
        VStack(spacing: 8) {
            if let pending {
                if pending.questions.isEmpty || pending.cannot != nil {
                    ApprovalCard(pending: pending, hosted: row?.hosted == true, answerWhere: row?.answerWhere, canAct: canAct, why: whyNot, answering: answering, held: outboxShown(pending), discardHeld: { m in Task { await discardHeld(m) } }, linkOpened: pending.link.map { store.linkOpened(key, $0) } ?? false, openLink: { link in
                        // Continue only once it opened, as the Mac's box has it, which says why not
                        // until it opens.
                        guard let url = URL(string: link.url) else {
                            said = Self.linkUnread
                            return
                        }
                        openURL(url) { opened in
                            if opened {
                                store.openedLink(key, link)
                                if said == Self.linkUnread || said == Self.linkUnopened { said = nil }
                            } else {
                                said = Self.linkUnopened
                            }
                        }
                    }, acceptAll: acceptsAll ? nil : { Task { await acceptAll(from: pending) } }) { choice in
                        Task { await answer(pending, choice) }
                    }
                } else {
                    QuestionsCard(key: key, pending: pending, canAct: canAct, why: whyNot, answering: answering, open: $questionsOpen, writing: typing, writingOwn: $writingAnswer, held: outboxShown(pending), usingHeld: usingHeld, useHeld: pending.heldAnswers ? { m in Task { await useHeld(pending, m) } } : nil, discardHeld: { m in Task { await discardHeld(m) } }) { answers in
                        Task { await answer(pending, .allow, questions: answers) }
                    } decline: {
                        Task { await answer(pending, .deny) }
                    }
                }
            }
            if let asked = row?.inputAsked {
                TerminalAsk(feed: terminals, asked: asked, mac: Names.short(row?.deviceName ?? ""), online: online, canAct: canAct, why: whyNot) { terminalShown = TerminalShown(first: $0) }
                    // The Mac gives each prompt a start time, even when it repeats. The tab's
                    // text arrives separately, so resetting on both could erase a fresh draft.
                    .id(row?.statusSince)
            }
            // Where the menu beside Send doesn't say it, not being there while the box is closed.
            if acceptsAll, !(canAct && replyOpen) { SessionNote(words: AcceptAll.on, symbol: "bolt.fill", tint: .red) }
            // Its terminal's screen, as read: plain words, not code or markdown.
            if let waits = row?.helperWaits {
                SessionNote(words: waits, symbol: "terminal", tint: .orange)
            }
            if let limit = row?.limit {
                // Snoozed from here as from its Snooze menu: it goes on to what's next, if anything.
                // Carried on as the box sends a message, as Try again is.
                LimitLine(note: limit, suggested: row?.suggestedSnooze, carryOn: canAct && prompt == nil && !boxless ? { carryOn(limit) } : nil, sending: store.carriedOn[key] == limit.at || store.messageOnTheWay(key), snoozes: online) { s in Task { await snooze(until: Date(ms: s.until), wake: s.why == .room ? .room : nil) } }
                    // Its row is read again as the limit lifts, which brings Carry on then, and as
                    // its Mac's few minutes before carrying it on by itself are up.
                    .task(id: limit.changesAt) {
                        guard let at = limit.changesAt else { return }
                        try? await Task.sleep(for: .seconds(max(0, Date(ms: at).timeIntervalSinceNow) + 1))
                        if !Task.isCancelled { store.refresh() }
                    }
            }
            if let limit = row?.accountLimit {
                // Snoozed from here as from the Mac's line: it goes on to what's next, if anything.
                AccountLimitLine(note: limit, snoozes: online) { s in Task { await snooze(until: Date(ms: s.until)) } }
                    // Its row is read again as the limit lifts, which takes the line away then.
                    .task(id: limit.liftsAt) {
                        guard let at = limit.liftsAt else { return }
                        try? await Task.sleep(for: .seconds(max(0, Date(ms: at).timeIntervalSinceNow) + 1))
                        if !Task.isCancelled { store.refresh() }
                    }
            }
            if let error = row?.apiError {
                // Sent as the box sends a message, so one that isn't running goes on where the box
                // would take it, as the Mac's goes on where Carry on would.
                ApiErrorLine(note: error, tryAgain: canAct && prompt == nil && !boxless ? { Task { await send(text: error.message) } } : nil, sending: store.messageOnTheWay(key))
            }
            // Its account signs in on its Mac, which does it for you here where it can (`signIn`).
            if let out = row?.signedOut {
                SessionNote(words: out, symbol: "person.crop.circle.badge.exclamationmark", tint: .orange)
                if let account = row?.signIn, macRow != nil {
                    Button("Sign in \(account.name)…", systemImage: "person.badge.key") { signingIn = account }
                        .font(.footnote)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            if let cut = row?.cutOff {
                CutOffLine(words: cut, carryOn: row?.carriesOn == true && canAct && prompt == nil && !boxless ? { Task { await carryOnCut() } } : nil, sending: sending)
            }
            FilterNotes(row: row)
            ForEach(AheadNote.notes(row), id: \.kind) { raised in
                if let by = raised.by {
                    if !store.commentHidden(key, raised) {
                        RaisedCard(raised: raised, by: by, whole: $raisedOpen, open: follow) { hideComment(raised, true) }
                    }
                } else {
                    AheadNote(raised: raised)
                }
            }
            if row?.aside == true {
                SessionNote(words: SessionNote.aside, symbol: "bubble.left.and.bubble.right", tint: .blue)
            }
            if let finished = row?.finished {
                SessionNote(words: finished.says, symbol: finished.sure ? "checkmark.seal.fill" : "checkmark.seal", tint: finished.sure ? .green : .secondary)
            }
            if let seen = row?.agentSeen {
                SessionNote(words: seen, symbol: "eye", tint: .secondary)
            }
            if let after = row?.doneAfter {
                DoneAfterLine(note: after, cancel: canAct ? { Task { await setDoneAfter(false) } } : nil, asking: settingDoneAfter)
            }
            if let botWaits { BotWaitsLine(words: botWaits) }
            if let commands = row?.background {
                BackgroundLine(background: commands) { background = BackgroundShown() }
            }
            if let said {
                Text(said).font(.footnote).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
            }
            OutcomeLines(outcomes: $outcomes)
            // With no box to have it in and under.
            if boxless, let goesOn {
                GoOnBar(on: goesOn)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            // Snoozed from here as from its Snooze menu: it goes on to what's next, if anything. A
            // limit's is the button beside what its note says of it.
            if let suggested = row?.suggestedSnooze, suggested.why == .reply, Date.now.ms < suggested.offeredTill, !boxless {
                SnoozeSuggestionLine(suggested: suggested) { Task { await snooze(until: Date(ms: suggested.until)) } }
            }
            // Its bot's asks to you still open, over its box, as the Mac shows them there (BotAsk.tsx
            // `BotAskOver`): answered here as on the bot's page. It, the raised comment and the
            // session's own questions don't fit open together.
            if let over = botAsk, !boxless {
                BotAskTray(over: over, crowded: typing || raisedOpen || questionsOpen, writingOwn: $writingAsk, opened: { (typing, raisedOpen, questionsOpen) = (false, false, false) }) { ask, act in
                    try await toldBot(over, ask, act)
                }
            }
            if let suggestions = row?.suggestions, !boxless {
                SuggestedRepliesView(suggestions: suggestions, blocked: canAct && !waitsElsewhere ? nil : whyNot ?? "It waits on you where it runs: answer that there first") { reply in
                    Task { await send(text: reply) }
                } edit: { reply in
                    draft = reply
                    typing = true
                } dismiss: {
                    Task {
                        do { try await store.dismissSuggestions(key) } catch { said = words(error) }
                    }
                }
            }
            if store.listening.on?.key == key {
                ListeningStrip()
            }
            CallStrip(key: key)
            // It goes on as its copy, which its Mac sends to in its place: the copy's box is what
            // you write in, over this page, as the Mac's panel gives it the copy's box.
            // What was written here goes into the copy's box as it opens, where nothing is written
            // there yet (`Store.carryDraft`); else it stays, offered to copy.
            if let copy = row?.goesOnAs {
                let left = !draft.isEmpty || !attached.isEmpty
                MovedNote(copy: copy, written: left ? draft : nil, goesWith: store.boxEmpty(copy.key)) {
                    store.carryDraft(from: key, to: copy.key)
                    follow(copy.key)
                }
            } else if let app = row?.hostApp {
                HostAppNote(app: app)
            } else {
                ReplyBox(open: replyOpen, size: sendSize, attach: canAttach ? { attachFrom = $0 } : nil, took: { attach($0) }, attachDisabled: sending) {
                    // What goes with the reply sits in the box, over what's written.
                    if canAttach && !attached.isEmpty {
                        AttachedRow(attachments: attached) { id in
                            store.detach(id, from: key)
                        }
                    }
                } field: {
                    ZStack(alignment: .leading) {
                        if draft.isEmpty {
                            Text(placeholder(full: replyOpen))
                                .foregroundStyle(.tertiary)
                                .lineLimit(2)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .allowsHitTesting(false)
                                .accessibilityHidden(true)
                        }
                        // A copied image pasted here goes with the reply, as a photo picked with + does.
                        WritingField(text: Binding(get: { draft }, set: { draft = $0 }), focused: $typing, label: placeholder(full: true), editable: canAct && !sending, pasted: canAttach ? { data in
                            if let data { attach(data) } else { said = "The image you copied couldn't be read." }
                        } : nil, reading: $reading, session: key) {
                            // ⌘⏎ on a keyboard sends and goes on, as on the Mac.
                            guard canSend else { return }
                            Task { await send(thenNext: true) }
                        } optionCommandReturn: {
                            // ⌥⌘⏎ sends, marks done after and goes on, as on the Mac.
                            guard canSend && (canSendDone || doneTyped != nil) else { return }
                            Task { await send(thenNext: true, doneAfter: doneTyped == nil) }
                        }
                    }
                } tools: {
                    // Where one that isn't running goes on is said here too, under its model.
                    if canAct && (resuming || showsModel) {
                        ModelMenu(rules: rules, resumePlace: $resumePlace, resumeModel: $resumeModel, resumeEffort: $resumeEffort, resumeMode: $resumeMode, switching: switching, height: sendSize, modePicked: modePicked, acceptsAll: acceptsAll) { model in
                            Task { await switchModel(model) }
                        } switchEffort: { effort in
                            Task { await switchEffort(effort) }
                        } switchMode: { mode in
                            Task { await switchMode(mode) }
                        } setAcceptAll: { on in
                            Task { await setAcceptAll(on) }
                        }
                    }
                    if canSendNow {
                        // Into the turn it's taking, at once: Claude Code's send now, Codex's steer.
                        Button {
                            Task { await send(now: true) }
                        } label: {
                            SendNowMark(size: sendSize)
                        }
                        .buttonStyle(.plain)
                        .disabled(!canSend)
                        .accessibilityLabel("Send now")
                        .accessibilityHint("Into the turn it's taking, rather than once the step it's on ends")
                    }
                } action: {
                    if let goesOn {
                        GoOnCaret(on: goesOn, size: sendSize)
                            .transition(.opacity)
                    }
                    if stopsHere {
                        Button {
                            Task { await stop() }
                        } label: {
                            StopMark(stopping: stopping, size: sendSize)
                                .contentShape(.circle.inset(by: -replyInset))
                        }
                        .buttonStyle(.plain)
                        .disabled(stopping)
                        .accessibilityLabel(stopping ? "Stopping" : "Stop this turn")
                    } else if listens {
                        ListenButton(key: key, size: sendSize)
                    } else {
                        sendButton
                    }
                }
                if let goesOnUnder {
                    GoOnLine(on: goesOnUnder)
                        .transition(.opacity)
                }
            }
        }
        .padding(.horizontal)
        .modifier(UnderBox(line: goesOnUnder != nil))
        // The line goes as the box opens to write in, and the keyboard comes up in its place.
        .animation(.snappy(duration: 0.25), value: goesOnUnder == nil)
        .attachPickers($attachFrom) { items in
            guard let mac = row?.device else { return }
            for item in items { store.attach(item, to: key, mac: mac) }
        } failed: { said = $0 }
    }

    private var sendButton: some View {
        Button {
            Task { await send() }
        } label: {
            SendMark(ready: canSend || sending, sending: sending, size: sendSize)
                // The margin around it takes a tap too.
                .contentShape(.circle.inset(by: -replyInset))
        }
        .buttonStyle(.plain)
        .disabled(!canSend)
        .accessibilityLabel(bangCommand(text: draft) ? "Run" : "Send")
        // Held, as Messages offers its send options: send and go straight on.
        .contextMenu {
            if canSendNow {
                Button {
                    Task { await send(now: true) }
                } label: {
                    Label("Send now", systemImage: "bolt")
                    Text("Into the turn it's taking")
                }
                .disabled(!canSend)
            }
            // `/done` alone sends nothing to go on from.
            if let onward, !doneAlone {
                Button {
                    Task { await send(thenNext: true) }
                } label: {
                    if let next = onward.waiting {
                        Label("Send and go to next", systemImage: "arrow.forward")
                        Text(next.title)
                    } else {
                        Label("Send and finish", systemImage: "checkmark.circle")
                        Text("Nothing else waits on you")
                    }
                }
                .disabled(!canSend)
            }
            // Goes on too while something else waits, as the Mac's does.
            if canSendDone {
                Button {
                    Task { await send(thenNext: onward?.waiting != nil, doneAfter: true) }
                } label: {
                    Label(onward?.waiting != nil ? "Send, mark done and go to next" : "Send and mark done", systemImage: "checkmark.circle")
                    Text("Marks done once finished without follow-up")
                }
                .disabled(!canSend)
            }
        }
    }

    /// The reply box is open while you write, and while something's written or attached, so it's
    /// still there to send once the keyboard goes.
    private var replyOpen: Bool { typing || !draft.isEmpty || !attached.isEmpty }

    /// Going on from here, while you go through what waits on you. Not while you write here, or your
    /// own answer to a question: what's next waits. A moved page has no box, so what it keeps
    /// written holds nothing up.
    private var goesOn: GoOn<SwipeOn>? {
        guard let onward, boxless || (draft.isEmpty && attached.isEmpty), !writingAnswer, !writingAsk else { return nil }
        return GoOn(next: onward, left: after.count, going: going(swipeDoes), offers: SwipeOn.offers(row: row, pending: pending, acted: replied), pickTime: pickSnooze, auto: store.autoSnooze(key), autoSnooze: { autoSnooze(goingOn: onward) }) { goOn(to: onward, doing: $0 ?? swipeDoes) }
    }

    /// The same, for the line under the box: not once it's open, with the keyboard coming up there.
    private var goesOnUnder: GoOn<SwipeOn>? { boxless || replyOpen ? nil : goesOn }

    /// Stop is in send's place while a turn runs and there's nothing to send.
    private var stopsHere: Bool {
        canStop && !sending && draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && attached.isEmpty
    }

    /// The microphone is in send's place while there's nothing to send, where it can listen. While
    /// it does, the strip over the box has its Stop.
    private var listens: Bool {
        !sending && prompt == nil && draft.isEmpty && attached.isEmpty && reading == 0 && store.listening.on?.key != key && store.calling.on == nil && store.canListen(key)
    }

    /// What's attached to the reply, kept with its draft.
    private var attached: [Attachment] { store.attached[key] ?? [] }

    /// Images can go with what's written: not with a deny, which only takes words.
    private var canAttach: Bool { canAct && !denying && !waitsElsewhere }

    private func attach(_ picture: Data) {
        guard let mac = row?.device else { return }
        store.attach(picture: picture, to: key, mac: mac)
    }

    /// Only a Mac with remote control on takes a reply or an answer from here.
    private var canAct: Bool { whyNot == nil }

    /// The Mac it's on, as the list of Macs has it.
    private var macRow: DeviceRow? { store.devices.first { $0.key == row?.device } }

    /// It has no box here, since its Mac sends it nothing: it moved and goes on as a copy
    /// (`SessionRow.goesOnAs`), or another app runs it (`SessionRow.hostApp`).
    private var boxless: Bool { row?.goesOnAs != nil || row?.hostApp != nil }

    /// Its Mac is connected: naming it changes only how it's listed, so it needs no remote control.
    private var online: Bool {
        guard let row else { return false }
        return store.devices.contains { $0.key == row.device && $0.online }
    }

    private var canSend: Bool {
        let words = !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        // Images alone are a reply too, once each is kept on its Mac; a deny takes only words.
        let attachments = !attached.isEmpty && !denying
        // A command led by `!` runs on its Mac whatever the session waits on there, and `/done`
        // alone is for its turn, not an answer.
        let elsewhere = waitsElsewhere && !bangCommand(text: draft) && doneTyped == nil
        return canAct && !sending && !elsewhere && (words || attachments) && reading == 0 && !attached.contains(where: \.underWay)
    }

    /// What's written can go into the turn it's taking at once: not `/done`, which goes one way.
    private var canSendNow: Bool { canAct && row?.steerable == true && prompt == nil && doneTyped == nil }

    /// What's written can be marked done after the turn it starts: a message to it, not one that
    /// answers what it waits on, nor a command (`/done` itself, `!`, `/fork`, `/side`).
    private var canSendDone: Bool {
        canAct && row?.sendsDone == true && prompt == nil && doneTyped == nil && !bangCommand(text: draft) && !Self.forks(draft) && SideAsk.question(in: draft.trimmingCharacters(in: .whitespacesAndNewlines)) == nil
    }

    /// What's written is `/fork`, with a prompt for the copy or without.
    private static func forks(_ text: String) -> Bool {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return text == "/fork" || text.hasPrefix("/fork ")
    }

    /// Its turn is running and its Mac can stop it.
    private var canStop: Bool { canAct && row?.stoppable == true }

    /// What it waits on you for at its prompt, which what you write would answer: not a schedule's
    /// commands (`Pending.schedule`), which wait with its turn over, so the box is as it is without.
    private var prompt: Pending? { pending?.schedule == nil ? pending : nil }

    /// It waits on a call that can be answered here: what you send denies it and says that instead.
    private var denying: Bool { prompt != nil && prompt?.cannot == nil }

    /// It waits on something that can only be answered where it runs: a message waits until it's
    /// answered there.
    private var waitsElsewhere: Bool { pending?.cannot != nil }

    /// How it takes a reply: where it goes on while it isn't running, its model while it is.
    private var rules: ReplyRules {
        ReplyRules(row: row, way: way, choices: row.flatMap { store.choices[$0.device] }, resumePlace: resumePlace, wakes: pending?.wake != nil)
    }
    private var account: StartAccount? { rules.account }
    private var resuming: Bool { rules.resuming }
    private var resumeAt: StartPlace? { rules.resumeAt }
    private var resumeTakesModel: Bool { rules.resumeTakesModel }
    private var switchesModel: Bool { rules.switchesModel }
    private var showsModel: Bool { rules.showsModel }

    /// The box's words before you write: in `full`, how a message gets there; folded, who it goes to.
    private func placeholder(full: Bool) -> String {
        replyWords(why: whyNot, pending: prompt, account: row?.account) {
            let words = store.replyPlaceholder(key, way: way, resumePlace: resuming ? resumeAt?.id : nil, behind: resuming && resumeAt?.behind == true)
            return full ? words.full : words.short
        }
    }

    private var whyNot: String? { store.cannotReach(row) }

    /// Where the commands its agent wrote for you run, for the Run beside a shell block: on its
    /// Mac, where it can be acted on from here.
    private var runPlace: RunPlace? {
        guard canAct, let conversation, let row else { return nil }
        return RunPlace(conversation: conversation, mac: Names.short(row.deviceName), account: row.account, commandsKnown: commands > 0) { said = $0 }
    }

    /// The conversation's line for the call the card below shows, questions to answer or a call to
    /// allow (the core's `cardShows`), which the conversation leaves out, as the Mac's
    /// questionsBox.ts has it since 2026-11-13: it said the call again just above the card. Folded,
    /// the questions card's head still says them, and opens them.
    private var cardLine: String? {
        guard let pending, let last = items.last, cardShows(last: last, pending: pending) else { return nil }
        return last.id
    }

    private func open() async {
        here = true
        store.showing = key
        came = Int64(Date.now.timeIntervalSince1970 * 1000)
        if store.slidIn?.key == key { store.slidIn = nil }
        saySent()
        guard conversation == nil, let conv = store.conversation(key) else {
            // Back on it from what covered it: an answer that came meanwhile comes up now, and a
            // session Codealong runs is followed again, since leaving it (for a session a link in
            // it opened) stopped that.
            bringUpAnswer()
            if !watching, let conv = conversation, row?.hosted == true {
                await follow(conv)
                live = liveNow(conv)
                // What it wrote while it wasn't followed, its turn's end among it.
                await refresh()
            }
            return
        }
        conversation = conv
        terminals.use(conv)
        // Read before (opened, or prefetched as the next that waits on you): it shows at once,
        // and its Mac is asked only for what came since.
        let kept = conv.kept()
        if !kept.isEmpty {
            show(kept)
            loading = false
        }
        // Moved on to from another: say how that one went.
        if let outcome = store.outcome {
            outcomes = [outcome]
            store.outcome = nil
        }
        takeLateOutcome()
        await refresh()
        // Opened from the feeds saved before its Mac answered (the app was just opened, or a link
        // opened it): what was kept shows meanwhile, and it's read again the moment the Mac is
        // connected (every two seconds where it says it is but didn't answer), for half a minute.
        var readOnline = false
        for tick in 1...150 where problem != nil && !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(200))
            guard problem != nil else { break }
            if (online && !readOnline) || tick % 10 == 0 {
                readOnline = readOnline || online
                await refresh()
            }
        }
        loading = false
        // A turn longer than the first page: the prompt behind it, to pin from the start.
        await lookBack()
        // The next that waits on you is read now, so it shows at once when you go on to it.
        opened = true
        // `/side` typed for a test, once it's up.
        if let typed = store.sideWhenOpen, let question = SideAsk.question(in: typed) {
            store.sideWhenOpen = nil
            aside = SideAsk(question: question)
        }
        bringUpAnswer()
        // Pressed for a test (`PRESS=… scripts/run.sh`), once it's up; the side conversations'
        // sheet takes its own (`side:`).
        if let press = store.pressWhenOpen, !press.hasPrefix("side:"), !press.hasPrefix(BotView.prefix) {
            store.pressWhenOpen = nil
            await pressed(press)
        }
        // A session Codealong runs sends its reply as it's written, while it's shown here.
        if row?.hosted == true {
            await follow(conv)
            live = liveNow(conv)
        }
    }

    /// Messages from here its Mac took that the conversation doesn't show yet.
    /// The messages its harness holds, but those sent into the turn from here, which show as sent
    /// in their place, and those taken out from here.
    private var heldShown: [HeldMessage] {
        let steered = Set((store.outgoing[key] ?? []).compactMap { o -> String? in
            if case .steer(let id) = o.how { id } else { nil }
        })
        let removed = Set((store.removals[key] ?? []).map(\.id))
        return (row?.queued ?? []).filter { !steered.contains($0.id) && !removed.contains($0.id) }
    }

    /// A message it holds, with what can be done to it from here: Send now while the turn would
    /// take it sooner, and Edit and Remove then too, or wherever Codealong holds it (the row's
    /// `unqueues`), as for a session it runs, whose agent may take nothing mid-turn.
    private func heldView(_ m: HeldMessage) -> HeldView {
        var view = HeldView(message: m, busy: removingHeld, why: unheld?.id == m.id ? unheld?.why : nil)
        guard canAct else { return view }
        if row?.steerable == true {
            view.sendNow = { Task { await steer(m) } }
        }
        guard row?.unqueues == true else { return view }
        view.remove = { Task { await removeHeld(m) } }
        // Codealong's own words, and another session's, aren't yours to rewrite.
        if m.notYours == nil, let words = store.heldWords(key, m) {
            view.edit = { Task { await editHeld(m, words: words) } }
        }
        return view
    }

    /// What its Mac gave back of what Codealong held for it, as the turn those waited for was
    /// stopped or ended on an error, goes in the box after what's written there, once each, as
    /// each Mac's box takes them (drafts.ts `returnQueued`), without bringing the keyboard up. Not
    /// where nothing can be sent from here: its Mac's own box has them then. Nor while what's in
    /// the box is on its way (a deny with your words, a `!` command), which empties it once it's
    /// gone: they go in once that's over.
    private func takeReturned() {
        guard canAct, !boxless, let conv = conversation else { return }
        // Gathered while the box is busy, so what a Mac's box takes meanwhile, which its Mac then
        // lists no more, still comes here.
        // Its Mac's latest order goes for what it lists still, after those it lists no more.
        let current = row?.returned ?? []
        let listed = returnedWaiting.filter { w in !current.contains { $0.id == w.id } } + current
        if sending {
            returnedWaiting = listed
            return
        }
        returnedWaiting = []
        guard let words = conv.takeReturned(listed: listed) else { return }
        draft = Self.adding(words, after: draft)
    }

    /// `words` after what's written in a box, which keeps its indenting, as the Mac's `addToDraft`
    /// keeps it. A bot's box takes what its session gave back the same way.
    static func adding(_ words: String, after written: String) -> String {
        guard let end = written.lastIndex(where: { !$0.isWhitespace }) else { return words }
        return written[...end] + "\n\n" + words
    }

    /// The reply being written now, as the core has it, given whether a message from here that
    /// starts a turn is on its way into it, and how far the page shows the conversation
    /// (`Conversation::live`). A message that left it just now is read for at once, and stays where
    /// it was until the page shows the conversation with it.
    private func liveNow(_ conv: Conversation) -> Live? {
        let now = conv.live(lease: lease, yoursOnTheWay: outgoingShown.contains(where: \.starts), shown: items.last?.id)
        if now?.read == true { Task { await refresh() } }
        return now
    }

    /// Carries on one Codealong runs whose turn was cut off, as Carry on on its Mac does: its Mac
    /// takes it up in Codealong again and tells it once to carry on.
    private func carryOnCut() async {
        guard let conv = conversation else { return }
        sending = true
        defer { sending = false }
        do {
            let sent = try await Task.detached { try conv.carryOn() }.value
            said = sent.message
            store.wrote(to: key)
        } catch {
            said = words(error)
        }
    }

    /// One is being taken out: Claude Code gives back all it holds and they go in again under new
    /// ids, so nothing else is done to them until it's over.
    private var removingHeld: Bool { store.removals[key]?.contains(where: \.going) == true }

    /// The conversation as rows, the turn before a prompt on its way from here folded.
    private var laidOut: [Shown] {
        laid.rows(items, status: row?.status ?? .idle, inCard: cardLine, onTheWay: outgoingShown.contains(where: \.beginsTurn))
    }

    /// The line at the conversation's end while its turn goes on (`WorkingLine`), which has the call
    /// it's running.
    private var worksLine: Bool { row?.worksOn == true && !(loading && items.isEmpty) }

    private func outgoingView(_ o: Outgoing) -> OutgoingView {
        OutgoingView(outgoing: o, held: o.held(in: row), working: row?.status == .working) { store.dismissOutgoing(key, id: o.id) }
    }

    /// Messages on their way from here, but those its harness lists among what it holds, which
    /// show there once.
    private var outgoingShown: [Outgoing] {
        let held = Set(heldShown.map(\.id))
        return (store.outgoing[key] ?? []).filter { o in
            if o.read { return false }
            guard case .sent(_, _, let id?) = o.state else { return true }
            return !held.contains(id) && !removingHeld
        }
    }

    /// Sends a queued message into the turn now.
    private func steer(_ message: HeldMessage) async {
        unheld = nil
        if let why = await store.steer(key, message: message) {
            unheld = Unheld(id: message.id, why: why)
        }
    }

    /// Takes a queued message out, so it's never sent.
    private func removeHeld(_ message: HeldMessage) async {
        unheld = nil
        if let why = await store.unqueue(key, message: message) {
            unheld = Unheld(id: message.id, why: why, removing: true)
        }
    }

    /// Takes a queued message out and puts its words in the box, to change and send from there. It
    /// comes out as you start rather than changing where it's held once you're done: a turn takes
    /// in what it holds as a step ends, often sooner than you'd finish. Its words reach the box
    /// only once it's out, so one the turn took first isn't there to send twice.
    private func editHeld(_ message: HeldMessage, words: String) async {
        unheld = nil
        if let why = await store.unqueue(key, message: message) {
            unheld = Unheld(id: message.id, why: why, removing: true, words: words)
        } else {
            addToBox(words)
        }
    }

    /// A message the session took back, in the box after what's written there, as the Mac's Put
    /// back does: once, though it's put back again.
    private func putBack(_ words: String) {
        if !draft.contains(words) { addToBox(words) }
    }

    /// Words of a held message in the box, after what's written there.
    private func addToBox(_ words: String) {
        let written = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        draft = written.isEmpty ? words : written + "\n\n" + words
        unheld = nil
        typing = true
    }

    /// Brings up what a side conversation answered as you come to the session, as a Mac's window
    /// does (side.ts `useSideAnswer`), once for each answer, by its id: the sheet shows it as the open
    /// one or as one closed since, as its Mac says then, which a saved feed can be behind. Not over
    /// what you're writing or another sheet, and it's left waiting on you for that: reading it
    /// doesn't mark the session seen, going on from it does.
    private func bringUpAnswer() {
        guard let answer = row?.sideAnswer, online, store.showing == key, aside == nil, editing == nil, snoozing == nil, renaming == nil, draft.isEmpty, store.bringUp(key, answer) else { return }
        aside = SideAsk(reading: answer.id)
    }

    private var awaitingRecord: Int {
        (store.outgoing[key] ?? []).count { if case .sent = $0.state { true } else { false } }
    }

    /// Reads what came since a few times over the seconds after its Mac takes a message, rather
    /// than waiting for the Mac's feed to say the session moved: the message shows taken as soon
    /// as the session's record has it. One a busy session holds until its turn ends shows when
    /// the feed says so.
    private func followSent() async {
        for wait in [200, 300, 500, 500, 750, 1000, 1500, 2000, 3000] {
            guard awaitingRecord > 0 else { return }
            try? await Task.sleep(for: .milliseconds(wait))
            guard !Task.isCancelled else { return }
            await refresh()
        }
    }

    /// Has its bot's Mac do `act` with an ask of its from over this session's box, as on its page:
    /// what it did is said over the box, or by the next once it goes on; why it didn't, on the ask.
    private func toldBot(_ over: BotAskOver, _ ask: BotAskView, _ act: BotAskAct) async throws {
        guard let talk = store.botTalk(over.key) else { return }
        let asked = askedNow()
        let result = try await Task.detached { try act.settle(ask, with: talk) }.value
        withAnimation(.snappy) {
            store.closedAsk(ask.key, of: over.key)
            readBotAsk()
        }
        said = result
        // Its next ask takes its place; the last one leaves nothing of the bot's to answer here, unless
        // its harness waits on something too, which its Mac says, since the card can still be on its way.
        guard botAsk == nil, await asksMore() == false else { return }
        done(result, asked: asked, thenNext: goesOnBySelf(.botAsk, asked: asked))
    }

    /// Its bot's asks still open, for over the box, where it's the session its bot keeps going, and
    /// what waits to go to that bot.
    private func readBotAsk() {
        let now = row?.bot.flatMap { $0.current ? store.sessionBotAsk(key, bot: $0.id) : nil }
        if now != botAsk { botAsk = now }
        let waits = row?.bot.flatMap { $0.current ? store.sessionBotWaits(key, bot: $0.id) : nil }
        if waits != botWaits { botWaits = waits }
    }

    private func refresh() async {
        guard let conv = conversation else { return }
        do {
            show(try await Task.detached { try conv.refresh() }.value)
            problem = nil
        } catch {
            problem = words(error)
        }
        await readPending()
        await learnCommands()
        // On its own: opening the page, and following its reply, don't wait for its Mac to look.
        Task { await findNamed() }
    }

    /// Links to the files its replies name, as code or from its folder, that its Mac says are there
    /// (the core's `find_named`): asked whenever it's read, each once, and one that wasn't there again
    /// a while later.
    private func findNamed() async {
        guard online, let conv = conversation else { return }
        if await Task.detached(operation: { conv.findNamed() }).value, conv === conversation { show(conv.kept()) }
    }

    /// Links to those its bot's question over the box names, too (`BotTalk.findNamed`).
    private func findNamedInAsk() async {
        guard online, let over = botAsk, let talk = store.botTalk(over.key) else { return }
        if await Task.detached(operation: { talk.findNamed() }).value { readBotAsk() }
    }

    /// Which commands its Mac's shell takes, for Run on the blocks with no language, where it can
    /// be acted on from here: asked whenever it's read, since the Mac may have been away, or had
    /// remote control off, when it was opened. The core asks its Mac once a minute at most.
    private func learnCommands() async {
        guard canAct, let conv = conversation else { return }
        commands = await Task.detached { conv.learnCommands() }.value
    }

    /// What it waits on you for, which comes from the Mac only when it's waiting. Only the latest
    /// read counts: the Mac answers them in any order, and one that was overtaken could bring back
    /// a request that's gone.
    private func readPending() async {
        guard let conv = conversation else { return }
        pendingRead += 1
        let read = pendingRead
        guard row?.status == .needs else {
            pending = nil
            heldNext = false
            return
        }
        let now = await waitsOn(conv, after: answered, read: read)?.pending
        guard read == pendingRead else { return }
        pending = besidesAnswered(now)
        if heldNext, pending != nil { waitsAgain() }
    }

    /// What its Mac says it waits on you for, past the moment it says what you've answered here, `p`, by
    /// another id (`promptClosing`): it's asked again until it doesn't, or that's another. Nil where its
    /// Mac doesn't say, or a later read than `read` was asked for meanwhile.
    private func waitsOn(_ conv: Conversation, after p: AnsweredPrompt?, read: Int? = nil) async -> Left? {
        while read == nil || read == pendingRead {
            guard let left = await Task.detached(operation: { try? Left(pending: conv.pending()) }).value else { return nil }
            guard let p, let now = left.pending, asking(now) != asking(p.prompt), promptClosing(answered: p, now: now, at: Date.now.ms) else { return left }
            guard (try? await Task.sleep(for: .milliseconds(250))) != nil else { return nil }
        }
        return nil
    }

    /// `now`, what its Mac says it waits on, but for what you've answered here.
    private func besidesAnswered(_ now: Pending?) -> Pending? {
        now.map(asking) == answered.map { asking($0.prompt) } ? nil : now
    }

    /// Another message held for it came up once one was answered here: it waits on you still, here
    /// and among what's next, and the note no longer says nothing else does.
    private func waitsAgain() {
        heldNext = false
        store.waitsAgain(key)
        acted = false
        if let s = said, s.hasSuffix(Self.nothingElse) {
            said = String(s.dropLast(Self.nothingElse.count))
            actedSaid = said
        }
    }

    private static let nothingElse = " Nothing else waits on you."


    /// Waits for the discards on their way to its Mac to be done, so an answer to `p`, which lets
    /// Codealong send what it holds, can't send one you discarded just before. Says whether the
    /// answer can still go: not when its Mac refused one (it's held again, and the note says
    /// why), nor when what it waits on is another asking now, as its Mac says it after the wait.
    private func discardsLanded(for p: Pending) async -> Bool {
        guard !discarded.isEmpty, let conv = conversation else { return true }
        let refused = discardsRefused
        while !discarded.isEmpty { try? await Task.sleep(for: .milliseconds(50)) }
        guard discardsRefused == refused else { return false }
        let now = try? await Task.detached { try conv.pending() }.value
        guard now.map(asking) == asking(p) else {
            said = "What it waits on changed meanwhile: look at it again."
            await readPending()
            return false
        }
        return true
    }

    /// `p` was answered here: it isn't offered again, and its card and the answers drafted for
    /// it go. Says whether that was what the card showed: not when it already shows another
    /// asking, read while the answer was on its way, which still waits on you.
    private func answeredHere(_ p: Pending) -> Bool {
        let gone = AnsweredPrompt(prompt: p, at: Date.now.ms)
        answered = gone
        if let pending, !promptClosing(answered: gone, now: pending, at: gone.at) { return false }
        // A read that set out before knows nothing of the answer, and could bring its card back.
        pendingRead += 1
        pending = nil
        store.forgetAnswers(key)
        return true
    }

    /// The scroll view moved, or what's in it changed size.
    private func scrolled(from was: ScrollSpot.Place, to place: ScrollSpot.Place, proxy: ScrollViewProxy) {
        scroll.top = place.top
        // The bars' inset arriving as the screen comes in (after a first layout without it, when
        // the conversation was kept from before) moves the scroll view to its top, though its
        // position still says the end: until you scroll it, it goes back. Left there, it read the
        // page before as if you'd scrolled up, and held your place at the top of that.
        if scroll.settling && place.inset != was.inset && !place.atEnd && scroll.hold == .none {
            scroll.backToEnd = true
            position.scrollTo(edge: .bottom)
        }
        if scroll.backToEnd {
            guard place.atEnd else { return }
            scroll.backToEnd = false
        }
        // After the bars' inset is dealt with, so the top it flashes to as the screen comes in
        // doesn't show the button.
        if place.scrolledUp != scrolledUp { scrolledUp = place.scrolledUp }
        // What's over the box grew while the newest was in view (how the last one went, said once
        // its Mac answered; a card; the keyboard): the newest stays in view rather than going under
        // it. However little it grew: at the end is within a few lines of it, and a line said
        // would hide the conversation's last. By the mark at its end, as new items keep it there:
        // the position already says the end, so asking it for the end again changed nothing. It can
        // be said in two: that it's no longer at the end, with nothing scrolled nor added, then how
        // far what's over the box grew, as when a line comes up there as a turn ends, which was left
        // over a short reply. Not before that's in: an animated scroll with nowhere to go yet leaves
        // the scroll view animating for good.
        let grew = place.bottom > was.bottom + 0.5
        if (was.atEnd || scroll.covered || scroll.follows) && grew && scroll.hold == .none {
            scroll.sent = .now
            withAnimation(.snappy) { proxy.scrollTo("end", anchor: .bottom) }
            // It can go nowhere, the position saying the end already, or be left short.
            Task {
                try? await Task.sleep(for: .milliseconds(600))
                if scroll.follows, !atBottom, scroll.still, scroll.hold == .none { follow(proxy) }
            }
        }
        let moved = abs(place.offset - was.offset) >= 1 || abs(place.height - was.height) >= 1
        scroll.covered = (was.atEnd || scroll.covered) && !place.atEnd && !grew && !moved
        // What comes in at the end can be taller than those few lines, and come in more than one
        // layout (a working line, then the reply), so whether it's followed isn't by where it is but
        // by whether anything took it from the end: you, a prompt gone to (`bringUp`), what you
        // opened there yourself, whose start would go off the top, or iOS scrolling to the top.
        let taller = place.height > was.height + 0.5
        if place.atEnd {
            (scroll.follows, scroll.late) = (true, false)
        } else if taller, Date.now.timeIntervalSince(scroll.tapped) < 0.6 {
            scroll.follows = false
        } else if taller, scroll.follows, scroll.hold == .none {
            if scroll.still { follow(proxy) } else { scroll.late = true }
        } else if !taller, place.offset < was.offset - 1, place.height > was.height - 1, Date.now.timeIntervalSince(scroll.sent) > 1, !scroll.settling {
            scroll.follows = false
        }
        // A page went in above: what's in view moves down with it, so it holds still. At the end,
        // or in a conversation shorter than the screen, the scroll view has done it already. By the
        // offset, not `top`: a short conversation sits at the bottom by a top inset that changes
        // with its height. (A position's y is `top`, the offset with the inset.)
        switch scroll.hold {
        case .pageIn where place.height != was.height:
            let short = (place.height - was.height) - (place.offset - was.offset)
            if abs(short) > 0.5 {
                scroll.hold = .scrolling(to: place.top + short)
                position.scrollTo(y: place.top + short)
                scroll.top += short
            } else {
                scroll.hold = .none
                repin()
            }
        case .scrolling(let to) where abs(place.top - to) < 1:
            scroll.hold = .none
            // After this layout's prompts have said where they are, which comes after this.
            Task { repin() }
        default:
            break
        }
        readOlderIfNear()
    }

    /// Reads the page before what's read.
    private func older() async {
        guard let conv = conversation, hasOlder, !loadingOlder, scroll.waiting == nil else { return }
        loadingOlder = true
        let all = try? await Task.detached { try conv.older() }.value
        loadingOlder = false
        guard let all else { return }
        show(all)
        // Still near the top, or too short to scroll up at all: the page before that too.
        readOlderIfNear()
        Task { await findNamed() }
    }

    /// Shows the conversation as the core has it now. A page that went in above waits for the
    /// scroll view to be still: moved while it scrolls, what's in view would jump back with the
    /// scroll's own motion. Once in, the geometry action holds what's in view where it was.
    private func show(_ all: [Item]) {
        guard let conv = conversation else { return }
        let above = !items.isEmpty && all.first?.id != items.first?.id
        if above && !scroll.still {
            scroll.waiting = all
            return
        }
        scroll.waiting = nil
        if above {
            scroll.hold = .pageIn
            // A page that changes no height (calls folded into a run already shown) has nothing
            // to hold.
            Task {
                try? await Task.sleep(for: .milliseconds(250))
                if scroll.hold != .none {
                    scroll.hold = .none
                    repin()
                    // Nothing moved to say it's near the top still: the page before, if it is.
                    readOlderIfNear()
                }
            }
        }
        let grew = all.last?.id != items.last?.id
        items = all
        let here = conv.repoHere()
        if here != repoHere { repoHere = here }
        hasOlder = conv.hasOlder()
        // Messages sent from here that the conversation has now are in it: their bubbles go.
        if let conversation { store.shown(key, conv: conversation) }
        // What it ends on now may be the reply being written, which isn't then shown twice, or a
        // message before it, after which it's a reply of its own.
        if grew, watching { live = liveNow(conv) }
        if above { Task { await lookBack() } }
    }

    /// Your prompt before the pages read, when what's read doesn't start with one, to pin while
    /// you read what came of it. The core keeps the pages it reads for scrolling up.
    private func lookBack() async {
        guard let conv = conversation, hasOlder, let first = items.first, first.kind != .you else {
            earlier = nil
            return
        }
        let found = try? await Task.detached { try conv.promptBefore() }.value
        // A page read meanwhile asks again for its own.
        if items.first?.id == first.id { earlier = found }
    }

    private func readOlderIfNear() {
        // Once the scroll view has laid out what's read: until then it doesn't know where it is.
        guard hasOlder, !loadingOlder, scroll.waiting == nil, scroll.hold == .none, !items.isEmpty, scroll.top < nearTop else { return }
        Task { await older() }
    }

    /// Your prompt pinned over the top: one read, or the one before the pages read.
    private var pinnedPrompt: Item? {
        guard let pinned else { return nil }
        if earlier?.id == pinned { return earlier }
        return items.first { $0.id == pinned }
    }

    /// Pins the prompt behind what's in view once the whole of it is above the top: the latest that
    /// starts above it, unless it's still partly in view; with none read up there, the one before
    /// the pages read.
    private func repin() {
        // Until the page going in above is held, your prompts are measured where it pushed them.
        guard scroll.hold == .none else { return }
        let behind = items.last { $0.kind == .you && (promptPlaces[$0.id] ?? .below) != .below }
        let next: String?
        if let behind {
            next = promptPlaces[behind.id] == .gone ? behind.id : nil
        } else if let earlier, !items.contains(where: { $0.id == earlier.id }) {
            next = earlier.id
        } else {
            next = nil
        }
        if next != pinned { pinned = next }
    }

    /// Keeps the newest in view as more comes in there.
    private func follow(_ proxy: ScrollViewProxy) {
        (scroll.late, scroll.sent) = (false, .now)
        proxy.scrollTo("end", anchor: .bottom)
    }

    /// Brings one of your prompts to the top of the view, reading back to it when it's before the
    /// pages read.
    private func bringUp(_ id: String, proxy: ScrollViewProxy) async {
        scroll.trip += 1
        scroll.follows = false
        let trip = scroll.trip
        while !items.contains(where: { $0.id == id }) || scroll.hold != .none {
            // A page already on its way, waiting for the scroll to stop or being held comes first.
            if loadingOlder || scroll.waiting != nil || scroll.hold != .none {
                try? await Task.sleep(for: .milliseconds(50))
            } else {
                // A page can grow nothing but the first line (an orchestrator's looks that found
                // nothing, folded into the one shown), which takes the page's first id.
                let had = (items.count, items.first?.id)
                await older()
                if items.count == had.0 && items.first?.id == had.1 && scroll.waiting == nil { return }
            }
            // Gone down to the newest meanwhile, or to another prompt: that's where it stays.
            guard scroll.trip == trip else { return }
        }
        scroll.settling = false
        scroll.backToEnd = false
        withAnimation(.snappy) { proxy.scrollTo(id, anchor: .top) }
    }

    /// Back down to the newest from reading up the conversation. By the mark at its end, as new
    /// items keep it there.
    private func toNewest(proxy: ScrollViewProxy) {
        // A prompt still being read back to isn't gone to once it's read.
        scroll.trip += 1
        // A page going in above would hold what was in view and take it back up there; at the
        // end, there's nothing to hold.
        if scroll.hold != .none {
            scroll.hold = .none
            repin()
        }
        scroll.settling = false
        scroll.backToEnd = false
        (scroll.follows, scroll.sent) = (true, .now)
        withAnimation(.snappy) { proxy.scrollTo("end", anchor: .bottom) }
    }

    /// What came of a message to it, once: why it didn't go, or where its bot took it.
    private func saySent() {
        guard let note = store.sendNotes[key] else { return }
        store.sendNotes[key] = nil
        // A failed send put the question back in Queue. A swipe here must treat it as
        // unanswered too, including when the next turn ends while this page stays open.
        if note.away.mark == .problem {
            acted = false
            actedSaid = nil
        }
        // Sliding away (Send and go to next), what's said here goes with it.
        if swipe.to == nil { said = note.here } else { store.lateOutcomes.append(note.away) }
    }

    /// Its Mac connected while it's shown: what couldn't be read is read, and a session Codealong
    /// runs is followed again, since a new connection follows nothing.
    private func reconnected() async {
        guard let conv = conversation else { return }
        let empty = items.isEmpty
        await refresh()
        if empty { await lookBack() }
        if row?.hosted == true {
            await follow(conv)
            live = liveNow(conv)
        }
    }

    /// Has its Mac send its reply as it's written. The page can go while it's asked (another
    /// session's page over it, or back to the list), after its own letting go, and come back:
    /// what was asked under a lease it no longer holds lets go again, so its Mac doesn't go on
    /// sending a session nothing shows, and the page as it is now asks under its own.
    private func follow(_ conv: Conversation) async {
        let asked = lease
        let on = await Task.detached { conv.watch(lease: asked) }.value
        if here && lease == asked {
            watching = on
        } else if on {
            Task.detached { conv.unwatch(lease: asked) }
        }
    }

    /// How a message gets there, as its Mac says it, asked again as it starts or stops running;
    /// and what its Mac can start, for its account's models and where it can go on.
    private func readWay() async {
        guard let conv = conversation ?? store.conversation(key), online, let device = row?.device else { return }
        // Not told, it stands as it was: forgotten, a session that isn't running would be sent to as if
        // it ran, past the place, model and mode picked for it.
        if case .success(let said) = await Task.detached(operation: { Result { try conv.way() } }).value { way = said }
        _ = try? await store.startChoices(device)
    }

    /// Sends the box; with `thenNext`, goes on to what waits on you once it's gone; with `now`,
    /// into the turn it's taking at once. While it waits on a call that can be answered here, it
    /// denies the call and tells it what you wrote instead; while it isn't running, it goes on
    /// where you picked. `/fork [prompt]` forks it instead, and `/side [question]` asks it on the
    /// side. With `doneAfter`, or as `/done <prompt>`, its Mac marks it done once that turn finishes
    /// with nothing left for you; `/done` alone has the turn it's taking do that, or calls it off.
    /// One that fails stays, saying why.
    private func send(text reply: String? = nil, thenNext: Bool = false, now: Bool = false, doneAfter: Bool = false) async {
        guard let conv = conversation else { return }
        // A suggested reply goes as it is, and what's being written stays in the box.
        var text = reply ?? draft
        var (now, doneAfter) = (now, doneAfter)
        // A menu can offer it, and what it waits on come up before it's picked: what's written
        // would answer that instead.
        if doneAfter && !canSendDone {
            said = prompt == nil ? "It can’t be marked done after this from here now." : "It’s waiting on you now: answer that first."
            return
        }
        if reply == nil, let command = doneTyped {
            switch command {
            case .refused(let why):
                said = why
                return
            case .arm(let armed):
                draft = ""
                typing = false
                await setDoneAfter(armed)
                return
            case .send(let prompt):
                text = prompt
                doneAfter = true
                now = false
            }
        }
        let clear = { if reply == nil { draft = "" } }
        // What's attached goes first, each on a line of its own, as the Mac's box writes them.
        let references = reply == nil ? attached.compactMap(\.reference) : []
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        // After `/done`, what's left is a prompt, whatever it starts with, as on the Mac.
        let typed = reply == nil && !doneAfter
        if typed && Self.forks(text) {
            // A copy started on `/login` would wait on a sign-in nobody sees, as the session would.
            if let why = loginKept(text: String(trimmed.dropFirst("/fork".count)), account: row?.account ?? "Its account") {
                said = why
                return
            }
            // A fork starts on words alone: what's attached would be left for the next reply here.
            if !attached.isEmpty {
                said = "A fork starts with words only: take off what’s attached to fork, or send it in a reply."
                return
            }
            draft = ""
            await fork(String(trimmed.dropFirst("/fork".count)).trimmingCharacters(in: .whitespaces))
            return
        }
        // `/login` would sign its account in where nobody sees it, holding the session there: it
        // signs in on its Mac, and the box keeps it, saying so.
        if let why = loginKept(text: trimmed, account: row?.account ?? "Its account") {
            said = why
            return
        }
        // Claude Code's own is /btw, Codex's /side; typed here, either asks on the side from here.
        if typed, row?.sides == true, let question = SideAsk.question(in: trimmed) {
            // Nor asked on the side, where it would reach a background copy of it.
            if let why = loginKept(text: question, account: row?.account ?? "Its account") {
                said = why
                return
            }
            if !attached.isEmpty {
                said = "A question on the side takes words only: take off what’s attached to ask it, or send it in a reply."
                return
            }
            draft = ""
            typing = false
            aside = SideAsk(question: question)
            return
        }
        // A command led by `!` runs on its Mac for it, as `!` in the Mac's box runs one, rather
        // than going to it as words. It doesn't reach the session, so it runs while the session
        // waits on you too, rather than answering what it waits on.
        if typed, bangCommand(text: text) {
            if !attached.isEmpty {
                said = "A command runs with words only: take off what’s attached to run it, or send it in a reply."
                return
            }
            await runCommand(text)
            return
        }
        // A message, or one that goes on with a session that isn't running, goes without waiting:
        // it shows at once, and the store says if it doesn't go.
        if !denying {
            let how: Outgoing.How
            if resuming, let place = resumeAt {
                // A level the model it goes on with doesn't take isn't sent: the menu dropped it.
                let taken = resumeEffort.flatMap { e in rules.goesOnEfforts(picked: resumeModel).contains { $0.id == e } ? e : nil }
                let (model, effort) = resumeTakesModel ? (resumeModel, taken) : (nil, nil)
                // The mode you picked goes as you picked it, even where it's no longer offered (its
                // Mac came back on an older Codealong): refused with why, rather than going on in
                // another without a word. The next goes as the menu now says.
                how = .resume(place: place.id, model: model, effort: effort, mode: resumeMode, doneAfter: doneAfter)
                if rules.goesOnMode(picked: resumeMode)?.asked == nil { resumeMode = nil }
            } else {
                how = .send(now: now, doneAfter: doneAfter)
            }
            clear()
            if !references.isEmpty { store.attached[key] = nil }
            said = nil
            store.post(key, title: title, text: ImagePrep.prompt(attached: references, text: text), how: how)
            let dealt = store.wrote(to: key)
            if thenNext, let onward {
                moveOn(to: onward, outcome: Outcome(.sent, doneAfter ? "Sending to “\(title)”. Marks done when finished." : "Sending to “\(title)”…"))
                return
            }
            // A schedule's commands it asked about still do.
            if after.isEmpty && botAsk == nil && pending == nil { said = "Nothing else waits on you." }
            actedSaid = said
            if dealt { withAnimation(.snappy) { acted = true } }
            withAnimation(.snappy) { position.scrollTo(edge: .bottom) }
            return
        }
        // A deny with your words answers the call the card shows, so it waits for the Mac.
        // It's answering too, so nothing else answers it, or discards what it holds, meanwhile.
        guard let p = pending else { return }
        guard answering == nil else {
            said = "It’s still answering the last one."
            return
        }
        sending = true
        answering = .deny
        defer {
            sending = false
            answering = nil
        }
        guard await discardsLanded(for: p) else { return }
        let sentAt = Date.now
        do {
            let result = try await Task.detached { [text] in try conv.denySaying(id: p.id, message: text) }.value
            // In its conversation at once, as a message is.
            store.answeredWith(text, key: key, at: sentAt)
            clear()
            typing = false
            guard answeredHere(p) else {
                said = result
                return
            }
            if !done(result, outcome: "\(p.questions.isEmpty ? "Denied" : "Declined") “\(title)”, saying what to do instead.", thenNext: thenNext) { readNext() }
        } catch {
            said = words(error)
            // The message may have been dropped before your words were refused, and another held
            // one come up in its place.
            if p.message { await readPending() }
        }
    }

    /// After what it waited on is answered here and the page stays: another message its harness holds, or
    /// another call, can be next, with nothing on its row to say so, so its card is read again, as the
    /// Mac's is; the read that shows one (this or one the feed started meanwhile) puts it back among what
    /// waits.
    private func readNext() {
        heldNext = true
        Task { await readPending() }
    }

    /// Tells it to carry on now that its limit has lifted, as the box sends a message. One that
    /// didn't go is back in the box to send again, as any message is.
    private func carryOn(_ limit: LimitNote) {
        store.carriedOn[key] = limit.at
        Task { await send(text: limit.message) }
    }

    /// Runs a command typed in the box, led by `!`, on its Mac: it waits for the Mac to say it
    /// started, and stays in the box if it didn't.
    private func runCommand(_ text: String) async {
        guard let conv = conversation else { return }
        sending = true
        defer { sending = false }
        do {
            said = try await Task.detached { try conv.runCommand(text: text, block: false) }.value
            draft = ""
            typing = false
            // Its turn on what it prints comes next, so it's out of what waits on you, but not
            // when it waits on you to allow or answer something, which the command doesn't (the
            // Mac's terminal.rs `overlay_yours`).
            if pending == nil { store.dealtWith(key) }
        } catch {
            said = words(error)
        }
    }

    /// A swipe let go: far or fast enough toward what's that way, it slides there; otherwise the
    /// screen settles back.
    private func swiped(_ distance: CGFloat, _ speed: CGFloat) {
        let ahead = distance < 0
        guard swipe.letGo(distance, speed, toward: ahead ? onward != nil : distance > 0 && before != nil) else { return }
        if ahead, let onward {
            goOn(to: onward, speed: speed)
        } else if let target = before {
            // Back is a step by hand: nothing is done to this one for it. The trail is cut back once
            // it's there, so what's beside it stays put while it slides.
            store.outcome = saidOn
            slide(to: target.key, back: true, speed: speed, seen: false) { store.back(to: target.key) }
        }
    }

    /// Slides this screen away and `target`'s in after it, from what the phone keeps of it, then
    /// does `then` and shows `target` in its place, starting as it was drawn sliding in.
    private func slide(to target: String, back: Bool, speed: CGFloat = 0, seen: Bool = true, then: @escaping () -> Void = {}) {
        // Gone on from, it's been seen, as the Mac's ⌘E marks it: a finished turn, which then
        // leaves Your turn, or a reply that asks you something, which leaves Needs you. Only
        // going on does it: opened, read and gone back from, it's where it was.
        if seen && row?.seenable == true && !markedUnread { store.markSeen(key) }
        // A PR's page opens with what was last read of it.
        if !target.hasPrefix(PrView.prefix) {
            store.slidIn = (target, Opening(kept: swipe.kept[target] ?? Kept(), outcome: store.outcome))
        }
        swipe.slide(to: target, back: back, speed: speed, reduceMotion: reduceMotion, go: go, then: then)
        typing = false
    }

    /// Answers what it waits on; with `questions`, the picks for the questions it asks.
    private func answer(_ p: Pending, _ choice: Choice, questions: [QuestionAnswer]? = nil) async {
        guard let conv = conversation, answering == nil else { return }
        answering = choice
        defer { answering = nil }
        let asked = askedNow()
        guard await discardsLanded(for: p) else { return }
        // The copy the row named before this answer: one it names after is the move's. And the
        // page's lease as it went: an answer that comes once the page has gone (and come back,
        // perhaps) follows nothing.
        let movedBefore = row?.movedTo?.key
        let sentAt = Date.now
        do {
            let result = try await Task.detached {
                if let questions { return try conv.answerQuestions(id: p.id, answers: questions) }
                return try conv.answer(id: p.id, choice: choice)
            }.value
            if let questions, p.keepsAnswers {
                store.answeredWith("", answers: givenAnswers(questions: p.questions, answers: questions), key: key, at: sentAt)
            }
            guard answeredHere(p) else {
                said = result
                return
            }
            let how: Settled = choice == .deny ? .denied : questions != nil ? .answered : p.moveTo != nil ? .moveAllowed : .allowed
            guard await settled(how, result, asked: asked) else { return }
            if p.moveTo != nil && choice == .allow && questions == nil && here && lease == asked.lease {
                moveFollow = MoveFollow(before: movedBefore, at: .now)
                followMove()
            }
        } catch {
            said = words(error)
            // What it waits on may have changed under the card with nothing the row shows moving
            // (Claude Code going from one dialog of its own to another), and its Mac refuses the
            // old one's id: read it again, so a retry answers what's there now.
            await readPending()
        }
    }

    /// Goes on as the copy a move allowed here made, once the row names it (the core's `moved_to`,
    /// a copy on its Mac's board): in this page's own place, as the Mac's window does, with what's
    /// written in the box (where the copy's is empty, as Open it does) and how the move went said
    /// there. Only while this page shows (`here`, its own: another window's page is another's),
    /// as the Mac's wait ends when its window shows another; given up a minute on
    /// (`MOVE_FOLLOW_WAIT_MS`); never for a copy it named before the move.
    private func followMove() {
        guard let wait = moveFollow else { return }
        guard Date.now.timeIntervalSince(wait.at) < 60, here else {
            moveFollow = nil
            return
        }
        guard let to = row?.movedTo?.key, to != wait.before, to != key else { return }
        moveFollow = nil
        store.carryDraft(from: key, to: to)
        store.outcome = saidOn
        swap(to)
    }

    /// What Codealong holds for it that its card shows: what its Mac lists, less what was
    /// discarded here and is on its way.
    private func outboxShown(_ p: Pending) -> [OutboxMessage] {
        p.held.filter { !discarded.contains($0.id) }
    }

    /// Answers the questions it asks with a message Codealong holds for it, which then isn't sent
    /// again, as the Mac's Use as answer does; it goes on as an answer from the card does.
    private func useHeld(_ p: Pending, _ m: OutboxMessage) async {
        guard let conv = conversation, answering == nil else { return }
        answering = .allow
        usingHeld = m.id
        defer {
            answering = nil
            usingHeld = nil
        }
        let asked = askedNow()
        guard await discardsLanded(for: p) else { return }
        do {
            let result = try await Task.detached { try conv.useHeld(pending: p.id, instance: p.instance, held: m.id) }.value
            guard answeredHere(p) else {
                said = result
                return
            }
            _ = await settled(.answered, result, asked: asked)
        } catch {
            said = words(error)
            await readPending()
        }
    }

    /// Drops a message Codealong holds for it without sending it, as the Mac's Discard does: out
    /// of the card at once, and back with why if its Mac refuses. Not while it's being answered,
    /// which may be sending it.
    private func discardHeld(_ m: OutboxMessage) async {
        guard let conv = conversation, !discarded.contains(m.id), answering == nil else { return }
        discarded.insert(m.id)
        defer { discarded.remove(m.id) }
        do {
            _ = try await Task.detached { try conv.discardHeld(id: m.id) }.value
            pending?.held.removeAll { $0.id == m.id }
        } catch {
            discardsRefused += 1
            said = words(error)
        }
    }

    /// Forks it from just before one of your prompts, your edit in its place (Edit from here):
    /// the copy shows once it's listed, as the Mac's window follows it, and this one stays as it
    /// was.
    private func editFrom(_ prompt: Item, _ text: String) async {
        guard let conv = conversation else { return }
        said = "Forking “\(title)”…"
        let shown = lease
        do {
            let started = try await Task.detached { try conv.edit(item: prompt.id, prompt: text) }.value
            said = started.message ?? "Forked: the copy goes on from before that message, with your edit, on its Mac."
            // Only while this page is still the one shown (`openFork`).
            if let copy = started.key, here && lease == shown {
                forkCopy = copy
                store.openCopyWhenListed(copy)
            }
        } catch {
            said = words(error)
        }
    }

    /// A copy not listed yet doesn't take you from wherever you went meanwhile.
    private func dropForkCopy() {
        if let copy = forkCopy, store.openWhenListed == copy { store.openWhenListed = nil }
        forkCopy = nil
    }

    /// Fork from here on a message: at once, or once you've written the prompt it asks for.
    private func forking(_ item: Item, _ fork: MessageFork) {
        if fork.asks {
            forkAsking = ForkAsk(item: item, fork: fork)
        } else {
            Task { await openFork(at: fork.at, draft: fork.drafts ? item.text : nil) }
        }
    }

    /// Opens a copy of it at `at`, as the Mac's Fork and Fork from here do: it runs In Codealong
    /// there and waits for your next message, with the prompt it went back before in its box
    /// (`draft`), or goes on from `prompt`, your edit. The copy shows once it's listed, as the Mac's
    /// window follows it, and this one stays as it was.
    /// Only while this page is still the one shown: gone meanwhile, the copy is listed but not
    /// opened, as the Mac's window follows it only while what it showed stays put. What its Mac
    /// says of it (a worktree it made again, another folder it went in) is told over the copy.
    private func openFork(at: ForkAt, prompt: String = "", draft: String? = nil) async {
        said = "Forking “\(title)”…"
        let shown = lease
        do {
            let started = try await store.forkAt(key, at: at, prompt: prompt)
            guard let copy = started.key, copy != key else {
                said = started.message ?? "Its Mac didn’t say which session the copy is."
                return
            }
            if let draft { store.draftForCopy(copy, prompt: draft, mac: row?.device ?? "") }
            said = prompt.isEmpty ? "Forked: the copy waits for your next message." : "Forked: the copy goes on from your edit."
            if let message = started.message { store.notice = message }
            guard here && lease == shown else { return }
            forkCopy = copy
            store.openCopyWhenListed(copy)
        } catch {
            said = words(error)
        }
    }

    /// Forks it into a copy that goes on in the background on its Mac, on `prompt` when there's
    /// one; you stay here, as on the Mac.
    private func fork(_ prompt: String) async {
        do {
            let started = try await store.fork(key, prompt: prompt)
            said = started.message ?? (prompt.isEmpty ? "Forked: the copy waits for a prompt in the background on its Mac." : "Forked: the copy goes on in the background on its Mac.")
        } catch {
            said = words(error)
        }
    }

    /// Done with it, as the Mac's Mark as done: it closes where its Mac can close it, and is marked
    /// seen and archived; then what waits on you next, or back to the list. Work under way holds
    /// it, and done again soon after ends that too.
    /// `helpers` and `stop` are how its question about helpers was answered, and whether the
    /// Mark as done that asked it ends work under way too, decided before it was read. With
    /// `cleanUp` it's Archive, as the Mac's own (menus/done.ts `finishSession`): it ends alike, and
    /// what was made for it goes now rather than in a few days.
    private func markDone(helpers: HelpersAnswer? = nil, stop decided: Bool? = nil, cleanUp: Bool = false) async {
        // One at a time: Mark as done and Archive differ in what they keep, so neither goes while
        // the other waits on its Mac.
        guard !finishing && !archiving && !store.finishing.contains(key) else { return }
        let again = cleanUp ? "Archive it again to end that too." : "Mark it done again to end that too."
        // Asking uses the hold up, as the Mac's does (menus/done.ts `held`): cancelled at the
        // question about helpers, or failed, the next one is held again first.
        let stop = decided ?? heldAt.removeValue(forKey: cleanUp).map { Date.now.timeIntervalSince($0) < 15 } ?? false
        if !stop && row?.status == .working {
            heldAt[cleanUp] = .now
            said = "“\(title)” is still working. \(again)"
            return
        }
        // Its helpers whose work isn't over are asked about first, once; cancelled, nothing is
        // done.
        if helpers == nil, let ask = store.doneHelpers(key, cleanUp: cleanUp) {
            helpersAsk = HelpersAsked(ask: ask, stop: stop, cleanUp: cleanUp)
            return
        }
        if cleanUp { archiving = true } else { finishing = true }
        defer { finishing = false; archiving = false }
        // Its Mac can take a while (removing a worktree): one that answers once this page has gone
        // is said on the one shown then, and goes on from nothing.
        let asked = lease
        let title = title
        // What it waited on as it was asked: one that comes while its Mac takes its time still waits.
        let waited = store.waiting(key)?.since
        do {
            let outcome = try await store.done(key, stop: stop, helpers: helpers, cleanUp: cleanUp)
            guard here && lease == asked else {
                if outcome.done { store.dealtWith(key, since: waited) }
                store.tellLater(cleanUp ? .archived(outcome, title: title) : .done(outcome, title: title))
                return
            }
            guard outcome.done else {
                heldAt[cleanUp] = .now
                said = "\(outcome.message) \(again)"
                return
            }
            heldAt[cleanUp] = nil
            store.dealtWith(key, since: waited)
            if let onward {
                // Its Mac marked the turn it was asked on seen; one that came while it took its
                // time isn't, nor kept from the end of what waits.
                moveOn(to: onward, outcome: cleanUp ? .archived(outcome, title: title) : .done(outcome, title: title), seen: false, leftAtEnd: false)
            } else {
                if outcome.noted { store.notice = outcome.message }
                dismiss()
            }
        } catch {
            guard here && lease == asked else {
                // Its Mac's words say whether it failed, or wasn't heard from and may have gone.
                return store.tellLater(.problem("\(cleanUp ? "Archiving" : "Marking") “\(title)”\(cleanUp ? "" : " as done"): \(words(error))"))
            }
            said = words(error)
        }
    }

    /// Snoozes it until `until`, as the Mac's Snooze does: off Needs you and Your turn everywhere
    /// until then, so the screen goes on to what's next, or back to the list. With `wake`, until
    /// that happens (its account has room again, its PR's checks finish…), `until` the latest.
    /// Without a time, it wakes and stays.
    private func snooze(until: Date?, wake: SnoozeWake? = nil) async {
        let room = wake == .room
        do {
            try await store.snooze(key, until: until, wake: wake)
        } catch {
            said = words(error)
            return
        }
        guard let until else {
            said = "Awake: it waits on you again as it would."
            return
        }
        let outcome = "Snoozed “\(title)” until \(Snooze.ends(until, wake: wake))."
        if let onward {
            // Left as it was: it comes back as Your turn when the snooze ends. One until room isn't
            // left out of the end of what waits as it is now: its Mac can wake it in the very
            // board that snoozes it (its account had room already), which looks the same as before
            // the snooze, and its Mac answered only once that board was out.
            moveOn(to: onward, outcome: Outcome(.snoozed, outcome), seen: false, leftAtEnd: !room)
        } else {
            store.notice = outcome
            dismiss()
        }
    }

    /// What a test asked to press: `raise` is Move to top or Back in line, `remove`, `edit` and
    /// `sendnow` press those beside the first message it holds, `tryagain` is Try again beside an API error that
    /// ended its last turn, `send:<words>` sends those, `type:<words>` writes them in the box and
    /// presses Send (a command led by `!` runs on its Mac), and `label:<name>` puts
    /// that label on, or takes it off where it wears it, as Labels › and New label… do. `box`
    /// opens the reply box, as a tap on it does, and `mode:<id>` picks that mode in the menu beside
    /// Send, where it offers one; `autosnooze` presses Auto snooze, first in its Snooze menu, and
    /// `pin` Pin or Unpin; `listen` presses the microphone, or a kind in its menu; `doneafter`
    /// presses Done after this turn, or Cancel done after turn.
    private func pressed(_ what: String) async {
        let held = heldShown.first
        // Talk in its menu, and then the list (`call:list`), which shows it too.
        if what == "call" || what == "call:list" {
            await store.calling.startForTest(key)
            if what == "call:list" { store.open(Links.queue) }
            return
        }
        // The microphone in its box, or a kind in its menu (`listen:notes`, `listen:custom:<words>`).
        if what == "listen" || what.hasPrefix("listen:") {
            let asked = what.split(separator: ":", maxSplits: 2).map(String.init)
            let roles: [String: ListenRole] = ["notes": .notes, "coach": .coach, "requests": .requests, "custom": .custom]
            for _ in 0..<30 where !store.canListen(key) { try? await Task.sleep(for: .milliseconds(500)) }
            if store.canListen(key) { await store.listening.start(key, as: asked.dropFirst().first.flatMap { roles[$0] } ?? .talk, prompt: asked.dropFirst(2).first ?? "") }
            return
        }
        // Fork in its menu (`fork`), or Fork from here on the newest reply (`fork:reply`) or prompt
        // of yours (`fork:prompt`) that has it, or the first message (`fork:first`), as holding it
        // offers.
        if what == "fork" || what.hasPrefix("fork:") {
            // What's kept shows before its Mac's feed says what forks there.
            for _ in 0..<30 where !items.contains(where: { $0.fork != nil }) || row == nil { try? await Task.sleep(for: .milliseconds(500)) }
            guard canAct else { return }
            let forkable = items.filter { $0.fork != nil }
            let item: Item? = switch what.dropFirst("fork:".count) {
            case "reply": forkable.last { $0.kind == .agent }
            case "prompt": forkable.last { $0.kind == .you }
            case "first": forkable.first { if case .first = $0.fork?.at { true } else { false } }
            default: nil
            }
            if what == "fork" {
                if row?.fork == .opens { await openFork(at: .latest) } else if row?.fork == .inBackground { await fork("") }
            } else if let item, let fork = item.fork, fork.enabled {
                forking(item, fork)
            }
            return
        }
        if what.hasPrefix("mode:") {
            let id = String(what.dropFirst("mode:".count))
            // What its Mac offers for one that isn't running comes a moment after its page.
            for _ in 0..<30 where row?.live != true && row?.hosted != true && !resuming { try? await Task.sleep(for: .milliseconds(500)) }
            if resuming {
                if rules.goesOnMode(picked: id)?.asked == id { resumeMode = id }
                return
            }
            if canAct && rules.switchesMode && row?.modes.contains(where: { $0.id == id }) == true { await switchMode(id) }
            return
        }
        // Accept all on the card of what it waits on, or turned on or off in the menu beside Send.
        if what == "acceptall" {
            for _ in 0..<30 where pending?.acceptAll != true { try? await Task.sleep(for: .milliseconds(500)) }
            if canAct, let pending, pending.acceptAll { await acceptAll(from: pending) }
            return
        }
        if what == "acceptall:on" || what == "acceptall:off" {
            for _ in 0..<30 where !canAct || row?.takesAcceptAll != true { try? await Task.sleep(for: .milliseconds(500)) }
            if canAct, row?.takesAcceptAll == true { await setAcceptAll(what.hasSuffix("on")) }
            return
        }
        // Its terminals' sheet, on the one it waits on.
        if what == "terminal" {
            for _ in 0..<20 where !terminals.known { try? await Task.sleep(for: .milliseconds(500)) }
            terminalShown = TerminalShown()
            return
        }
        if what.hasPrefix("send:") {
            store.post(key, title: title, text: String(what.dropFirst("send:".count)), how: .send(now: false))
            return
        }
        if what.hasPrefix("type:") {
            draft = String(what.dropFirst("type:".count))
            if canSend { await send() }
            return
        }
        // Its bot's question over the box, answered as a choice's button does.
        if what.hasPrefix("botanswer:") {
            for _ in 0..<20 where botAsk == nil { try? await Task.sleep(for: .milliseconds(500)) }
            if let over = botAsk, let ask = over.shown(store.askTrays[over.key]) {
                // `botanswer:<words>|<words>`: each question's in turn.
                let given = what.dropFirst("botanswer:".count).split(separator: "|").map(String.init)
                let picks = zip(ask.questions, given).map { BotPick(question: $0.question, picks: [$1]) }
                do { try await toldBot(over, ask, .answer(picks)) } catch { said = words(error) }
            }
            return
        }
        // The nth of its bot's asks over the box brought up, or all folded, as taps on them do.
        if what.hasPrefix("botask:") || what == "botfold" {
            for _ in 0..<20 where botAsk == nil { try? await Task.sleep(for: .milliseconds(500)) }
            guard let over = botAsk else { return }
            withAnimation(.snappy) {
                if what == "botfold" { store.foldAsks(of: over.key) }
                if let n = Int(what.dropFirst("botask:".count)), over.asks.indices.contains(n - 1) { store.showAsk(over.asks[n - 1].key, of: over.key) }
            }
            return
        }
        // Its bot's ask over the box, dismissed as its Dismiss does.
        if what == "botdismiss" {
            for _ in 0..<20 where botAsk == nil { try? await Task.sleep(for: .milliseconds(500)) }
            if let over = botAsk, let ask = over.shown(store.askTrays[over.key]) {
                do { try await toldBot(over, ask, .dismiss) } catch { said = words(error) }
            }
            return
        }
        // A link opened as a tap on it in the conversation opens it.
        // A file its words name, by its path as they write it, once its Mac has said it's there.
        if what.hasPrefix("opens:") {
            let asked = what.dropFirst("opens:".count).split(separator: ":", maxSplits: 1).map(String.init)
            let path = asked.first ?? ""
            let named = { items.last { $0.files.contains { $0.written == path || $0.path == path } }?.files.first { $0.written == path || $0.path == path } }
            for _ in 0..<30 where named() == nil { try? await Task.sleep(for: .milliseconds(500)) }
            if let file = named(), let url = URL(string: sentLinkTo(file: file) + (asked.count > 1 ? "?line=\(asked[1])" : "")) { _ = openLink(url) }
            return
        }
        if what.hasPrefix("link:") {
            if let url = URL(string: String(what.dropFirst("link:".count))) { _ = openLink(url) }
            return
        }
        // Rename… in its menu, asking for the name (`rename`), or with one written there and saved.
        if what == "rename" || what.hasPrefix("rename:") {
            for _ in 0..<30 where !online || row?.rename == nil { try? await Task.sleep(for: .milliseconds(500)) }
            guard let ask = row?.rename else { return }
            if what == "rename" { renaming = Renaming(ask) } else { await rename(String(what.dropFirst("rename:".count)), ask) }
            return
        }
        // A file or folder of its files sheet, by its name there, or `<folder>/<name>` for one in a
        // folder, as a tap opens it; `<folder>?<words>` types those in the folder's filter.
        if what.hasPrefix("files:") {
            for _ in 0..<60 where files.shown.all?.words == nil { try? await Task.sleep(for: .milliseconds(500)) }
            let filtered = what.dropFirst("files:".count).split(separator: "?", maxSplits: 1).map(String.init)
            let parts = (filtered.first ?? "").split(separator: "/", maxSplits: 1).map(String.init)
            let folder = files.shown.all?.bundles.flatMap(\.files).first { $0.file.kind == .folder && $0.file.name == parts.first }
            files.shown.open = FilesOpen(folder: folder?.file, pressed: folder == nil ? parts.first : parts.dropFirst().first, filter: filtered.count > 1 ? filtered[1] : "")
            return
        }
        if what.hasPrefix("label:") {
            let name = String(what.dropFirst("label:".count))
            if let worn = store.labelChoices(key).first(where: { $0.worn && $0.label.name == name }) {
                await relabel(name, by: worn.by, on: false)
            } else {
                await relabel(name, on: true)
            }
            return
        }
        switch what {
        case "raise": await raise()
        // Archive in its menu, to put away what a check started: only the session OPEN named, since a
        // press waits for the next page opened where that one never shows.
        case "archive": if ProcessInfo.processInfo.environment["CODEALONG_OPEN"] == key, online, row?.archived == false, row?.keptByOrchestrator != true { archive() }
        // Loud in its menu, once its Mac has said it takes it, and Urgent, which clears it.
        case "loud": if let row, store.canBeLoud(row) { await setLoud(!row.loud) }
        case "urgent": if row?.clearsUrgent == true { await clearUrgent() }
        // What Auto snooze, first in its Snooze menu, picks for it now.
        case "autosnooze":
            if online, let auto = store.autoSnooze(key) { await snooze(until: Date(ms: auto.until), wake: auto.wake) }
        case "box": if canAct { typing = true }
        // Pin or Unpin in its menu.
        case "pin": if online { await pin() }
        // Done after this turn in its menu, or calling it off.
        case "doneafter": if canAct, row?.armsDone == true { await setDoneAfter(row?.doneAfter?.armed != true) }
        // Try again beside the note of an API error that ended its last turn.
        case "tryagain":
            if let error = row?.apiError, error.button != nil, canAct, prompt == nil, !store.messageOnTheWay(key) { await send(text: error.message) }
        // Carry on beside the note of a usage limit that stopped it, once the limit has lifted.
        case "carryon":
            if let limit = row?.limit, limit.button != nil, canAct, prompt == nil, store.carriedOn[key] != limit.at, !store.messageOnTheWay(key) { carryOn(limit) }
        case "remove":
            if let held { await removeHeld(held) }
        // Send now beside the first message it holds, where the turn would take it sooner.
        case "sendnow":
            if let held, canAct, row?.steerable == true { await steer(held) }
        // Use as answer, or Discard, on the first message Codealong holds for it while it waits on
        // you (`Pending.held`), once its Mac has connected and said what it waits on.
        case "useheld", "discardheld":
            var tries = 0
            while tries < 60, !canAct || (pending?.held.isEmpty ?? true) {
                tries += 1
                try? await Task.sleep(for: .milliseconds(500))
            }
            guard let p = pending, canAct, let m = outboxShown(p).first else { return }
            if what == "discardheld" {
                await discardHeld(m)
            } else if p.heldAnswers {
                await useHeld(p, m)
            }
        case "edit":
            if let held, let words = store.heldWords(key, held) { await editHeld(held, words: words) }
        // Allow (Deliver, Resume & send, Move…) or Deny on the card of what it waits on, once its
        // Mac has connected and said what that is; not for questions, which their card answers.
        case "allow", "deny":
            var tries = 0
            while tries < 60, !canAct || pending == nil {
                tries += 1
                try? await Task.sleep(for: .milliseconds(500))
            }
            // As the card offers them: no Allow where it can't be allowed just this once.
            guard let p = pending, canAct, p.cannot == nil, p.questions.isEmpty, what == "deny" || !p.noOnce else { return }
            await answer(p, what == "allow" ? .allow : .deny)
        // What a tap on the questions card's folded head does, once the screen has settled as a
        // tap would find it: animated while the bars' insets still come in, the box went below
        // the screen.
        case "questions":
            try? await Task.sleep(for: .seconds(2))
            if let pending, !pending.questions.isEmpty, pending.cannot == nil { withAnimation(.snappy) { questionsOpen = true } }
        // A tap on the comment of the agent that moved it to the top, once the screen has settled.
        case "raised":
            try? await Task.sleep(for: .seconds(2))
            if row?.raised?.by != nil { withAnimation(.snappy) { raisedOpen = true } }
        // × on it, and Show … comment in the menu.
        case "hidecomment": if let raised = row?.raised { hideComment(raised, true) }
        case "showcomment": if let raised = row?.raised { hideComment(raised, false) }
        // The background line, and the first command's Output on its list.
        case "tasks":
            if row?.background != nil { background = BackgroundShown(showFirst: true) }
        // Files in its menu, once its Mac has said what it showed you.
        case "files":
            for _ in 0..<60 where files.shown.all?.words == nil { try? await Task.sleep(for: .milliseconds(500)) }
            if files.shown.all?.words != nil { files.shown.open = FilesOpen() }
        // The menu's Started by, which opens the bot that started it.
        case "startedby":
            if let by = row?.startedBy { follow(BotView.prefix + by.bot) }
        // Its details, pulled down from its title as a tap on it does.
        case "details": pull.show()
        // Open PR in its menu, which opens the first it's on.
        case "pr":
            if let pr = row.flatMap({ store.prs(of: $0.prs).first }) { openPr(pr) }
        // Stop on the first command still running, said under the notes as the list says it.
        case "taskstop":
            if let first = row?.background?.commands.first(where: \.running) { said = await store.stopTask(key, id: first.id) }
        // The newest call, or command you ran, whose output its Mac cut, shown whole: the turn it's
        // in opened, and its run and line, as taps on them do; Show the whole output under a
        // command you ran.
        case "output":
            var tries = 0
            while tries < 60, !items.contains(where: { $0.clipped != nil }) {
                tries += 1
                try? await Task.sleep(for: .milliseconds(500))
            }
            guard let cut = items.last(where: { $0.clipped != nil }) else { return }
            let shown = laidOut
            if let turn = shown.first(where: { $0.row.kind == .turn && $0.inner.contains { $0.items.contains { $0.id == cut.id } } }) {
                withAnimation(.snappy) { _ = turnsOpen.insert(turn.id) }
            }
            pressedOutput = cut.id
        // The newest run of calls opened, in its turn, and the first of its calls.
        case "steps":
            let rows = laidOut.flatMap { [$0] + $0.inner }
            guard let run = rows.last(where: { $0.row.kind == .tools }) else { return }
            if let turn = run.row.turn { withAnimation(.snappy) { _ = turnsOpen.insert(turn) } }
            pressedOutput = run.items.first?.id
        // A tap on the newest finished turn's "Worked for …" line, which opens it.
        case "turn":
            if let turn = laidOut.last(where: { $0.row.kind == .turn }) {
                withAnimation(.snappy) { _ = turnsOpen.insert(turn.id) }
            }
        default: break
        }
    }

    /// What was tapped in its details: they go away as another page or the web opens, and stay
    /// under a sheet.
    private func tapped(_ act: SessionDetailsView.Act) {
        switch act {
        case .follow(let key):
            pull.close()
            follow(key)
        case .pr(let pr):
            pull.close()
            if let listed = store.pr(pr.key) { openPr(listed) } else if let url = URL(string: pr.url) { openURL(url) }
        case .web(let url): openURL(url)
        case .files: files.shown.open = FilesOpen()
        case .background: background = BackgroundShown()
        case .todo(let todo): todoShown = DueRow(key: DueTodoSheet.prefix + todo.key, also: [], device: todo.device, deviceName: todo.deviceName, id: todo.id, title: todo.title, project: todo.project, due: todo.due, since: 0)
        }
    }

    /// Its worktree's PR, over this page to come back from, as a row's Open PR opens it; on GitHub
    /// for one whose repo has no GitHub name, which has no page here.
    private func openPr(_ pr: PrRow) {
        if !pr.slug.isEmpty {
            follow(PrView.prefix + pr.key)
        } else if let url = URL(string: pr.url) {
            openURL(url)
        }
    }

    /// Moves it to the top of what waits on you, or back in line.
    private func raise() async {
        let on = row?.outOfLine != true
        do {
            try await store.raise(key, on)
            said = on ? "Moved to the top: every queue goes to it first." : "Back in line."
        } catch {
            said = words(error)
        }
    }

    /// Archives it, as its menu's Archive does.
    private func archive() {
        if store.archiveEnds(key) {
            Task { await markDone(cleanUp: true) }
        } else {
            store.archive(key)
            dismiss()
        }
    }

    /// Clears that its work is urgent.
    private func clearUrgent() async {
        do {
            try await store.clearUrgent(key)
            said = "Not urgent any more."
        } catch {
            said = words(error)
        }
    }

    /// Makes it Loud, or its bot, or takes that off.
    private func setLoud(_ on: Bool) async {
        do {
            try await store.loud(key, on)
            said = on ? "Loud: it goes ahead of the rest each time it waits on you." : "Not Loud any more."
        } catch {
            said = words(error)
        }
    }

    /// Hides why an agent moved it to the top, or shows it again, folded. It's the comment that was
    /// on screen when you chose: one that came since, from another move, still shows.
    private func hideComment(_ raised: Raised, _ hidden: Bool) {
        withAnimation(.snappy) {
            raisedOpen = false
            store.hideComment(key, raised, hidden)
        }
    }

    /// Puts a label on it or takes it off, on its Mac, by its id there (`by`, a menu's choice) or
    /// else its name; the feed shows it once it's there.
    private func relabel(_ name: String, by: String? = nil, on: Bool) async {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        let by = by ?? name
        do {
            try await store.label(key, add: on ? [by] : [], remove: on ? [] : [by])
            said = on ? "Labelled \(name)." : "\(name) taken off."
        } catch {
            said = words(error)
        }
    }

    /// What's in the box as `/done` (the core's `done_command`), nil when it isn't that.
    private var doneTyped: DoneCommand? {
        // Most of what's written isn't a command, so the core isn't asked of it.
        guard let row, draft.contains("/done") else { return nil }
        return doneCommand(row: row, text: draft, attached: !attached.isEmpty, waiting: prompt != nil, aside: false)
    }

    /// It's `/done` with nothing to send: it's for the turn it's taking, or can't be done now.
    private var doneAlone: Bool {
        switch doneTyped {
        case nil, .send: false
        case .arm, .refused: true
        }
    }

    /// Has it marked done once the turn it's taking finishes, or calls that off, as the Mac's menu
    /// does. The line over the box says it's on, once its Mac has it so.
    private func setDoneAfter(_ armed: Bool) async {
        guard !settingDoneAfter else { return }
        settingDoneAfter = true
        defer { settingDoneAfter = false }
        do {
            let answer = try await store.doneAfter(key, armed)
            said = armed ? nil : answer
        } catch {
            said = words(error)
        }
    }

    /// Quiets it, or makes it heard again, as the Mac's Quiet does.
    private func setQuiet(_ on: Bool) async {
        do {
            try await store.quiet(key, on)
            said = on ? "Quiet: its turns won’t wait on you, only what needs you will." : "Heard again: its turns wait on you as before."
        } catch {
            said = words(error)
        }
    }

    /// Your turn again, as the Mac's Mark as unread: until it's seen or prompted. It's left for
    /// later, so the screen goes back to the list.
    private func markUnread() async {
        markedUnread = true
        do {
            try await store.markUnread(key)
            dismiss()
        } catch {
            markedUnread = false
            said = words(error)
        }
    }

    private func pin() async {
        let on = row?.pinned == nil
        do {
            try await store.pin(key, on)
        } catch {
            said = words(error)
        }
    }

    private func unarchive() async {
        do {
            try await store.unarchive(key)
        } catch {
            said = words(error)
        }
    }

    private func rename(_ name: String, _ ask: RenameAsk) async {
        do {
            try await store.rename(key, to: name, asked: ask)
        } catch {
            said = words(error)
        }
    }

    private func switchModel(_ model: String) async {
        guard let conv = conversation else { return }
        switching = true
        defer { switching = false }
        do {
            said = try await Task.detached { try conv.switchModel(model: model) }.value
        } catch {
            said = words(error)
        }
    }

    private func switchEffort(_ effort: String) async {
        guard let conv = conversation else { return }
        switching = true
        defer { switching = false }
        do {
            said = try await Task.detached { try conv.switchEffort(effort: effort) }.value
        } catch {
            said = words(error)
        }
    }

    /// Switches it to another mode: the one picked shows at once, then the one its Mac says it's
    /// in, which may be another (Accept edits for Auto, on a model that doesn't take it), until its
    /// Mac's feed has it. One in a terminal says it only with its next prompt, so its Mac's feed
    /// has it as expected until then.
    private func switchMode(_ mode: String) async {
        guard let conv = conversation else { return }
        switching = true
        modePicked = mode
        defer { switching = false }
        do {
            let switched = try await Task.detached { try conv.switchMode(id: mode) }.value
            modePicked = switched.mode
            said = switched.message
        } catch {
            modePicked = nil
            said = words(error)
        }
    }

    /// Accept all, as it stands or as picked here.
    private var acceptsAll: Bool { acceptAllPicked ?? (row?.acceptsAll == true) }

    /// Turns Accept all on or off from the menu beside Send: it shows at once, and as its Mac has it
    /// if it didn't go.
    private func setAcceptAll(_ on: Bool) async {
        // On, it answers what it waits on too, so it goes as the card's own does.
        if on, let pending {
            await acceptAll(from: pending)
            return
        }
        guard let conv = conversation, !switching else { return }
        switching = true
        acceptAllPicked = on
        defer { switching = false }
        do {
            said = try await Task.detached { try conv.setAcceptAll(on: on) }.value
            // The feed can have it before the answer comes: then it's the feed's to say.
            if row?.acceptsAll == on { acceptAllPicked = nil }
        } catch {
            acceptAllPicked = nil
            said = words(error)
        }
    }

    /// Accept all while it waits on `p`, on the call's card or in the menu: its Mac allows that one
    /// with what comes after, where it's a call Accept all answers. What it waits on is asked again
    /// rather than taken as answered: it can be another by then, or one that's still yours (a plan,
    /// a question), and where its Mac doesn't say, the card stays.
    private func acceptAll(from p: Pending) async {
        guard let conv = conversation, answering == nil else { return }
        answering = .allow
        defer { answering = nil }
        let asked = askedNow()
        guard await discardsLanded(for: p) else { return }
        do {
            let result = try await Task.detached { try conv.setAcceptAll(on: true) }.value
            acceptAllPicked = row?.acceptsAll == true ? nil : true
            said = result
            pendingRead += 1
            let read = pendingRead
            guard p.acceptAll, let left = await waitsOn(conv, after: AnsweredPrompt(prompt: p, at: Date.now.ms)) else { return }
            if left.pending == nil {
                if answeredHere(p) { _ = await settled(.allowed, result, asked: asked) }
            } else if read == pendingRead {
                pending = left.pending
            }
        } catch {
            said = words(error)
            await readPending()
        }
    }

    /// What it still waits on, as its Mac said: nothing, told apart from a Mac that didn't say.
    private struct Left: Sendable {
        let pending: Pending?
    }

    /// A reply or an answer went: this one is dealt with until it waits on you anew, and what's
    /// next is offered, or gone on to, which it says.
    private func done(_ result: String, outcome: String, thenNext: Bool = false) -> Bool {
        store.dealtWith(key)
        if thenNext, let onward {
            moveOn(to: onward, outcome: Outcome(.sent, outcome))
            return true
        }
        stays(result)
        return false
    }

    /// The same of what was settled as `asked`: only what waited then is dealt with, not what came while
    /// its Mac took its time. Going on says how it went in its Mac's words, as the Mac's queue does: an
    /// answer it couldn't be sure went, or a message it kept for later, isn't one that went. More than a few
    /// words are a tap away, since the line there is cut to fit.
    @discardableResult
    private func done(_ result: String, asked: Asked, thenNext: Bool = false) -> Bool {
        store.dealtWith(key, since: asked.since)
        if thenNext, let onward {
            moveOn(to: onward, outcome: Outcome(.sent, "“\(title)”: \(result)", full: result.count > 30 ? result : nil))
            return true
        }
        if waitsNewer(asked) { said = result } else { stays(result) }
        return false
    }

    private func stays(_ result: String) {
        // Its bot's ask over the box is something else that does.
        said = after.isEmpty && botAsk == nil ? result + Self.nothingElse : result
        actedSaid = said
        withAnimation(.snappy) { acted = true }
    }

    /// What was so as you settled something here, since its Mac can take a while to say how it went (a
    /// merge asks GitHub): the page's lease, since when it waited on you, and when a side conversation
    /// of its last answered with that not seen.
    private struct Asked {
        let lease: UInt64
        let since: Int64?
        let sideAnswer: Int64?
    }

    private func askedNow() -> Asked { Asked(lease: lease, since: store.waiting(key)?.since, sideAnswer: row?.sideAnswer?.at) }

    /// It waits on you for something newer than what was `asked`: a turn that ended meanwhile, say, which
    /// going on would mark seen, though Queue doesn't list it until its Mac has read its reply. Or a side
    /// conversation answered meanwhile, which one waiting on you already doesn't wait anew for.
    private func waitsNewer(_ asked: Asked) -> Bool {
        if let at = row?.sideAnswer?.at, at > asked.sideAnswer ?? 0 { return true }
        guard let was = asked.since else { return false }
        return store.waits(key, after: was) || (row?.seenable == true && (row?.statusSince ?? 0) > was)
    }

    /// Whether going through what waits goes on by itself now that `how` went (the core's
    /// `settlingGoesOn`): where you came to it by Queue, and only from the page it was asked on, still
    /// on screen, with nothing of yours in its box.
    private func goesOnBySelf(_ how: Settled, asked: Asked) -> Bool {
        goingThrough && store.cameByQueue(key) && here && lease == asked.lease
            && settlingGoesOn(how: how, stillWaits: pending != nil || waitsNewer(asked), asksLeft: UInt32(botAsk?.asks.count ?? 0), writing: replyOpen || reading > 0)
    }

    /// What its Mac says it waits on you for at a prompt, asked now rather than going by the card:
    /// another call can wait behind the one you answered, and is shown, as can a schedule's commands. So
    /// can what isn't at a prompt (`waitsElsewhere`), which the row says. Nil where its Mac doesn't say.
    private func asksMore() async -> Bool? {
        // A read overtaken by one the feed set off says nothing: it's asked again, a few times at most.
        for _ in 0..<4 {
            guard row?.atAPrompt == true || row?.scheduleAsks == true else { return pending != nil || row?.waitsElsewhere == true }
            guard let conv = conversation else { return nil }
            pendingRead += 1
            let read = pendingRead
            let left = await waitsOn(conv, after: answered, read: read)
            guard read == pendingRead else { continue }
            guard let left else { return nil }
            pending = besidesAnswered(left.pending)
            return pending != nil
        }
        return nil
    }

    /// What it waited on is settled as `how`: this one is dealt with, and going through what waits,
    /// the next takes its place, saying how this went, as the Mac's Queue has it; or it stays, offering
    /// the next, or with what else it waits on you for. Says whether it stayed.
    private func settled(_ how: Settled, _ result: String, asked: Asked) async -> Bool {
        if goesOnBySelf(how, asked: asked) {
            said = result
            // Where its Mac doesn't say, it isn't taken as dealt with: the feed says once it is.
            guard await asksMore() == false else { return true }
            if goesOnBySelf(how, asked: asked), done(result, asked: asked, thenNext: true) { return false }
        }
        done(result, asked: asked)
        readNext()
        return true
    }

    /// What going on to the next with `pick` does to this one.
    private func going(_ pick: SwipeOn) -> Going { Going.of(pick, row: row, pending: pending, acted: replied) }

    /// What a swipe, Go to next and ⌘] pick: marking it seen, or done where its Mac is sure a turn
    /// left only to read finished its work (`SwipeOn.swipe`).
    private var swipeDoes: SwipeOn { SwipeOn.swipe(row: row) }

    /// You replied or answered here, or a message to it is on its way: going on leaves it to that,
    /// until it waits on you anew (the turn you gave it ended while you watched, say), when going
    /// on does to it what it does to any.
    private var replied: Bool { (acted && !store.waitsAnew(key)) || store.messageOnTheWay(key) }

    /// Pick a time… in the caret's menu: snoozes it until the time picked, then goes on. What was
    /// next can stop waiting while the sheet is open, leaving nothing to go on to: it's snoozed all
    /// the same, as the session's own Snooze does it.
    private func pickSnooze() {
        snoozing = SnoozePick(id: key, title: "Snooze") { until in
            if let onward {
                snooze(until: until, goingOn: onward)
            } else {
                Task { await snooze(until: until) }
            }
        }
    }

    /// Goes on to `next`, doing `pick` to this one: what a swipe does (`swipeDoes`), or what was
    /// picked from the caret's menu, where that applies (`Going`). Marked seen as it
    /// slides, as it always was (`slide`), it comes round after the rest until its Mac's feed has
    /// it seen, so one whose Mac didn't take that comes round again. Marking it done or archiving it waits on
    /// its Mac, which the swipe doesn't: it's out of what's next meanwhile, how it went is said on
    /// the screen shown once its Mac answers, and one that didn't go comes round again
    /// (`Store.doneLater`, `Store.archiveLater`). Done marks it seen on its Mac, so the slide
    /// doesn't: one that work under way held stays as it was, rather than leaving Your turn
    /// though it wasn't done.
    private func goOn(to next: Onward, doing picked: SwipeOn? = nil, speed: CGFloat = 0) {
        guard swipe.to == nil else { return }
        let pick = picked ?? swipeDoes
        doing = pick
        switch going(pick) {
        // Marked done or archived from its menu a moment ago and still waiting on its Mac: going on
        // leaves it to that, which says how it went, and keeps it among what waits until then.
        case .done where store.finishing.contains(key), .archive where store.finishing.contains(key):
            moveOn(to: next, speed: speed, seen: false, leftAtEnd: false)
        case .done:
            // Picked from the caret's menu, its first item too, it asks about its helpers whose work
            // isn't over first, as Mark as done does; a swipe, Go to next and ⌘] ask nothing, and
            // its Mac makes them yours.
            if picked != nil, let ask = store.doneHelpers(key) {
                helpersAsk = HelpersAsked(ask: ask, stop: false, goingOn: next, speed: speed)
                return
            }
            doneGoingOn(to: next, speed: speed)
        case .archive:
            // Where its Mac ends what it archives, as Mark as done ends it, it asks about its
            // helpers first when picked from the caret's menu, as Mark as done does.
            if picked != nil, store.archiveEnds(key), let ask = store.doneHelpers(key, cleanUp: true) {
                helpersAsk = HelpersAsked(ask: ask, stop: false, goingOn: next, speed: speed, cleanUp: true)
                return
            }
            archiveGoingOn(to: next, speed: speed)
        case .snooze:
            guard let time = pick.time else { return moveOn(to: next, speed: speed) }
            snooze(until: time.picked().until, goingOn: next, speed: speed)
        case .seen, .on, .working, .later:
            // Left as it is, it isn't marked seen as it slides either.
            moveOn(to: next, speed: speed, seen: pick != .keep)
        }
    }

    /// Archives it as it goes on to `next`, without waiting on its Mac (`Store.archiveLater`), its
    /// helpers as `helpers` says where the caret's Archive asked. Where its Mac ends what it
    /// archives, that marks it seen there, so the slide doesn't, as for Mark as done: one work under
    /// way held stays as it was.
    private func archiveGoingOn(to next: Onward, helpers: HelpersAnswer? = nil, speed: CGFloat = 0) {
        let ends = store.archiveEnds(key)
        store.dealtWith(key)
        store.archiveLater(key, title: title, helpers: helpers)
        moveOn(to: next, outcome: ends ? Outcome(.waiting, "Archiving “\(title)”…") : Outcome(.archived, "Archived “\(title)”."), speed: speed, seen: !ends)
    }

    /// Marks it done as it goes on to `next`, without waiting on its Mac (`Store.doneLater`), its
    /// helpers as `helpers` says where the caret's Mark as done asked.
    private func doneGoingOn(to next: Onward, helpers: HelpersAnswer? = nil, speed: CGFloat = 0) {
        store.dealtWith(key)
        store.doneLater(key, title: title, helpers: helpers)
        moveOn(to: next, outcome: Outcome(.waiting, "Marking “\(title)” as done…"), speed: speed, seen: false)
    }

    /// Snoozes it until `until` as it goes on to `next`, leaving it as it was: it comes back as Your
    /// turn when the snooze ends. With `wake`, until that happens, `until` the latest
    /// (`Store.snoozeLater`).
    private func snooze(until: Date, wake: SnoozeWake? = nil, goingOn next: Onward, speed: CGFloat = 0) {
        guard swipe.to == nil else { return }
        store.snoozeLater(key, title: title, until: until, wake: wake)
        moveOn(to: next, outcome: Outcome(.snoozed, "Snoozed “\(title)” until \(Snooze.ends(until, wake: wake))."), speed: speed, seen: false)
    }

    /// Auto snooze in the caret's menu: what it picks now, as the session's own Snooze menu offers it
    /// first, then goes on.
    private func autoSnooze(goingOn next: Onward) {
        guard let auto = store.autoSnooze(key) else { return }
        snooze(until: Date(ms: auto.until), wake: auto.wake, goingOn: next)
    }

    /// Says how what a swipe did to the sessions gone on from went, once their Macs have answered,
    /// unless this screen is sliding away: the one sliding in says it.
    private func takeLateOutcome() {
        guard !store.lateOutcomes.isEmpty, store.showing == key, swipe.to == nil else { return }
        outcomes = store.lateOutcomes
        store.lateOutcomes = []
    }

    /// What this one says, for the next to say once you've replied or answered here: what that
    /// said, for a moment, or what was said after, until something else is.
    private var saidOn: Outcome? {
        guard acted, let said else { return nil }
        return said == actedSaid ? Outcome(.sent, said) : Outcome(.note, said, fades: false)
    }

    /// Shows `next` in this one's place, saying there how this one went once you've acted here.
    /// Left without a reply while it needs you, this one comes round again after the rest.
    private func moveOn(to next: Onward, outcome: Outcome? = nil, speed: CGFloat = 0, seen: Bool = true, leftAtEnd: Bool = true) {
        guard swipe.to == nil else { return }
        if next.key != key { store.goneOn(from: key) }
        if next == .end { leftAtEnd ? store.goingToEnd(from: key) : store.backAtEnd(key) }
        store.outcome = outcome ?? saidOn
        slide(to: next.key, back: false, speed: speed, seen: seen)
    }

    private var title: String { row?.title ?? "Session" }

    private func stop() async {
        guard let conv = conversation else { return }
        stopping = true
        defer { stopping = false }
        do {
            said = try await Task.detached { try conv.stop() }.value
        } catch {
            said = words(error)
        }
    }
}

/// Which asking a card is: its id and, where its Mac stamps one, which asking it was
/// (`Pending.instance`), so a new asking that comes with the same id isn't taken for the one
/// before (answered, or its picks).
private func asking(_ p: Pending) -> String {
    "\(p.id) \(p.instance.map(String.init) ?? "")"
}

/// Messages Codealong holds for a session while it waits on you (`Pending.held`), which would
/// answer what it asks if typed into it now: each says who sent it and when, what it says, and
/// where it can be acted on, Discard, and Use as answer on questions a message can answer
/// (`use`), as the Mac's card has them (HeldMessages.tsx). They go once it's answered.
private struct HeldMessages: View {
    let held: [OutboxMessage]
    let canAct: Bool
    /// The one being used as the answer, while it is.
    let busy: String?
    let use: ((OutboxMessage) -> Void)?
    let discard: (OutboxMessage) -> Void

    var body: some View {
        if !held.isEmpty {
            // As tall as they are, up to a point, and they scroll past that, so several can't
            // push what it asks and its buttons off the screen.
            UpTo(most: 240) {
                ScrollView {
                    list
                }
                .scrollBounceBehavior(.basedOnSize)
            }
        }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 8) {
                ForEach(held, id: \.id) { m in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Image(systemName: "tray.full").font(.caption).foregroundStyle(.secondary)
                            // The time is read again every half a minute, so it doesn't stand still.
                            TimelineView(.periodic(from: .now, by: 30)) { context in
                                Text(Clock.text(m.from, now: context.date)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                            Spacer(minLength: 8)
                            if canAct {
                                Button { discard(m) } label: {
                                    Image(systemName: "xmark")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                        .frame(minWidth: 28, minHeight: 28)
                                        .contentShape(.rect)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Discard held message")
                                .accessibilityHint("Drops it without sending it")
                            }
                        }
                        MarkdownText(text: m.text).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
                        if canAct || busy == m.id, let use {
                            Button(busy == m.id ? "Answering…" : "Use as answer", systemImage: "arrow.up.message") { use(m) }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                                .disabled(!canAct)
                                .accessibilityHint("Answers the question with this message, which then isn't sent again")
                        }
                    }
                    .padding(10)
                    .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Held message")
                }
        }
    }
}

/// A tool call the session waits on you to allow, a plan to approve, another session's message
/// it holds for you to deliver, which names its sender as a link to that session (the core's
/// `pending_label`) and reads as prose, or its own agent's ask to move it to another account
/// (`Pending.moveTo`), which says what moving carries and Moves or keeps it where it is. Another
/// session's message held because this one isn't running (`Pending.wake`) is a held message whose
/// Allow is Resume & send (Deliver once it's running again). Its agent's ask to read a session a
/// boundary group keeps from it, or to send a message out of the group it's in
/// (`Pending.crossing`), names that session as a link and Allows or Sends it (resuming it, where it
/// has stopped), or keeps it in; so is a question it would ask a teammate. One to a session on another
/// of your Macs shows exactly what goes (`GoingThere`). A held message that can be delivered from now on too has Always deliver. A call its agent offers no way to
/// allow just this once has no Allow, only Always where it can be allowed from now on. As on the
/// Mac, its head is only what it wants (a plan's, Plan), and what each answer does is in that
/// button's hint: the line under them says only what changes how you'd answer, a call that can't
/// be allowed just once, what a move carries, or where a held message resumes its session, as a
/// warning where the account it goes to, or the session, skips the prompts the other asks.
///
/// A tool in a session Codealong runs that asks to run code and says what for (`Pending.code`)
/// leads with that, the tool under it, and the code as written: JSON's escapes made a script one
/// long line. The whole request is a tap away.
///
/// Questions its Mac can't answer for you (those with previews, which Claude Code asks in a dialog
/// of their own) are here to read, as the Mac's reply area lists them, with where to answer.
///
/// A link an MCP server asks you to open (`Pending.link`: Codex's ChatGPT apps asking you to sign in
/// to one) is opened before its agent is told, as the Mac's box has it: Allow is Open link, and once
/// it's open, Continue tells its agent, which tries again, with Open again beside it.
private struct ApprovalCard: View {
    let pending: Pending
    /// Codealong runs it on its Mac.
    let hosted: Bool
    /// Where to go to answer it when it can't be answered from here (the core's
    /// `SessionRow::answer_where`): "Answer in Ghostty on MacBook Pro".
    let answerWhere: String?
    let canAct: Bool
    let why: String?
    /// The answer on its way, if one is.
    let answering: Choice?
    /// What Codealong holds for it meanwhile (`Pending.held`, less what's being discarded).
    let held: [OutboxMessage]
    let discardHeld: (OutboxMessage) -> Void
    /// The link it asks you to open was opened from here (`Store.linkOpened`).
    var linkOpened = false
    /// Opens the link it asks you to open; none where it's only shown.
    var openLink: ((LinkAsk) -> Void)?
    /// Allows this and what it asks after (`Pending.acceptAll`); none where that's on already.
    var acceptAll: (() -> Void)?
    let answer: (Choice) -> Void
    /// The call whose whole request shows in place of its code.
    @State private var whole: String?

    var body: some View {
        let raw = whole == pending.id
        VStack(alignment: .leading, spacing: 8) {
            Label {
                VStack(alignment: .leading, spacing: 2) {
                    Text(head).font(.subheadline.weight(.medium))
                    if let code = pending.code {
                        Text(verbatim: code.tool).font(.caption.monospaced()).foregroundStyle(.secondary)
                    }
                }
            } icon: {
                Image(systemName: symbol).foregroundStyle(.orange)
            }
            if !pending.questions.isEmpty {
                UpTo(most: 320) {
                    ScrollView { AskedList(questions: pending.questions) }
                        .scrollBounceBehavior(.basedOnSize)
                }
            } else if let schedule = pending.schedule {
                ScheduleRuns(ask: schedule)
            } else if let there = pending.crossing?.there {
                GoingThere(there: there, ask: pending.id)
            } else if let input = raw ? pending.input : pending.code?.code ?? pending.input, !input.isEmpty {
                // A plan or a message is prose to read; anything else is a command or a change,
                // shown as is. As tall as it is, up to a point, and it scrolls past that.
                UpTo(most: prose ? 320 : pending.code == nil ? 120 : 200) {
                    ScrollView {
                        if prose {
                            MarkdownText(text: input).font(.subheadline)
                        } else {
                            Text(input).font(.caption.monospaced()).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
                        }
                    }
                    .scrollBounceBehavior(.basedOnSize)
                }
                if pending.code != nil {
                    Button(raw ? "Show code" : "Show JSON") { whole = raw ? nil : pending.id }
                        .buttonStyle(.borderless)
                        .font(.footnote)
                        .accessibilityHint(raw ? "Shows only the code it runs" : "Shows the whole request, as its agent wrote it")
                }
            }
            // Under what it asks, before the answers, as on the Mac: kept to read and discard
            // where it can't be answered from here too.
            HeldMessages(held: held, canAct: canAct && answering == nil, busy: nil, use: nil, discard: discardHeld)
            if let cannot = pending.cannot {
                // Where to go, as the Mac's composer says it for another device's session, then
                // why its Mac can't answer it for you.
                VStack(alignment: .leading, spacing: 2) {
                    if let answerWhere {
                        Text(answerWhere).font(.footnote.weight(.medium))
                    }
                    Text(cannot).font(.footnote).foregroundStyle(.secondary)
                }
            } else if canAct {
                HStack {
                    Button(answering == .deny ? "Denying…" : pending.crossing?.deny ?? "Deny", role: .destructive) { answer(.deny) }
                        .buttonStyle(.bordered)
                        .accessibilityHint(denies)
                    Spacer()
                    // With no Allow, Always is the answer that lets it go on.
                    if pending.always && pending.noOnce {
                        Button(alwaysLabel) { answer(.always) }
                            .buttonStyle(.borderedProminent)
                            .accessibilityHint(pending.alwaysRule ?? alwaysDoes)
                    } else if pending.always {
                        Button(alwaysLabel) { answer(.always) }
                            .buttonStyle(.bordered)
                            .accessibilityHint(pending.alwaysRule ?? alwaysDoes)
                    }
                    if let link = pending.link, let openLink, !pending.noOnce {
                        // Opened, it's opened again from here, and Continue answers.
                        if linkOpened {
                            Button("Open again") { openLink(link) }
                                .buttonStyle(.bordered)
                                .accessibilityHint("Opens the link again")
                        }
                        Button(linkOpened ? (answering == .allow ? link.goingOn : link.goOn) : link.open) {
                            if linkOpened { answer(.allow) } else { openLink(link) }
                        }
                        .buttonStyle(.borderedProminent)
                        .accessibilityHint(linkOpened ? link.goOnDoes : link.openDoes)
                    } else if !pending.noOnce {
                        Button(allowLabel) { answer(.allow) }
                            .buttonStyle(.borderedProminent)
                            .accessibilityHint(allows)
                    }
                }
                .disabled(answering != nil)
                if pending.acceptAll, let acceptAll {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Button("Accept all", systemImage: "bolt.fill", action: acceptAll)
                            .buttonStyle(.borderless)
                            .font(.footnote.weight(.medium))
                            .fixedSize()
                            .accessibilityHint("Allows this call, and \(AcceptAll.does)")
                        Text("This and its tool calls from now on. \(AcceptAll.stillAsks)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .accessibilityHidden(true)
                    }
                    .disabled(answering != nil)
                }
                if let link = pending.link {
                    Text(linkOpened ? link.saysOpened : link.says)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                } else if let move = pending.moveTo {
                    // Red where it would skip the prompts this session asks, as the Mac's note is.
                    Text(move.says)
                        .font(.footnote)
                        .foregroundStyle(move.escalates ? Color.red : Color.secondary)
                } else if let wake = pending.wake {
                    // Red where this session skips the prompts its sender asks, as the Mac's is.
                    Text(wake.says)
                        .font(.footnote)
                        .foregroundStyle(wake.escalates ? Color.red : Color.secondary)
                } else if let crossing = pending.crossing {
                    // Red where the session it resumes skips the prompts this one asks, the same, and
                    // where it didn't get to the Mac it's for.
                    Text(crossing.there.map { Snooze.timed(crossing.says, until: $0.until) } ?? crossing.says)
                        .font(.footnote)
                        .foregroundStyle(crossing.escalates || crossing.there?.failed == true ? Color.red : Color.secondary)
                } else if let schedule = pending.schedule {
                    runsWhere(schedule)
                } else if pending.noOnce {
                    Text(pending.always ? "Its agent allows calls like this only from now on" : "Its agent offers no way to allow this")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
            } else {
                // Where its commands would run is part of what it asks, answered from here or not.
                if let schedule = pending.schedule { runsWhere(schedule) }
                if let why { Text(why).font(.footnote).foregroundStyle(.secondary) }
            }
        }
        .modifier(WaitingCard())
    }

    /// Where a schedule's commands run, and as whom.
    private func runsWhere(_ schedule: ScheduleAsk) -> some View {
        Text(schedule.says)
            .font(.footnote)
            .foregroundStyle(.secondary)
    }

    /// What it wants: what its code is for, in its agent's words, or the call by its label.
    private var head: AttributedString {
        if pending.plan { return AttributedString("Plan") }
        // Not the call's name: what it asks is under it.
        if !pending.questions.isEmpty { return AttributedString("Asks you") }
        if let schedule = pending.schedule { return AttributedString(schedule.head) }
        if let code = pending.code { return AttributedString(code.title) }
        // A server's words as they are: a link in them would open somewhere the card doesn't follow.
        if pending.link != nil { return AttributedString(pending.label) }
        return Clock.text(pending.label, now: .now)
    }

    /// What it shows: what a message, a plan or a move's next step says is prose to read, as is a
    /// message to let out of a boundary group; anything else is a command or a change, shown as is.
    private var prose: Bool { pending.plan || pending.message || pending.moveTo != nil || pending.crossing?.sends == true }

    private var symbol: String {
        if pending.link != nil { return "link" }
        if pending.schedule != nil { return "clock" }
        if let move = pending.moveTo { return move.escalates ? "exclamationmark.triangle.fill" : "arrow.up.right" }
        if let crossing = pending.crossing { return crossing.escalates ? "exclamationmark.triangle.fill" : "lock.fill" }
        if !pending.questions.isEmpty { return "questionmark.bubble.fill" }
        if pending.wake?.escalates == true { return "exclamationmark.triangle.fill" }
        return pending.message ? "bubble.left.fill" : pending.plan ? "list.bullet.clipboard" : "hand.raised.fill"
    }

    /// What Deny does, as the Mac's button says it under the pointer.
    private var denies: String {
        if let link = pending.link { return link.denies }
        if let schedule = pending.schedule { return schedule.denies }
        if pending.moveTo != nil { return "Keeps it on this account, or write below what to do instead" }
        if let crossing = pending.crossing { return crossing.denies }
        if pending.plan { return "Keeps it planning, or write below what to change" }
        if pending.wake != nil { return "Drops it: its sender is told it was declined, or write below to send your own words instead" }
        if pending.message { return "Drops it: its sender is told it was declined" }
        return hosted || pending.noOnce ? "Tells it no, and it carries on" : "Stops the turn, or write below what to do instead"
    }

    /// What Allow (or Approve, or Deliver) does, as the Mac's button says it.
    private var allows: String {
        if let schedule = pending.schedule { return schedule.allows }
        if let move = pending.moveTo { return "Moves this session to \(move.account)" }
        if let crossing = pending.crossing { return crossing.does }
        if pending.plan { return "Approves the plan" }
        if let wake = pending.wake { return wake.does }
        if pending.message { return "Gives it to the session as that session’s message" }
        return "Allows this call once"
    }

    private var allowLabel: String {
        let busy = answering == .allow
        if pending.moveTo != nil { return busy ? "Moving…" : "Move" }
        if let crossing = pending.crossing { return busy ? crossing.busy : crossing.button }
        if let wake = pending.wake { return busy ? wake.busy : wake.button }
        if pending.message { return busy ? "Delivering…" : "Deliver" }
        if pending.plan { return busy ? "Approving…" : "Approve" }
        return busy ? "Allowing…" : "Allow"
    }

    /// Always's label: another session's message held for you is delivered from now on, as the
    /// Mac's card has it (its account's settings take messages from other sessions); anything else
    /// is allowed.
    private var alwaysLabel: String {
        let busy = answering == .always
        if pending.message && pending.wake == nil { return busy ? "Delivering…" : "Always deliver" }
        return busy ? "Allowing…" : "Always allow"
    }

    /// What Always does, where its Mac doesn't say.
    private var alwaysDoes: String {
        pending.message && pending.wake == nil ? "Delivers it, and messages from other sessions from now on" : "Allows this call, and calls like it from now on"
    }
}

/// What a schedule whose commands wait for you is, when it runs, and each command whole under what
/// it's for, as the Mac's ScheduleAsk.tsx shows them: as they're what runs by itself from then on,
/// none is cut, and they scroll past a point.
private struct ScheduleRuns: View {
    let ask: ScheduleAsk

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("\(Text(verbatim: ask.name).fontWeight(.semibold)) · \(Text(verbatim: ask.runs).foregroundStyle(.secondary))")
                .font(.subheadline)
            UpTo(most: 240) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(Array(ask.commands.enumerated()), id: \.offset) { _, command in
                            VStack(alignment: .leading, spacing: 2) {
                                if let says = command.says {
                                    Text(verbatim: says).font(.caption).foregroundStyle(.secondary)
                                }
                                Text(verbatim: command.command)
                                    .font(.caption.monospaced())
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .textSelection(.enabled)
                            }
                        }
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
        }
    }
}

/// A message leaving a boundary for a session on another of your Macs, as the Mac's LetOutThere.tsx
/// shows it: whether a boundary keeps that session there, its account, the message as it's written,
/// since what you send is exactly this, and the pictures that go with it.
private struct GoingThere: View {
    let there: CrossingThere
    /// Which asking it is (`Pending.id`).
    let ask: String
    @Environment(\.imageMac) private var mac

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Label(there.kept, systemImage: "lock").foregroundStyle(there.outside ? Color.orange : Color.secondary)
                if let account = there.account { Label(account, systemImage: "person.crop.circle").foregroundStyle(.secondary) }
            }
            .font(.caption)
            UpTo(most: 240) {
                ScrollView {
                    Text(verbatim: there.text).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            if !there.pictures.isEmpty, let mac {
                ScrollView(.horizontal) {
                    HStack(alignment: .top, spacing: 10) {
                        ForEach(there.pictures, id: \.path) { picture in
                            VStack(alignment: .leading, spacing: 2) {
                                GoingPicture(mac: mac, path: picture.path, ask: ask)
                                Text(verbatim: picture.name).lineLimit(1).truncationMode(.middle)
                                Text(picture.size).foregroundStyle(.secondary)
                            }
                            .font(.caption2)
                            .frame(width: 88, alignment: .leading)
                        }
                    }
                }
                .scrollIndicators(.hidden)
            }
        }
    }
}

/// What Accept all does, as its card and its menu say it (the Mac's ModeLabel.tsx).
private enum AcceptAll {
    static let on = "Accepting all: its Mac allows its tool calls for you."
    static let stillAsks = "Plans, questions and links still ask."
    static let does = "its Mac allows its tool calls for you from now on. \(stillAsks)"
}

/// Questions a session asks you (Claude Code's `AskUserQuestion`), one at a time as the Mac's
/// panel and Claude Code's own prompt show them, with a strip of their headers to go between them,
/// ticked once answered: all at once, a few long ones filled the screen. Pick a choice, several
/// where a question takes more, or write your own answer. A choice for a question that takes one
/// goes on to the next without an answer, and the button says Next until none is left; your picks
/// go back as its answer, as the Mac's panel sends them. Decline stops the turn, or for a form its
/// agent asks a session Codealong runs (`Pending.form`), tells the agent, which goes on. A form's
/// fields say what each takes: only its choices, words its field names, hidden typing, or that the
/// form needs it, which holds Answer back (`answersMissing`); what the form is for shows above its
/// questions. It starts folded
/// to a line of what it asks, so the conversation it came with can be read above it: open, a long
/// question and its choices covered most of the screen. A tap opens it, and folds it again, as
/// starting to write in the reply box does, and opening it puts the box's keyboard away. Folded, it
/// stands for the call's line in the conversation, which leaves it out (`cardLine`). As on the
/// Mac, its tint says it asks you, so it has no heading saying so, and what its buttons do is in
/// their hints rather than a line under them. While you write your own answer, your field stays
/// in view under the question and its choices rather than scrolling out of sight with them.
private struct QuestionsCard: View {
    /// The session's: what's picked is kept under it (`Store.keptAnswers`).
    let key: String
    let pending: Pending
    let canAct: Bool
    let why: String?
    let answering: Choice?
    /// Open, not folded to its line: the screen's, which `PRESS=questions` opens too.
    @Binding var open: Bool
    /// The reply box has the keyboard.
    var writing = false
    /// Your own answer's field has the keyboard: the screen's, which leaves the line to the next
    /// out meanwhile.
    var writingOwn: Binding<Bool> = .constant(false)
    /// What Codealong holds for it meanwhile (`Pending.held`, less what's being discarded), the one
    /// being used as the answer, and how: `useHeld` only where a message can answer them
    /// (`Pending.heldAnswers`).
    let held: [OutboxMessage]
    let usingHeld: String?
    let useHeld: ((OutboxMessage) -> Void)?
    let discardHeld: (OutboxMessage) -> Void
    let answer: ([QuestionAnswer]) -> Void
    let decline: () -> Void
    @Environment(Store.self) private var store
    @State private var picks: [String: [String]] = [:]
    @State private var own: [String: String] = [:]
    /// The question showing.
    @State private var at = 0
    @FocusState private var ownFocused: Bool

    var body: some View {
        let questions = pending.questions
        let shown = min(at, questions.count - 1)
        let q = questions[shown]
        let next = nextQuestion(after: shown)
        // Its tint says it asks you, so its head is what it asks: folded, the question; open, the
        // strip of questions, or the one question's header, beside the button that folds it.
        VStack(alignment: .leading, spacing: 12) {
            if open {
                HStack(alignment: .center, spacing: 8) {
                    Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange)
                    if questions.count > 1 {
                        steps(showing: shown)
                    } else if let header = q.header {
                        Text(header).font(.subheadline.weight(.medium)).lineLimit(1)
                    }
                    Spacer(minLength: 8)
                    Button {
                        withAnimation(.snappy) { open = false }
                    } label: {
                        Image(systemName: "chevron.down")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .frame(minWidth: 28, minHeight: 28)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Fold it away")
                    .accessibilityHint("To read the conversation")
                }
                card(q, shown: shown, next: next)
            } else {
                Button {
                    withAnimation(.snappy) { open = true }
                } label: {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange)
                        Text(gist).font(.subheadline).lineLimit(1)
                        Spacer(minLength: 8)
                        // Folded, it says how many messages are held for it, as the Mac's line does.
                        if !held.isEmpty {
                            Text("\(held.count) held").font(.caption).foregroundStyle(.secondary).fixedSize()
                        }
                        Image(systemName: "chevron.up")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("It asks: \(String(gist.characters))\(held.isEmpty ? "" : ", \(held.count) held")")
                .accessibilityHint("Opens it, to answer")
            }
        }
        .modifier(WaitingCard())
        // Writing in the box below says something else instead, and with the keyboard up the box
        // and the conversation need the room it took open: it folds, and a tap opens it again.
        .onChange(of: writing) { _, now in
            if now { withAnimation(.snappy) { open = false } }
        }
        .onChange(of: ownFocused) { _, now in
            withAnimation(.snappy) { writingOwn.wrappedValue = now }
        }
        // Answered or declined with the keyboard up, it goes with its field.
        .onDisappear { writingOwn.wrappedValue = false }
        // What was picked for these before you went to another session, or before this card was
        // drawn again, is here again; another set of questions starts folded, at its first, with
        // nothing picked, unless some were picked for it before.
        .onAppear { take() }
        .onChange(of: asking(pending)) { _, _ in
            open = false
            take()
        }
        // What it asks can change as it waits: only the picks still offered stay.
        .onChange(of: pending.questions) { _, now in
            let offered = Self.stillOffered(now, picks)
            if offered != picks {
                picks = offered
                keep()
            }
        }
    }

    /// Takes up what was picked and written for these questions, if any was.
    private func take() {
        let kept = store.keptAnswers(key, call: asking(pending))
        picks = Self.stillOffered(pending.questions, kept?.picks ?? [:])
        own = kept?.own ?? [:]
        at = kept?.at ?? 0
    }

    /// Keeps what's picked and written so far, for when you come back.
    private func keep() {
        store.keepAnswers(key, KeptAnswers(call: asking(pending), picks: picks, own: own, at: at))
    }

    /// The picks the questions still offer, as the Mac's SessionReply.tsx `stillOffered` keeps
    /// them: one that takes one keeps one.
    private static func stillOffered(_ questions: [Question], _ picks: [String: [String]]) -> [String: [String]] {
        var kept: [String: [String]] = [:]
        for q in questions {
            guard let labels = picks[q.question] else { continue }
            let offered = labels.filter { l in q.options.contains { $0.label == l } }
            if !offered.isEmpty || labels.isEmpty { kept[q.question] = q.multiSelect ? offered : Array(offered.prefix(1)) }
        }
        return kept
    }

    /// What it asks, on the line it folds to: the question, or with several, how many and their
    /// headers when they all have one (as its line in the conversation names them).
    private var gist: AttributedString {
        let questions = pending.questions
        // Its bold and code kept, its links only words, since the line is a button.
        let first = MarkdownText.label(markdownLineMarked(text: questions[0].question))
        guard questions.count > 1 else { return first }
        let headers = questions.compactMap(\.header)
        if headers.count == questions.count {
            return AttributedString("\(questions.count) questions: ") + MarkdownText.label(markdownLineMarked(text: headers.joined(separator: ", ")))
        }
        return AttributedString("\(questions.count) questions, the first: ") + first
    }

    /// The card opened: the question showing, its choices, and the answers to give.
    @ViewBuilder
    private func card(_ q: Question, shown: Int, next: Int?) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            // As tall as the question is, up to a point, and it scrolls past that.
            UpTo(most: 320) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 10) {
                        // What a form says it's for, above its questions, where it says more than
                        // they do, as the Mac's panel shows it.
                        if let says = pending.says {
                            MarkdownText(text: says).font(.subheadline)
                        }
                        question(q)
                            .id(q.question)
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            // What an exit asks, a dialog of its harness's own, and a form's field that offers only
            // its choices take nothing but them. A form's field may say what words it takes, in the
            // field, and hide them as they're typed (a key, a password).
            if !q.onlyChoices {
                let words = Binding(get: { own[q.question] ?? "" }, set: { type(q, $0) })
                let prompt = q.hint ?? (q.options.isEmpty ? "Your answer" : "Or write your own answer")
                Group {
                    if q.secret {
                        SecureField(prompt, text: words)
                            .textContentType(.password)
                    } else {
                        TextField(prompt, text: words, axis: .vertical)
                            .lineLimit(1...4)
                    }
                }
                .textFieldStyle(.roundedBorder)
                .focused($ownFocused)
                .disabled(!canAct || answering != nil)
            }
            HeldMessages(held: held, canAct: canAct && answering == nil, busy: usingHeld, use: useHeld, discard: discardHeld)
        }
        // Its buttons say what they do in their hints, not in a line under them.
        if canAct {
            HStack {
                if pending.exiting {
                    // Calls the exit off, as Escape in its terminal does.
                    Button(answering == .deny ? "Cancelling…" : "Cancel", action: decline)
                        .buttonStyle(.bordered)
                        .accessibilityHint("Calls the exit off: it stays open at its prompt")
                } else if pending.dialog {
                    // Closes the dialog, as Escape in its terminal does: no turn is stopped.
                    Button(answering == .deny ? "Cancelling…" : "Cancel", action: decline)
                        .buttonStyle(.bordered)
                        .accessibilityHint("Presses Escape in its terminal, which closes it. Or pick one, as you would there")
                } else if pending.form {
                    // A form declined tells its agent you didn't answer, and it goes on.
                    Button(answering == .deny ? "Declining…" : "Decline", action: decline)
                        .buttonStyle(.bordered)
                        .accessibilityHint("Doesn't answer: its agent is told, and goes on. Or write below to say something else")
                } else {
                    Button(answering == .deny ? "Declining…" : "Decline", role: .destructive, action: decline)
                        .buttonStyle(.bordered)
                        .accessibilityHint("Stops the turn without an answer. Or write below to say something else")
                }
                Spacer()
                if let next {
                    Button("Next") { go(next) }
                        .buttonStyle(.borderedProminent)
                } else {
                    // A form's field it can't go without holds it back, and its hint says which.
                    let missing = answersMissing(questions: pending.questions, answers: answers)
                    Button(answering == .allow ? "Answering…" : "Answer") { answer(answers) }
                        .buttonStyle(.borderedProminent)
                        .disabled(answers.isEmpty || missing != nil)
                        .accessibilityHint(missing ?? "")
                }
            }
            .disabled(answering != nil)
        } else if let why {
            Text(why).font(.footnote).foregroundStyle(.secondary)
        }
    }

    /// The questions by their headers, to go between them.
    private func steps(showing shown: Int) -> some View {
        // The answers worked out once for the strip, not once a step: a form can have many fields.
        let given = Set(answers.map(\.question))
        return QuestionStrip(headers: pending.questions.map(\.header), answered: pending.questions.map { given.contains($0.question) }, shown: shown, go: go)
    }

    /// A question, Markdown as agents write it (paragraphs, a list, links to look at), and its
    /// choices, each with what it would look like under it; its header is the card's head.
    private func question(_ q: Question) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            MarkdownText(text: q.question).font(.subheadline)
            ForEach(q.options, id: \.label) { o in
                let on = (picks[q.question] ?? []).contains(o.label)
                Button {
                    pick(q, o.label)
                } label: {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Image(systemName: q.multiSelect ? (on ? "checkmark.square.fill" : "square") : (on ? "largecircle.fill.circle" : "circle"))
                            .foregroundStyle(on ? Color.accentColor : .secondary)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(o.label).foregroundStyle(.primary)
                            if let d = o.description {
                                Text(MarkdownText.label(d)).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .disabled(!canAct || answering != nil)
                .accessibilityAddTraits(on ? .isSelected : [])
                .accessibilityHint(q.multiSelect ? "One or more can be picked" : "")
                if let preview = o.preview {
                    ChoicePreviewView(preview: preview)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func go(_ i: Int) {
        withAnimation(.snappy) { at = i }
        keep()
    }

    /// One answer to a question that takes one: a choice clears what was written, as on the Mac,
    /// and is all it takes, so the next without an answer shows.
    private func pick(_ q: Question, _ label: String) {
        let chosen = picks[q.question] ?? []
        picks[q.question] = q.multiSelect ? (chosen.contains(label) ? chosen.filter { $0 != label } : chosen + [label]) : [label]
        if !q.multiSelect {
            own[q.question] = ""
            if let next = nextQuestion(after: min(at, pending.questions.count - 1)) { go(next) }
        }
        keep()
    }

    private func type(_ q: Question, _ text: String) {
        own[q.question] = text
        if !q.multiSelect && !text.trimmingCharacters(in: .whitespaces).isEmpty { picks[q.question] = [] }
        keep()
    }

    private func answered(_ q: Question) -> Bool {
        answers.contains { $0.question == q.question }
    }

    /// Where Next goes from `at`, or none, where Answer takes its place (the core's
    /// `questionAfter`): the next without an answer, coming round from the first; for a form, on
    /// through those after it, then back only to one the form needs.
    private func nextQuestion(after at: Int) -> Int? {
        let questions = pending.questions
        // The answers worked out once, not once a question: a form can have many fields.
        let given = Set(answers.map(\.question))
        return questionAfter(questions: questions, answered: questions.map { given.contains($0.question) }, at: UInt32(max(at, 0)), form: pending.form).map(Int.init)
    }

    /// Each question's picks: several, with your words after them, where it takes more; else your
    /// words or the choice.
    private var answers: [QuestionAnswer] {
        pending.questions.compactMap { q in
            let words = (own[q.question] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let chosen = picks[q.question] ?? []
            let all = q.multiSelect ? chosen + (words.isEmpty ? [] : [words]) : (words.isEmpty ? Array(chosen.prefix(1)) : [words])
            return all.isEmpty ? nil : QuestionAnswer(question: q.question, multiSelect: q.multiSelect, picks: all)
        }
    }
}

/// What a session waits on you for, over the foot of its conversation: solid, so what scrolls under
/// it doesn't show through (it did, and a long question was hard to read over the reply it came
/// with), in the orange of a session that needs you, lifted a little off the page. Suggested
/// replies sit in one too, untinted: they only offer.
struct WaitingCard: ViewModifier {
    var tint: Color? = .orange
    var padding: CGFloat = 14

    func body(content: Content) -> some View {
        content
            .padding(padding)
            .background {
                let shape = RoundedRectangle(cornerRadius: 20)
                // Untinted, a hairline edge keeps it apart from the page in dark mode, where both
                // are black.
                shape.fill(.background)
                    .overlay(shape.fill((tint ?? .clear).opacity(0.1)))
                    .overlay(shape.strokeBorder(Color.primary.opacity(tint == nil ? 0.1 : 0)))
                    .shadow(color: .black.opacity(0.08), radius: 8, y: 2)
            }
    }
}

/// Something about the session's last turn, above the box, as the Mac's header says it, in a
/// whole sentence rather than a few words with the rest a tap away: what happened and what to do
/// read without a tap.
struct SessionNote: View {
    let words: String
    let symbol: String
    let tint: Color
    /// Its words have code in backticks, from its Mac (what a command asks), drawn as code. Not
    /// for words an agent wrote, whose `*` and `_` would be read as emphasis.
    var code = false

    /// A session set aside for its side conversation, as the Mac's header says it.
    static let aside = "You set it aside until its side conversation answers. It needs you again then."

    var body: some View {
        Label {
            Text(code ? Clock.text(words, now: .now) : AttributedString(words))
        } icon: {
            Image(systemName: symbol).foregroundStyle(tint)
        }
        .font(.footnote)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// What its provider's safety filter did, over the box (the main repo's blockedReplies.ts): that it
/// ended the last turn, as the Mac's card there says it (SessionBlocker.tsx), that it blocked replies
/// its agent went on from, or that it ended a turn before, by which it's Flagged.
private struct FilterNotes: View {
    let row: SessionRow?

    var body: some View {
        if let turn = row?.blocked {
            BlockedTurnNote(turn: turn)
        } else if let replies = row?.blockedReplies {
            SessionNote(words: replies.says, symbol: "shield", tint: .secondary)
        }
        if let flagged = row?.flagged {
            SessionNote(words: flagged, symbol: "flag.fill", tint: .red)
        }
    }
}

/// A turn its provider's safety filter ended: whose, what it said, and what to do instead. There's no
/// Try again, since the same request would be blocked again. What it said can be long: a tap has it whole.
private struct BlockedTurnNote: View {
    let turn: BlockedTurn
    @State private var whole = false

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 4) {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    Text(Clock.text(turn.title, now: context.date)).fontWeight(.medium)
                }
                if let said = turn.said {
                    Button { withAnimation(.snappy) { whole.toggle() } } label: {
                        Text(verbatim: said)
                            .foregroundStyle(.secondary)
                            .lineLimit(whole ? nil : 2)
                            .multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint(whole ? "Shortens it" : "Shows all of it")
                }
                Text(turn.note)
            }
        } icon: {
            Image(systemName: "exclamationmark.shield.fill").foregroundStyle(.red)
        }
        .font(.footnote)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// That a session goes ahead of the rest, over the box: that it paged you or its work is urgent, how
/// long ago and why, which is what you decide by. Long, that's cut to a few lines, so the conversation
/// keeps its room; a tap shows it whole, with whose word it is and what ends it, as the Mac's chip
/// says as you point at it. A move of yours to the top has nothing more to it than its sentence.
private struct AheadNote: View {
    /// What's said over a session's box of what it's ahead for: not that it's Loud, which you made it
    /// and which tells you nothing of now. Its chip has that.
    static func notes(_ row: SessionRow?) -> [Raised] { (row?.ahead ?? []).filter { $0.kind != .loud } }

    let raised: Raised
    @State private var whole = false

    var body: some View {
        if raised.kind == .move {
            SessionNote(words: raised.says, symbol: "arrow.up.to.line", tint: raised.tint)
        } else {
            Label {
                VStack(alignment: .leading, spacing: 2) {
                    TimelineView(.everyMinute) { context in
                        // The chevron says there's more to it.
                        Text("\(Text(raised.label).fontWeight(.semibold).foregroundStyle(raised.tint)) \(Text("· \(Clock.ago(raised.at, now: context.date))").foregroundStyle(.secondary))  \(Text(Image(systemName: whole ? "chevron.up" : "chevron.down")).font(.caption2.weight(.semibold)).foregroundStyle(.tertiary))")
                    }
                    if whole {
                        UpTo(most: 220) {
                            ScrollView {
                                VStack(alignment: .leading, spacing: 2) {
                                    why
                                    Text(raised.until).font(.caption).foregroundStyle(.secondary)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .scrollBounceBehavior(.basedOnSize)
                        }
                    } else {
                        why.lineLimit(2)
                    }
                }
            } icon: {
                // One width for both, so that their words line up.
                Image(systemName: raised.symbol).foregroundStyle(raised.tint).frame(width: 24)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
            .onTapGesture { withAnimation(.snappy) { whole.toggle() } }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(raised.says)
        }
    }

    /// As written: an agent's `*` and `_` aren't emphasis here.
    @ViewBuilder private var why: some View {
        if let note = raised.note { Text(verbatim: note).fixedSize(horizontal: false, vertical: true) }
    }
}

/// Why an agent (an orchestrator, say) moved a session to the top, as a comment of its over the
/// box: its face, its name, Top as the session's row has it, when, and what it wrote. Long, it's cut
/// to a few lines, so the conversation keeps its room; a tap shows it whole, with how long it stays
/// at the top and its agent's session to open. × hides it, and leaves the session at the top.
private struct RaisedCard: View {
    let raised: Raised
    let by: RaisedBy
    @Binding var whole: Bool
    let open: (String) -> Void
    let hide: () -> Void
    @ScaledMetric(relativeTo: .subheadline) private var side: CGFloat = 30
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            face
            VStack(alignment: .leading, spacing: 3) {
                head
                if whole {
                    // Long, it scrolls past a point, so the page keeps some room.
                    UpTo(most: 220) {
                        ScrollView {
                            said.frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .scrollBounceBehavior(.basedOnSize)
                    }
                    Text(raised.until)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)
                    if let session = by.session {
                        Button("Open \(by.name)", systemImage: "arrow.up.right") { open(session) }
                            .font(.footnote.weight(.medium))
                            .lineLimit(1)
                            .padding(.top, 4)
                    }
                } else {
                    said.lineLimit(4)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
        .onTapGesture { toggle() }
        .modifier(WaitingCard(tint: nil, padding: 12))
        .contextMenu {
            if let note = raised.note {
                Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = note }
            }
            if let session = by.session {
                Button("Open \(by.name)", systemImage: "arrow.up.right") { open(session) }
            }
            Button("Hide", systemImage: "xmark") { hide() }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(raised.says)
        .accessibilityAction(named: whole ? "Show less" : "Show the whole comment") { toggle() }
    }

    private var head: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(by.name)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Color.primary)
                // At the larger text sizes a line beside Top has room for only a few letters of it.
                .lineLimit(whole || typeSize.isAccessibilitySize ? 2 : 1)
            HStack(spacing: 2) {
                Image(systemName: "arrow.up")
                Text(raised.label)
            }
            .font(.caption2.weight(.semibold))
            .foregroundStyle(raised.tint)
            .fixedSize()
            Spacer(minLength: 4)
            TimelineView(.everyMinute) { context in
                Text(Clock.ago(raised.at, now: context.date))
                    .monospacedDigit()
            }
            .fixedSize()
            // More room to tap than it shows in, into the card's edge, so the line is no taller.
            Button(action: hide) {
                Image(systemName: "xmark")
                    .fontWeight(.semibold)
                    .padding(10)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .padding(-10)
            .padding(.leading, 4)
            .accessibilityLabel("Hide this comment")
            .accessibilityHint("The session stays at the top")
        }
        .font(.caption)
        .foregroundStyle(.secondary)
    }

    /// What it wrote, as written: an agent's `*` and `_` aren't emphasis here.
    private var said: some View {
        Text(verbatim: raised.note ?? "Moved this to the top.")
            .font(.subheadline)
            .foregroundStyle(raised.note == nil ? .secondary : .primary)
            .multilineTextAlignment(.leading)
    }

    private var face: some View {
        Group {
            if let face = by.face {
                EmblemView(emblem: face, mac: by.mac, size: 20)
            } else {
                Image(systemName: "safari")
                    .font(.system(size: side * 0.55, weight: .medium))
                    .foregroundStyle(.orange)
            }
        }
        .frame(width: side, height: side)
        .background(by.face == nil ? AnyShapeStyle(.orange.opacity(0.14)) : AnyShapeStyle(.fill.tertiary), in: .circle)
        .clipShape(.circle)
        .accessibilityHidden(true)
    }

    private func toggle() {
        withAnimation(.snappy) { whole.toggle() }
    }
}

/// The list of what a session's agent left running in the background is up.
struct BackgroundShown: Identifiable {
    let id = UUID()
    /// The first's output shows as it opens, for a test (`PRESS=tasks`).
    var showFirst = false
}

/// That an API error ended its last turn and nothing has gone on since, as the Mac's session
/// header says it, in its harness's words (the core's `ApiErrorNote`), with Try again beside it
/// where this phone can act on it there: it's sent a message of yours saying so, to carry on where
/// it left off. Try now where its Mac carries it on by itself once the API can be reached.
private struct ApiErrorLine: View {
    let note: ApiErrorNote
    /// Sends the message; none where it can't be sent from here, when the words say to send it
    /// something instead.
    let tryAgain: (() -> Void)?
    /// A message to it is on its way: the button waits, so a second tap doesn't send another
    /// before its Mac says the turn is going.
    var sending = false

    var body: some View {
        let button = tryAgain.flatMap { run in note.button.map { (label: $0, run: run) } }
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Label {
                Text(button == nil ? note.saysAlone : note.says)
            } icon: {
                Image(systemName: note.lost ? "wifi.exclamationmark" : "exclamationmark.triangle.fill").foregroundStyle(.orange)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let button {
                Button(button.label, action: button.run)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(sending)
                    .accessibilityHint("Sends it a message saying its last turn ended on an API error, to try again where it left off")
            }
        }
    }
}

/// A turn cut off partway, as its Mac says it, with Carry on beside it for one Codealong runs (the
/// row's `carriesOn`): its Mac takes it up in Codealong again and tells it once to carry on, as
/// Carry on in its header there does (menus.ts `carriesOn`).
private struct CutOffLine: View {
    let words: String
    /// Carries it on; none where it can't be from here.
    let carryOn: (() -> Void)?
    /// It's on its way: the button waits, so a second tap doesn't go before its Mac says.
    var sending = false

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Label {
                Text(words)
            } icon: {
                Image(systemName: "scissors").foregroundStyle(.orange)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let carryOn {
                Button("Carry on", action: carryOn)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(sending)
                    .accessibilityHint("Its Mac goes on with it in Codealong, telling it its last turn was cut off, to carry on where it left off")
            }
        }
    }
}

/// A snooze offered for a session whose last reply says its work goes on at a later time, with
/// nothing for you or it to do before then, on a line above its box as the Mac offers it
/// (SnoozeSuggestion.tsx; the core's `SuggestedSnooze`): a tap snoozes it until then, as the first
/// time in its Snooze menu does. Its sparkle says who read the reply that way once it's tapped, as
/// a suggested reply's does (Jev, or the agent that tagged it, with its note). It goes once the
/// offer does (`offeredTill`), whether or not anything else changes. Nothing snoozes by itself.
private struct SnoozeSuggestionLine: View {
    let suggested: SuggestedSnooze
    let snooze: () -> Void
    /// Who read the reply that way shows, under the line.
    @State private var why = false

    var body: some View {
        TimelineView(.explicit([Date(ms: suggested.offeredTill)])) { _ in
            if offered { line }
        }
    }

    /// Still offered now: it's drawn again as the offer ends.
    private var offered: Bool { Date.now.ms < suggested.offeredTill }

    private var line: some View {
        let when = Snooze.words(Date(ms: suggested.until))
        return VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                if let by = suggested.by {
                    Button {
                        withAnimation(.snappy) { why.toggle() }
                    } label: {
                        Image(systemName: "sparkles").font(.caption)
                            .frame(minWidth: 34, minHeight: 38)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.teal)
                    .accessibilityLabel(by)
                    .accessibilityHint(why ? "Hides who read its reply so" : "Says who read its reply so")
                }
                // Checked again as it's tapped: a line drawn just before the offer ended is still
                // there.
                Button { if offered { snooze() } } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "moon.zzz").font(.caption).foregroundStyle(.teal)
                        Text("Snooze until \(when)")
                            .font(.footnote.weight(.medium))
                        Spacer(minLength: 0)
                    }
                    .lineLimit(1)
                    .padding(.leading, suggested.by == nil ? 14 : 0)
                    .padding(.trailing, 14)
                    .padding(.vertical, 10)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Snooze until \(when), \(suggested.because)")
                .accessibilityHint("It leaves what waits on you until then")
            }
            if why, let by = suggested.by {
                Text(by)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 14)
                    .padding(.bottom, 10)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        // In suggestions' color, as the Mac's: a suggestion doesn't wait on you.
        .modifier(WaitingCard(tint: .teal, padding: 0))
    }
}

/// What a usage limit that stopped it comes to (the core's `LimitNote`), with Snooze until it
/// lifts beside it while that's offered (the Mac's SessionHeader.tsx, since 2026-11-13; the
/// core's `SuggestedSnooze` for a limit): a tap snoozes it until the limit lifts, as the first
/// time in its Snooze menu does. It's back then, for the minute or few until its Mac tells it to
/// carry on, where its Mac does. Where its account is out of credits, or the limit says no time,
/// the button is Snooze until it has room (a Mac since 0.34): its Mac wakes it once the account
/// has room again, the lift (or a month on) at the latest. Once the limit has lifted, Carry on
/// beside it tells it to now, in one tap rather than typing it, where this phone can act on it
/// there.
private struct LimitLine: View {
    let note: LimitNote
    let suggested: SuggestedSnooze?
    /// Sends what Carry on says; none where it can't be sent from here, when the words say to send
    /// it something instead.
    let carryOn: (() -> Void)?
    /// A message to it is on its way: the button waits, so a second tap doesn't send another
    /// before its Mac says the turn is going.
    var sending = false
    /// Its Mac is there to snooze it: the button waits for it otherwise, as its Snooze menu does.
    var snoozes = true
    /// A still page's (one sliding in): drawn as it is now, not kept ticking.
    var now: Date?
    /// Snoozes it as the snooze offered says: until its time, or until its account has room.
    let snooze: (SuggestedSnooze) -> Void

    var body: some View {
        if let now {
            line(now: now)
        } else {
            TimelineView(.periodic(from: .now, by: 30)) { context in
                line(now: context.date)
            }
        }
    }

    private func line(now: Date) -> some View {
        let lifts = suggested.flatMap { $0.button != nil && now.ms < $0.offeredTill ? $0 : nil }
        let button = carryOn.flatMap { run in note.button.map { (label: $0, run: run) } }
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Label {
                Text(Clock.text(button == nil ? note.saysAlone : note.says, now: now))
            } icon: {
                Image(systemName: "gauge.with.dots.needle.100percent").foregroundStyle(.orange)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let button {
                Button(button.label, action: button.run)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(sending)
                    .accessibilityHint("Sends it a message saying the limit has lifted, to carry on where it left off")
            } else if let lifts, let label = lifts.button {
                // Checked again as it's tapped: drawn up to 30 seconds ago, the offer may have ended.
                Button(label) {
                    if Date.now.ms < lifts.offeredTill { snooze(lifts) }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(!snoozes)
                .accessibilityHint(Snooze.timed(lifts.does ?? "", until: lifts.until, now: now))
            }
        }
    }
}

/// That its account is at a usage limit a new turn on it would stop at, though its own last turn
/// didn't (`SessionRow.accountLimit`): another session's turn was refused there, or its usage reads
/// the limit full. The Mac's header warns of it in amber before you send it something, with Snooze
/// until it lifts beside it while that's worth it; its Move… is the Mac's.
private struct AccountLimitLine: View {
    let note: AccountLimitNote
    /// Its Mac is there to snooze it: the button waits for it otherwise, as its Snooze menu does.
    var snoozes = true
    /// A still page's (one sliding in): drawn as it is now, not kept ticking.
    var now: Date?
    let snooze: (SuggestedSnooze) -> Void

    var body: some View {
        if let now {
            line(now: now)
        } else {
            TimelineView(.periodic(from: .now, by: 30)) { context in
                line(now: context.date)
            }
        }
    }

    private func line(now: Date) -> some View {
        let offer = note.snooze.flatMap { now.ms < $0.offeredTill ? $0 : nil }
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Label {
                Text(Clock.text(note.says, now: now))
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let offer, let label = offer.button {
                // Checked again as it's tapped: drawn up to 30 seconds ago, the offer may have ended.
                Button(label) {
                    if Date.now.ms < offer.offeredTill { snooze(offer) }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(!snoozes)
                .accessibilityHint(Snooze.timed(offer.does ?? "", until: offer.until, now: now))
            }
        }
    }
}

/// A move allowed here that the page waits to follow: the copy the row named before it, if any,
/// and when it was allowed.
private struct MoveFollow: Equatable {
    let before: String?
    let at: Date
}

/// In place of the box of a session its Mac's config has another app run (`SessionRow.hostApp`): its
/// Mac sends it nothing and never goes on with it elsewhere, so it's answered in that app, as the
/// Mac says in its box's place (HostAppBits.tsx `HostAppFoot`).
private struct HostAppNote: View {
    let app: String

    var body: some View {
        Label {
            Text("Runs in \(Text(app).fontWeight(.medium)). Reply in the app.")
        } icon: {
            Image(systemName: "macwindow").foregroundStyle(.secondary)
        }
        .font(.footnote)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 6)
    }
}

/// In place of the box of a session its Mac says moved to another account or harness and goes on
/// as the copy there (`SessionRow.goesOnAs`): its Mac neither sends to it nor resumes it, so the
/// line says where it went and opens the copy, whose box is what you write in, as the Mac's panel
/// gives it the copy's box under a line saying so (MovedNote.tsx).
private struct MovedNote: View {
    let copy: MovedTo
    /// What's written here and not sent (empty for attachments alone), none for nothing.
    var written: String?
    /// The copy's box is empty, so what's here goes into it as it opens; else it stays here,
    /// offered to copy, as nothing joins it onto what's there.
    var goesWith = true
    /// Opens the copy over this page; none on a glance.
    let open: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            line
            if let written {
                if goesWith {
                    Text("What you wrote here goes into its box as it opens.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                } else {
                    Text("Its box has words of its own, so what you wrote here stays here.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    if !written.isEmpty {
                        Button("Copy what you wrote here", systemImage: "doc.on.doc") { UIPasteboard.general.string = written }
                            .font(.footnote)
                    }
                }
            }
        }
    }

    private var line: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Label {
                Text("\(copy.says). It goes on there, so write to it there.")
            } icon: {
                Image(systemName: "arrow.turn.right.up").foregroundStyle(.secondary)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            Button("Open it") { open?() }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .accessibilityHint("Opens the session it goes on as, to write to it there")
        }
        .padding(.vertical, 6)
    }
}

/// Replies another session suggested for this one (a supervisor going over what waits on you),
/// above the box as on the Mac, in a solid card: a tap sends one as it is, as your own message (denying the call it
/// waits on, or declining its questions, and saying this instead, as the box would); held, one goes
/// in the box to change first. Dismiss takes them away on its Mac. They go by themselves once
/// something is sent to it or a turn of its starts.
private struct SuggestedRepliesView: View {
    let suggestions: SuggestedReplies
    /// Why they can't be sent now, when they can't; they can still go in the box.
    let blocked: String?
    let send: (String) -> Void
    let edit: (String) -> Void
    let dismiss: () -> Void
    /// Shown whole. Folded, they're a line over the box, so they don't take the conversation's
    /// room until you look.
    @State private var open = false
    /// Who suggested them and why shows, under the sparkle.
    @State private var why = false

    var body: some View {
        if open {
            whole
        } else {
            folded
        }
    }

    private var folded: some View {
        let count = suggestions.replies.count
        return Button {
            withAnimation(.snappy) { open = true }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "sparkles").font(.caption).foregroundStyle(.teal)
                Text(count == 1 ? "A suggested reply" : "\(count) suggested replies")
                    .font(.footnote.weight(.medium))
                Spacer(minLength: 8)
                Image(systemName: "chevron.up").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            }
            .lineLimit(1)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .modifier(WaitingCard(tint: .teal, padding: 0))
        .contextMenu {
            Button("Dismiss", systemImage: "xmark") { dismiss() }
        }
        .accessibilityLabel(suggestions.by.map { "\(count == 1 ? "A suggested reply" : "\(count) suggested replies") by \($0)" } ?? (count == 1 ? "A suggested reply" : "\(count) suggested replies"))
        .accessibilityHint("Shows them")
    }

    /// Their card has no heading, as on the Mac: its color says they're suggestions, its sparkle
    /// says who suggested them and why when it's tapped, and × takes them away.
    private var whole: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Button {
                    withAnimation(.snappy) { why.toggle() }
                } label: {
                    Image(systemName: "sparkles").font(.caption)
                        .frame(minWidth: 28, minHeight: 22, alignment: .leading)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.teal)
                .accessibilityLabel(byWhom)
                .accessibilityHint(why ? "Hides who suggested them" : "Says who suggested them, and why")
                Spacer(minLength: 8)
                Button(action: dismiss) {
                    Image(systemName: "xmark").font(.caption.weight(.semibold))
                        .frame(width: 28, height: 22)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss")
                .accessibilityHint("Takes these suggestions away")
                Button {
                    withAnimation(.snappy) { open = false }
                } label: {
                    Image(systemName: "chevron.down").font(.caption.weight(.semibold))
                        .frame(width: 28, height: 22)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Fold them away")
            }
            .foregroundStyle(.secondary)
            if why {
                Text([byWhom, suggestions.note].compactMap { $0 }.joined(separator: ": ")).font(.caption).foregroundStyle(.secondary)
            }
            ForEach(Array(suggestions.replies.enumerated()), id: \.offset) { _, reply in
                Button {
                    if blocked == nil { send(reply) } else { edit(reply) }
                } label: {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(reply)
                            .font(.subheadline)
                            .lineLimit(3)
                            .multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Image(systemName: blocked == nil ? "arrow.up.circle.fill" : "square.and.pencil")
                            .foregroundStyle(blocked == nil ? Color.accentColor : .secondary)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .background(.background.secondary, in: .rect(cornerRadius: 14))
                .contextMenu {
                    if blocked == nil {
                        Button("Send", systemImage: "arrow.up") { send(reply) }
                    }
                    Button("Change before sending", systemImage: "square.and.pencil") { edit(reply) }
                    Button("Dismiss all", systemImage: "xmark") { dismiss() }
                }
                .accessibilityHint(blocked ?? "Sends this as your reply")
            }
            if let blocked {
                Text(blocked).font(.caption2).foregroundStyle(.secondary)
            }
        }
        // Solid, as what waits on you is: over the conversation they were hard to read. Its tint is
        // suggestions', as the Mac's: they don't wait on you.
        .modifier(WaitingCard(tint: .teal))
    }

    /// Who suggested them.
    private var byWhom: String {
        suggestions.by.map { "Suggested by \($0)" } ?? "Suggested"
    }
}

/// Where the conversation is scrolled to, and a page waiting for it to stop. A class, so a scroll
/// writes it without redrawing.
@MainActor private final class ScrollSpot {
    /// The top of what's in view, in the conversation's coordinates. Nothing is near it until the
    /// scroll view says where it is.
    var top: CGFloat = .infinity
    /// The scroll view isn't moving: a page can go in above without its motion undoing the hold.
    var still = true
    /// The conversation with a page above, waiting for the scroll view to be still.
    var waiting: [Item]?
    /// How far along holding your place a page going in above is.
    var hold = Hold.none
    /// Opened at the newest and not scrolled by you since.
    var settling = true
    /// The bars came in and moved it off the newest: it's going back, and no page is read above
    /// until it's there.
    var backToEnd = false
    /// The newest went out of view with nothing scrolled nor added: what's over the box is growing
    /// over it, and by how much comes next.
    var covered = false
    /// The newest stays in view as more comes in: from its opening there, until something scrolls it
    /// away, and again once it's back at the end.
    var follows = true
    /// More came in as it was scrolling to the end, which that left short.
    var late = false
    /// When it was last sent to the end.
    var sent = Date.distantPast
    /// When you last dragged the conversation, and tapped it, which can open what's in it.
    var dragged = Date.distantPast
    var tapped = Date.distantPast
    /// Counts the places it's been sent to, a prompt or the newest: a prompt being read back to
    /// goes there only if it's still the last one asked for.
    var trip = 0

    enum Hold: Equatable {
        case none
        /// It's going in; the next layout says how far it pushed what's in view.
        case pageIn
        /// What's in view is being moved back to where it was.
        case scrolling(to: CGFloat)
    }

    struct Place: Equatable {
        var offset: CGFloat
        var inset: CGFloat
        /// What's over the foot: the box and what's above it, and the keyboard.
        var bottom: CGFloat = 0
        var height: CGFloat
        var atEnd = false
        var scrolledUp = false
        var top: CGFloat { offset + inset }
    }
}

extension ScrollGeometry {
    /// Scrolled to the newest: the foot of what's in view, above the reply box, is at the end. Not
    /// by the container's height, which leaves out the bars' insets: with them it said a
    /// conversation at its end was scrolled up, and new messages didn't keep it there.
    var atEnd: Bool { visibleRect.maxY - contentInsets.bottom >= contentSize.height - 60 }
    /// Scrolled far enough up that the newest is out of sight: more than half a screen, so reading
    /// the last reply a little way up doesn't bring the button over it. Not while what's over the
    /// box leaves the conversation no room for it, as an open question with the keyboard up can:
    /// the button sat over the session's name in the navigation bar.
    var scrolledUp: Bool {
        visibleRect.height - contentInsets.top - contentInsets.bottom > 100
            && contentSize.height - (visibleRect.maxY - contentInsets.bottom) > containerSize.height / 2
    }
}

/// Where one of your prompts is against the top of what's in view.
private enum PromptPlace: Equatable {
    /// The whole of it is above the top.
    case gone
    /// It starts above the top and is still partly in view.
    case atTop
    case below

    init(_ frame: CGRect, top: CGFloat) {
        if frame.maxY < top + 8 {
            self = .gone
        } else if frame.minY < top + 2 {
            self = .atTop
        } else {
            self = .below
        }
    }
}

/// Down to the newest, over the foot of the conversation while you've scrolled up from it.
private struct ToNewest: View {
    let size: CGFloat
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "arrow.down")
                .font(.body.weight(.semibold))
                .frame(width: size, height: size)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .circle)
        .accessibilityLabel("Go to the newest")
    }
}

/// Your prompt behind what's in view, two lines of it over the top of the conversation; a tap
/// brings the whole of it up.
private struct PinnedPrompt: View {
    let text: String
    let action: () -> Void

    var body: some View {
        let (line, images) = Self.line(text)
        Button(action: action) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(images > 0 ? "\(Text(Image(systemName: "photo")).foregroundStyle(.secondary)) \(line)" : "\(line)")
                    .font(.subheadline)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "arrow.up")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 18))
        .accessibilityLabel(images == 0 || !Self.hasWords(text) ? "Your prompt: \(line)" : "Your prompt, with \(images == 1 ? "an image" : "\(images) images"): \(line)")
        .accessibilityHint("Shows it in the conversation")
    }

    /// The prompt as a line: its words, on one line, without the images it refers to, which a
    /// photo sign stands for; one of images alone says how many.
    static func line(_ text: String) -> (String, images: Int) {
        let parts = promptParts(text: text)
        let images = parts.count { $0.kind == .image }
        let words = parts.filter { $0.kind != .image }.map(\.text).joined()
            .split(whereSeparator: \.isWhitespace).joined(separator: " ")
        if !words.isEmpty || images == 0 { return (words, images) }
        return (images == 1 ? "An image" : "\(images) images", images)
    }

    /// It has words besides its images: the line is them, and doesn't say the images.
    static func hasWords(_ text: String) -> Bool {
        promptParts(text: text).contains { $0.kind != .image && !$0.text.allSatisfy(\.isWhitespace) }
    }
}

extension ThreadRow: Identifiable {}

/// A row of the conversation as the page draws it, with the items it shows (the core gives their
/// places in the items it laid out): a finished turn's line with the rows folded into it, by the
/// ids the core gave them (`ThreadRow::turn`), or any other row alone.
private struct Shown: Identifiable {
    let row: ThreadRow
    let items: [Item]
    var inner: [Shown] = []
    var id: String { row.id }

    static func of(_ rows: [ThreadRow], in items: [Item]) -> [Shown] {
        var out: [Shown] = []
        for row in rows {
            let shown = Shown(row: row, items: row.items.compactMap { items.indices.contains(Int($0)) ? items[Int($0)] : nil })
            if let turn = row.turn, out.last?.id == turn {
                out[out.count - 1].inner.append(shown)
            } else {
                out.append(shown)
            }
        }
        return out
    }
}

/// The conversation laid out as the Mac's thread lays it out (the core's `thread_rows`), read
/// again only when what it's laid out from changes, not each time the page draws.
@MainActor
private final class RowsMemo {
    private var from: (items: [Item], status: Status, inCard: String?, onTheWay: Bool)?
    private var shown: [Shown] = []

    func rows(_ items: [Item], status: Status, inCard: String?, onTheWay: Bool) -> [Shown] {
        if let from, from.status == status, from.inCard == inCard, from.onTheWay == onTheWay, from.items == items { return shown }
        shown = Shown.of(threadRows(items: items, status: status, inCard: inCard, onTheWay: onTheWay), in: items)
        from = (items, status, inCard, onTheWay)
        return shown
    }
}

/// The rows of a conversation: what's said as `said` draws it, calls as quiet lines, a run of them
/// as one that says what they did, and each finished turn's work as one "Worked for 2m · Ran 19
/// commands" line that opens to it, as the Mac's thread folds them since 2026-11-23. `open` holds
/// the turns opened.
private struct ConversationRows<Said: View>: View {
    let shown: [Shown]
    @Binding var open: Set<String>
    /// The call opened as it ran (`WorkingLine`), which is open here once it's over, until it's shut.
    var opened: Binding<String?> = .constant(nil)
    @ViewBuilder let said: (Item) -> Said

    var body: some View {
        ForEach(shown) { s in
            if s.row.kind == .turn {
                TurnFold(label: s.row.label, open: open.contains(s.id)) {
                    if open.contains(s.id) { open.remove(s.id) } else { open.insert(s.id) }
                } inner: {
                    ForEach(s.inner) { row in
                        flat(row).foregroundStyle(.secondary)
                    }
                }
            } else {
                flat(s)
            }
        }
    }

    @ViewBuilder
    private func flat(_ s: Shown) -> some View {
        switch s.row.kind {
        case .said: if let item = s.items.first { said(item) }
        case .tool, .running: if let item = s.items.first { ToolLine(item: item, opened: opened) }
        case .tools: ToolRun(row: s.row, calls: s.items, opened: opened)
        case .blocked: BlockedLine(row: s.row, notes: s.items)
        case .turn: EmptyView()
        }
    }
}

/// Where its provider's safety filter blocked its replies, one line however many in a row, saying how
/// it went (BlockedNote.tsx): red where they ended the turn. A tap has what its harness told it then,
/// which the Mac has under the pointer.
private struct BlockedLine: View {
    let row: ThreadRow
    let notes: [Item]
    @State private var open = false

    var body: some View {
        // Its harness says the same each time, which is said once.
        let told = notes.reduce(into: [String]()) { all, note in
            let words = note.text.trimmingCharacters(in: .whitespacesAndNewlines)
            if !words.isEmpty, !all.contains(words) { all.append(words) }
        }
        VStack(spacing: 6) {
            Button { withAnimation(.snappy) { open.toggle() } } label: {
                Text("\(Image(systemName: row.ended ? "exclamationmark.shield.fill" : "shield")) \(Text(verbatim: row.label))")
                    .foregroundStyle(row.ended ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(told.isEmpty)
            .accessibilityLabel(row.label)
            .accessibilityHint(told.isEmpty ? "" : open ? "Hides what it was told" : "Shows what it was told")
            if open {
                ForEach(Array(told.enumerated()), id: \.offset) { _, words in
                    Text(verbatim: words)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .font(.caption)
    }
}

/// Your answers to the questions a call asked, where you gave them, as a message of yours, as the
/// Mac's conversation has them (SessionThread.tsx, its answers row): the call's line, where it's
/// been read, still opens to the questions with what you picked.
private struct AnswersBubble: View {
    let answers: [AnswerLine]

    var body: some View {
        HStack {
            Spacer(minLength: 40)
            YourAnswers(answers: answers)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Color.accentColor.opacity(0.15), in: .rect(cornerRadius: 16))
                .textSelection(.enabled)
        }
    }
}

/// A finished turn's work as one quiet line, a rule under it while it's shut, that opens to what
/// it holds, set in under a line down its side (SessionThread.tsx `TurnFoldView`).
private struct TurnFold<Inner: View>: View {
    let label: String
    let open: Bool
    let toggle: () -> Void
    @ViewBuilder let inner: () -> Inner

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation(.snappy) { toggle() }
            } label: {
                HStack(spacing: 5) {
                    Text(label).lineLimit(1)
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    Spacer(minLength: 0)
                }
                .font(.caption)
                .foregroundStyle(open ? .secondary : .tertiary)
                .padding(.bottom, open ? 0 : 6)
                .overlay(alignment: .bottom) {
                    if !open { Divider() }
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(label)
            .accessibilityValue(open ? "Open" : "Folded")
            if open {
                VStack(alignment: .leading, spacing: 14) { inner() }
                    .padding(.leading, 11)
                    .overlay(alignment: .leading) {
                        Rectangle().fill(.quaternary).frame(width: 1.5)
                    }
            }
        }
    }
}

/// One thing said: your prompts on the right, the agent's replies as text, notes small between. A
/// prompt the session took back before its agent answered says so, and can go back in the box.
private struct ItemView: View {
    let item: Item
    var putBack: ((String) -> Void)?
    /// Goes on from just before this prompt of yours with an edit of it, where it can (a Mac before
    /// 0.58).
    var editFrom: (() -> Void)?
    /// Fork from here on it, where the session can be acted on and the message has one.
    var forkFrom: ((MessageFork) -> Void)?

    var body: some View {
        switch item.kind {
        case .you where item.input != nil:
            RanCommand(command: item.input ?? "", note: item.ranNote, failed: item.failed) {
                if let output = item.output, !output.isEmpty { OutputView(item: item, output: output, auto: false) }
            }
        case .you:
            VStack(alignment: .trailing, spacing: 6) {
                HStack {
                    Spacer(minLength: 40)
                    PromptText(text: item.text)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(Color.accentColor.opacity(item.withdrawn ? 0.06 : 0.15), in: .rect(cornerRadius: 16))
                        .foregroundStyle(item.withdrawn ? .secondary : .primary)
                        .textSelection(.enabled)
                        .modifier(ForkMenu(item: item, fork: forkFrom, edit: editFrom))
                }
                if item.withdrawn {
                    Text("Taken back: the turn was stopped before a reply, so the agent never saw this.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                    if let putBack {
                        Button("Put back in the box", systemImage: "arrow.uturn.backward") { putBack(item.text) }
                            .font(.caption)
                    }
                }
            }
        case .agent where item.failed:
            TurnError(text: item.text)
                .modifier(ForkMenu(item: item, fork: forkFrom))
        case .agent:
            MarkdownText(text: item.text, files: item.files)
                .modifier(ForkMenu(item: item, fork: forkFrom))
        case .answers:
            AnswersBubble(answers: item.answers)
        case .tool:
            ToolLine(item: item)
        case .note:
            Text(verbatim: item.text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity)
        case .codealong where item.card?.said != nil:
            HStack {
                Spacer(minLength: 40)
                HStack(alignment: .firstTextBaseline, spacing: 7) {
                    Image(systemName: "waveform").imageScale(.small).foregroundStyle(Color.accentColor).accessibilityLabel("You said")
                    Text(verbatim: item.card?.said ?? "").textSelection(.enabled)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Color.accentColor.opacity(0.15), in: .rect(cornerRadius: 16))
            }
        case .peer, .codealong, .brief:
            if let card = item.card {
                MessageCard(item: item, card: card, putBack: putBack)
                    .modifier(ForkMenu(item: item, fork: item.kind == .brief ? forkFrom : nil))
            } else {
                MarkdownText(text: item.text).foregroundStyle(.secondary)
            }
        }
    }
}

/// The error that ended a turn, which its harness writes as the agent's reply (Claude Code's API
/// errors), under the agent's own last words, as the Mac's conversation draws one since 0.61.
private struct TurnError: View {
    let text: String

    var body: some View {
        Label {
            Text(inline(text))
        } icon: {
            Image(systemName: "exclamationmark.triangle").imageScale(.small)
        }
        .font(.footnote)
        .foregroundStyle(.red)
        .textSelection(.enabled)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(.red.opacity(0.1), in: .rect(cornerRadius: 10))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Its turn ended on an error: \(text)")
    }
}

/// A command you ran in a session's shell, or in a terminal for it, as typed there, led by its `!`,
/// and what it printed (ThreadRows.tsx `RanCommand`).
struct RanCommand<Output: View>: View {
    let command: String
    /// What came of it, as its Mac says: how it exited, that it printed nothing, or that only its
    /// last lines are here.
    let note: String?
    let failed: Bool
    @ViewBuilder let output: Output

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Block(text: "! \(command)")
            output
            if let note {
                Text(verbatim: note)
                    .font(.caption)
                    .foregroundStyle(failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                    .textSelection(.enabled)
            }
        }
        .padding(.leading, 40)
    }
}

extension RanCommand where Output == Block? {
    /// With all it printed at hand, as a bot's conversation has it.
    init(_ ran: BotRan) {
        self.init(command: ran.command, note: ran.note, failed: ran.failed) {
            if let printed = ran.output { Block(text: printed, failed: ran.failed) }
        }
    }
}

/// A message that's neither yours nor the agent's (Codealong's own, or another session's) as a
/// quiet card, as the Mac's conversation draws one (MessageCard.tsx). Its head is one line: its
/// icon, what it is and who it's from (the core's `Card`, whose links open as the conversation's
/// do), when (or `side` in its place), and a chevron where there's more to show. Under it the
/// message: Codealong's with its line hidden until it's opened, one from a Mac before that line by
/// its first ten lines, a long one fading out until it's opened. Another session's is its line
/// alone: its sender, FYI where it was sent as one, and as much of the message as fits, which
/// opens to the whole where the line doesn't say all of it, or the message has a link that works
/// only there. The prompt its session was started with, where you didn't write it, is one too
/// (briefs.rs): whose it is over its first lines, or, for a review of a PR, the PR and the files
/// Codealong gave with it. A tap on the head opens and closes it, as the chevron does; one on a link
/// goes where the link goes. One the session took back shows whole, saying so, and can go back in the
/// box, as a prompt of yours it took back can.
private struct MessageCard: View {
    let text: String
    let at: Int64
    var taken = false
    let card: Card
    /// It's the prompt its session was started with, which reads as it was written.
    var brief = false
    var putBack: ((String) -> Void)?
    /// What the head says in place of when: a held message's state, and what can be done to it.
    var side: AnyView?
    @State private var opened = false
    /// Its message is longer than its first lines.
    @State private var long = false
    /// How wide another session's line is whole, and how wide the head lets it be.
    @State private var lineWidth: CGFloat = 0
    @State private var lineRoom: CGFloat = 0
    /// A PR or a commit it names is a link in the message too.
    @Environment(\.repoHere) private var here
    /// A line of the message's text, which it's cut to ten of.
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 22

    init(item: Item, card: Card, putBack: ((String) -> Void)?) {
        self.init(text: item.text, at: item.at, taken: item.withdrawn, card: card, brief: item.kind == .brief, putBack: putBack)
    }

    init(text: String, at: Int64, taken: Bool = false, card: Card, brief: Bool = false, putBack: ((String) -> Void)? = nil, side: AnyView? = nil) {
        self.text = text
        self.at = at
        self.taken = taken
        self.card = card
        self.brief = brief
        self.putBack = putBack
        self.side = side
    }

    private var cut: CGFloat { lineHeight * CGFloat(card.firstLines) }
    /// There's more to show than it does closed: for another session's, more than its line says,
    /// a link that works only in the message, or a line the head's width cuts. Once open, it
    /// closes again.
    private var opens: Bool {
        guard !taken else { return false }
        if card.line != nil { return opened || !card.whole || card.links || lineWidth > lineRoom + 1 || here.map { namesInRepo(text: text, here: $0) } == true }
        return card.headOnly || long
    }
    private var open: Bool { opened || taken }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            head
            if open || !card.headOnly {
                message
                    .padding(.horizontal, 12)
                    .padding(.bottom, 10)
            } else if let start = card.start {
                MarkdownText(text: start)
                    .font(.subheadline)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 10)
            }
            if taken {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Taken back: the turn was stopped before a reply, so the agent never saw this.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if let putBack {
                        Button("Put back in the box", systemImage: "arrow.uturn.backward") { putBack(text) }
                            .font(.caption)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 10)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: .rect(cornerRadius: 12))
    }

    private var head: some View {
        HStack(spacing: 8) {
            Image(systemName: card.icon.symbol)
                .foregroundStyle(.tertiary)
                .accessibilityLabel(brief ? card.start == nil ? "Another session started this one, and wrote this" : "Codealong started this session, and wrote this" : card.icon == .peer ? "Another session sent this" : "Codealong sent this by itself")
            if let line = card.line {
                // Its line has no text to select, so the message is copied from its menu, as the
                // Mac's Copy message.
                peerLine(line)
                    .contextMenu {
                        Button("Copy message", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
                    }
            } else {
                Text(MarkdownText.inline(card.title))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            if let side {
                side
            } else if at > 0 {
                // How long ago, briefly, as the list's rows say it: the head is narrow on a phone,
                // and what the message says needs the room.
                let date = Date(ms: at)
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    Text(Clock.ago(at, now: context.date))
                        .monospacedDigit()
                }
                .accessibilityLabel(date.formatted(date: .abbreviated, time: .shortened))
                .help(date.formatted(date: .abbreviated, time: .shortened))
            }
            if opens {
                Button(opened ? "Show less" : "Show the whole message", systemImage: opened ? "chevron.up" : "chevron.down", action: toggle)
                    .labelStyle(.iconOnly)
                    .frame(minWidth: 28, minHeight: 28)
                    .contentShape(.rect)
            }
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
        .padding(.leading, 10)
        .padding(.trailing, opens ? 4 : 10)
        .frame(minHeight: 36)
        .contentShape(.rect)
        .onTapGesture { if opens { toggle() } }
    }

    /// Another session's head, on one line cut where it ends (the Mac's `PeerCard`): its sender,
    /// FYI where it was sent as one, and, while it's closed, as much of the message as fits, quieter.
    /// Open, the whole message under it says it instead.
    private func peerLine(_ line: String) -> some View {
        let name = Text(MarkdownText.inline(card.title))
        let fyi = Text(card.fyi ? "  FYI" : "").font(.caption2.weight(.semibold)).foregroundStyle(.blue)
        let said = Text("\(name)\(fyi)")
        let whole = Text("\(said)\(Text("  " + line).foregroundStyle(.tertiary))")
        return (opened ? said : whole)
            .lineLimit(1)
            .truncationMode(.tail)
            .frame(maxWidth: .infinity, alignment: .leading)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { lineRoom = $0 }
            // The line as wide as it would be, to tell whether the head cuts it.
            .background(alignment: .leading) {
                whole
                    .lineLimit(1)
                    .fixedSize()
                    .hidden()
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { lineWidth = $0 }
            }
            .accessibilityElement(children: .combine)
            .accessibilityHint(card.fyi ? "Sent as an FYI: it doesn't wait on an answer" : "")
    }

    /// The message, whole, or cut to its first lines and fading out while it's closed.
    private var message: some View {
        Group {
            // A brief is drawn as the prompt it was, its images with it.
            if brief { PromptText(text: text, side: .leading) } else { MarkdownText(text: text) }
        }
        .fixedSize(horizontal: false, vertical: true)
        // The size is read off the main actor, so it gets the cut as a value.
        .onGeometryChange(for: Bool.self) { [cut = cut] in $0.size.height > cut + 1 } action: { long = $0 }
        .frame(maxHeight: open || card.headOnly ? nil : cut, alignment: .top)
        .clipped()
        .mask {
            let fades = long && !open && !card.headOnly
            LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: fades ? 0.8 : 1), .init(color: .black.opacity(fades ? 0 : 1), location: 1)], startPoint: .top, endPoint: .bottom)
        }
    }

    private func toggle() {
        withAnimation(.snappy) { opened.toggle() }
    }
}

private extension CardIcon {
    /// What it shows, as the Mac's card shows a PR, a helper, a schedule, a review, carrying on, and
    /// a message.
    var symbol: String {
        switch self {
        case .pr: "arrow.triangle.pull"
        case .helper: "person.2"
        case .schedule: "calendar"
        case .review: "eye"
        case .carryOn: "play"
        case .codealong: "message"
        case .peer: "bubble.left"
        }
    }
}

/// A message on its way from here, at the end of the conversation until the session's record has
/// it: sending, then sent with what its Mac said, as the Mac's thread shows one (SessionThread.tsx
/// `Unsaid`). One the session shows no sign of a while after it went says it may not have reached
/// it, and can be put away. A bot's page shows what you wrote to its session the same way.
struct OutgoingView: View {
    let outgoing: Outgoing
    /// Its session's harness holds it until the turn it's taking ends: it says so for as long.
    var held = false
    /// Its session is working, on it as far as anyone can tell.
    var working = false
    let dismiss: () -> Void

    var body: some View {
        TimelineView(.periodic(from: .now, by: 5)) { context in
            let unconfirmed = isUnconfirmed(at: context.date)
            VStack(alignment: .trailing, spacing: 4) {
                if let card = outgoing.card {
                    // Codealong's own, or another session's, as its card, saying how it goes in
                    // place of when.
                    MessageCard(text: card.said, at: Int64(outgoing.at.timeIntervalSince1970 * 1000), card: card.card, side: AnyView(Text(unconfirmed ? "Not in the session yet" : state(now: context.date))))
                } else {
                    HStack {
                        Spacer(minLength: 40)
                        Group {
                            if outgoing.answers.isEmpty { PromptText(text: outgoing.text) } else { YourAnswers(answers: outgoing.answers) }
                        }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 8)
                            .background(Color.accentColor.opacity(sent ? 0.15 : 0.08), in: .rect(cornerRadius: 16))
                            .foregroundStyle(sent ? .primary : .secondary)
                    }
                    Text(unconfirmed ? "Not in the session yet" : state(now: context.date))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                if unconfirmed {
                    Text("It went, but the session hasn’t shown it. It may not have reached it.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                    Button("Stop showing this", systemImage: "xmark", action: dismiss)
                        .font(.caption)
                }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }

    private var sent: Bool {
        if case .sent = outgoing.state { true } else { false }
    }

    /// What it says of itself at `now`: held, how long since it went too, once that's a minute, as
    /// one its harness lists does (the Mac's ThreadRows.tsx `Unsaid`): it's the only row of one whose
    /// harness says only that it holds something.
    private func state(now: Date) -> String {
        if held { return HeldView.said(Int64(outgoing.at.timeIntervalSince1970 * 1000), now: now) }
        return switch outgoing.state {
        case .queued, .sending: "Sending…"
        case .sent(let message, _, _): message.isEmpty ? "Sent" : message
        }
    }

    private func isUnconfirmed(at now: Date) -> Bool {
        // What answered it went with its answer, which its Mac took.
        guard !held, !working, outgoing.sentAs == .prompt, case .sent(_, let at, _) = outgoing.state else { return false }
        // From when it was taken, where its harness held it: until then it couldn't show.
        return now.timeIntervalSince(max(at, outgoing.taken ?? at)) > Outgoing.confirm
    }
}

/// A message the session's harness holds until the turn it's taking ends, whoever sent it, at the
/// end of the conversation after that turn, as the Mac's thread shows one (SessionThread.tsx
/// `NotYetSaid`): faint, saying so, with Send now while the turn would take it sooner, as Steer
/// beside one in the Codex app does, then Edit, as ↑ in Claude Code's box, and Remove, as the trash
/// in the Codex app. A bot's page shows what you wrote of what its session holds the same way.
struct HeldView: View {
    let message: HeldMessage
    /// Another is being taken out: wait for that.
    let busy: Bool
    /// Why Send now, Edit or Remove didn't, when it didn't.
    let why: String?
    /// Sends it into the turn now; none where the turn can't take it or nothing can be sent here.
    var sendNow: (() -> Void)?
    /// Takes it out into the box below; none where its words can't be had, too.
    var edit: (() -> Void)?
    /// Takes it out, so it's never sent; none as for Send now.
    var remove: (() -> Void)?

    static let words = "Queued until this turn ends"

    /// What a message held since `at` says at `now`: how long it has waited too once that's a
    /// minute, so one held for hours doesn't look as fresh as one held a moment (the Mac's
    /// ThreadRows.tsx `queuedState`): "Queued 6m, until this turn ends".
    static func said(_ at: Int64, now: Date) -> String {
        Clock.queued(at, now: now).map { "Queued \($0), until this turn ends" } ?? words
    }

    /// Queued, and how long, where a card says it in place of when (ThreadRows.tsx `queuedWord`):
    /// "Queued 1h 57m".
    static func word(_ at: Int64, now: Date) -> String {
        Clock.queued(at, now: now).map { "Queued \($0)" } ?? "Queued"
    }

    var body: some View {
        if let card = message.notYours {
            notYours(card)
        } else {
            yours
        }
    }

    /// Codealong's own, or another session's, shows as it will once it goes in (the core's
    /// `HeldCard`), saying it's queued where it would say when, with Send now and Remove but no
    /// Edit: what it says isn't yours to rewrite (the Mac's ThreadRows.tsx `HeldCard`).
    private func notYours(_ card: HeldCard) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            MessageCard(text: card.said, at: message.at, card: card.card, side: AnyView(queued))
            if let why {
                Text(why)
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// Queued, and what can be done to it from here, in place of when on its card's head.
    private var queued: some View {
        HStack(spacing: 2) {
            TimelineView(.periodic(from: .now, by: 30)) { context in
                Text(Self.word(message.at, now: context.date))
                    .accessibilityHint(Self.words)
            }
            Group {
                if let sendNow {
                    Button("Send now", systemImage: "bolt", action: sendNow)
                        .accessibilityHint("Into the turn it's taking, rather than once the turn ends")
                }
                if let remove {
                    Button("Remove", systemImage: "trash", action: remove)
                        .accessibilityHint("So it's never sent")
                }
            }
            .labelStyle(.iconOnly)
            .frame(minWidth: 28, minHeight: 28)
            .contentShape(.rect)
            .disabled(busy)
        }
    }

    private var yours: some View {
        VStack(alignment: .trailing, spacing: 4) {
            HStack {
                Spacer(minLength: 40)
                PromptText(text: message.text)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(Color.accentColor.opacity(0.08), in: .rect(cornerRadius: 16))
                    .foregroundStyle(.secondary)
            }
            HStack(spacing: 10) {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    Text(Self.said(message.at, now: context.date))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                Group {
                    if let sendNow {
                        Button("Send now", systemImage: "bolt", action: sendNow)
                            .accessibilityHint("Into the turn it's taking, rather than once the turn ends")
                    }
                    if let edit {
                        Button("Edit", systemImage: "pencil", action: edit)
                            .accessibilityHint("Out of the queue into the box below, so it can't go while you change it")
                    }
                    if let remove {
                        Button("Remove", systemImage: "trash", action: remove)
                            .accessibilityHint("So it's never sent")
                    }
                }
                .labelStyle(.iconOnly)
                .font(.footnote)
                .frame(minWidth: 28, minHeight: 28)
                .contentShape(.rect)
                .disabled(busy)
            }
            if let why {
                Text(why)
                    .font(.caption)
                    .foregroundStyle(.red)
                    .multilineTextAlignment(.trailing)
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

/// What a queued message's Send now, Edit or Remove didn't do, and why.
struct Unheld {
    let id: String
    let why: String
    var removing = false
    /// The words an Edit was taking back.
    var words: String?
}

/// Why one taken out didn't come out cleanly, where it's no longer held to say it under, as the
/// Mac's thread says it: a turn took it first, say.
struct UnheldView: View {
    let unheld: Unheld
    /// Puts the words an Edit was taking back in the box.
    let putInBox: (() -> Void)?
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            Text(unheld.why)
                .font(.caption)
                .foregroundStyle(.red)
                .multilineTextAlignment(.trailing)
            HStack(spacing: 12) {
                if let putInBox {
                    Button("Put in the box", systemImage: "pencil", action: putInBox)
                }
                Button("Stop showing this", systemImage: "xmark", action: dismiss)
                    .labelStyle(.iconOnly)
            }
            .font(.caption)
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

/// A prompt of yours, as the Mac's thread draws one now: its Markdown drawn as an agent's reply's
/// is (headings, lists, code, tables, bold), but kept as you typed it, its line breaks and
/// indentation as they were (the core's `prompt_markdown`); its web links opening; the images
/// Codealong kept for it shown above its words (read from its Mac), and the files named.
struct PromptText: View {
    let text: String
    /// On the side of its bubble, or for a brief, which isn't yours, on its card's.
    var side: HorizontalAlignment = .trailing
    @Environment(\.imageMac) private var mac

    var body: some View {
        let parts = promptParts(text: text)
        let images = mac == nil ? [] : parts.compactMap { $0.kind == .image ? $0.url : nil }
        VStack(alignment: side, spacing: 8) {
            // One big; more three to a row, small enough for the narrowest phone's bubble.
            if let mac, !images.isEmpty {
                let size: CGFloat = images.count == 1 ? 180 : 72
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(size), spacing: 6), count: min(images.count, 3)), alignment: side, spacing: 6) {
                    ForEach(Array(images.enumerated()), id: \.offset) { _, path in
                        KeptImage(mac: mac, path: path, side: size)
                    }
                }
            }
            if PinnedPrompt.hasWords(text) {
                MarkdownText(text: text, written: true)
            }
        }
    }
}

/// A run of tool calls between what was said as one quiet line that says what they did, with an icon
/// for what they mostly did, that opens to them, as the Mac's thread draws one (ThreadRows.tsx
/// `CompactRunHead`): in the agent's own words for them where it has them ("Find the callers · Read
/// a.rs and b.rs · Run the tests"), with how many failed and how many there are at its end, else in
/// plain ones ("Edited 2 files and ran 3 commands"). The words are the core's. The call the session
/// waits on you for shows under it on its own, where no card does.
private struct ToolRun: View {
    let row: ThreadRow
    /// Its calls, in order.
    let calls: [Item]
    /// The call opened as it ran, which is open under it where it's gone in with these.
    @Binding var opened: String?
    @State private var open = false
    @Environment(\.pressedOutput) private var pressed

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation(.snappy) { open.toggle() }
            } label: {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: icon).imageScale(.small).frame(width: 16)
                    // Its calls' own words take a second line: one on a phone says only the first.
                    Text(words).lineLimit(row.count == nil ? 1 : 2).multilineTextAlignment(.leading)
                    if !open, let count = row.count {
                        Text(count).monospacedDigit().fixedSize()
                    }
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    Spacer(minLength: 0)
                }
                .font(.caption)
                .foregroundStyle(.tertiary)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel([String(words.characters), open ? nil : row.count].compactMap { $0 }.joined(separator: ", "))
            .accessibilityValue(open ? "Open" : "Folded")
            if open {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(row.lastShown ? Array(calls.dropLast()) : calls, id: \.id) { ToolLine(item: $0, opened: $opened) }
                }
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    Rectangle().fill(.quaternary).frame(width: 1).padding(.leading, 7)
                }
            }
            if row.lastShown, let last = calls.last {
                ToolLine(item: last)
            }
        }
        .onChange(of: pressed, initial: true) {
            if let pressed, calls.dropLast(row.lastShown ? 1 : 0).contains(where: { $0.id == pressed }) { open = true }
        }
    }

    /// What its calls did; open, only how many there are, since they say what they did under it.
    private var words: AttributedString {
        if open, let opened = row.opened { return AttributedString(opened) }
        return MarkdownText.label(inlineMarkdown(text: row.label))
    }

    /// The Mac's icons for what a run mostly did (turnFolds.ts `summaryIcon`).
    private var icon: String {
        switch row.icon {
        case .edit: "chevron.left.forwardslash.chevron.right"
        case .command: "terminal"
        case .agent: "sparkles"
        case .search: "magnifyingglass"
        case .read: "doc"
        case .other: "bolt"
        }
    }
}

/// A tool call as one quiet line that opens to what went in and came out: a command by what its
/// agent said it's for, where it did, with the command after it, or in its place what went wrong
/// (the core's `CallLine`). One that failed starts with a cross, and ends on what it exited with. A
/// call that asked you questions says so and opens to them, with what you picked. The call the
/// card below shows has none while it does (`cardLine`). A page on the web it made or opened (an
/// artifact Claude Code published) is a link under it, and the files it handed you show there, or in
/// its place where they're all there is to it.
private struct ToolLine: View {
    let item: Item
    /// The call opened as it ran, on the line at the conversation's end (`running`): it goes on to
    /// another place in the conversation once it's over, and is open there until it's shut.
    @Binding var opened: String?
    var running = false
    @State private var open: Bool
    @Environment(\.pressedOutput) private var pressed

    init(item: Item, opened: Binding<String?> = .constant(nil), running: Bool = false) {
        (self.item, self.running) = (item, running)
        _opened = opened
        _open = State(initialValue: item.id == opened.wrappedValue)
    }

    var body: some View {
        // The files say it all: its line would only name the command that showed them.
        if item.presents {
            SentFilesView(files: item.files, caption: item.caption, headed: true)
        } else {
            line
        }
    }

    private var line: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation(.snappy) { open.toggle() }
                if running, open { opened = item.id } else if !open, opened == item.id { opened = nil }
            } label: {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    if item.failed {
                        Image(systemName: "xmark").imageScale(.small).fontWeight(.semibold).foregroundStyle(.red)
                    }
                    Text(label)
                        .lineLimit(open ? nil : 1)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if item.failed, let code = item.line?.code {
                        Text(verbatim: "exit \(code)").monospacedDigit().foregroundStyle(.tertiary).fixedSize()
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(item.failed ? "Failed: \(String(label.characters))" : String(label.characters))
            if let link = item.link, let url = URL(string: link.url) {
                HStack(spacing: 6) {
                    Link(destination: url) {
                        Label(link.title, systemImage: "arrow.up.right.square")
                            .font(.caption.weight(.medium))
                    }
                    if let note = link.note {
                        Text(note).font(.caption).foregroundStyle(.tertiary)
                    }
                }
            }
            if !item.files.isEmpty {
                SentFilesView(files: item.files, caption: item.caption)
            }
            if open {
                if !item.questions.isEmpty {
                    AskedList(questions: item.questions)
                    // Declined, or refused: why, from its result. Answered, the picks say it all.
                    if item.failed, let output = item.output, !output.isEmpty { OutputView(item: item, output: output) }
                } else {
                    if let input = item.input, !input.isEmpty { Block(text: input) }
                    if let output = item.output, !output.isEmpty { OutputView(item: item, output: output) }
                }
            }
        }
        .onChange(of: pressed, initial: true) {
            if pressed == item.id { open = true }
        }
    }

    /// A question call's line: what it asks about, by the questions' headers when they all have one,
    /// else the first question with its bold and code, its links only words, since the line is a
    /// button.
    private var label: AttributedString {
        guard let first = item.questions.first else { return callLabel }
        let headers = item.questions.compactMap(\.header)
        let named = headers.count == item.questions.count ? headers.joined(separator: ", ") : first.question
        return AttributedString("Asks you · ") + MarkdownText.label(markdownLineMarked(text: named))
    }

    /// Any other's: what it says it's for, and, quieter, the command, which the block under it has
    /// once it's open, or what went wrong.
    private var callLabel: AttributedString {
        guard let line = item.line else { return inline(item.text) }
        var words = MarkdownText.label(inlineMarkdown(text: line.words))
        var rest: AttributedString?
        if let wrong = line.wrong {
            rest = AttributedString(wrong)
            rest?.foregroundColor = .red
        } else if let command = line.command, !(open && line.about) {
            rest = AttributedString(command)
            if line.about { rest?.foregroundColor = Color(.tertiaryLabel) }
        }
        if var rest {
            rest.inlinePresentationIntent = .code
            words += AttributedString(line.about ? "  " : " ") + rest
        }
        return words
    }
}

/// What a question's choice would look like, under the button that picks it and outside it, so its
/// words can be selected and a link in it followed without picking: in monospace as written, a
/// mockup's lines whole, scrolling sideways, and a draft's wrapping (`ChoicePreview.wraps`).
struct ChoicePreviewView: View {
    let preview: ChoicePreview

    var body: some View {
        Group {
            if preview.wraps {
                words
            } else {
                ScrollView(.horizontal) { words }
                    .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background, in: .rect(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.quaternary))
    }

    private var words: some View {
        Text(linkedText(preview.text))
            .font(.caption.monospaced())
            .textSelection(.enabled)
            .padding(8)
    }
}

/// Questions a session or a bot asked, with each choice and, once answered, what you picked, as
/// the Mac's QuestionList.tsx lays them out. Answered, only what you picked looks as it previewed.
struct AskedList: View {
    let questions: [Question]
    /// The pictures and files a bot's questions show and name, and its choices, with theirs.
    var files: [SentFile] = []
    var choices: [BotAskQuestion] = []

    var body: some View {
        let answered = questions.contains(where: \.answered)
        VStack(alignment: .leading, spacing: 10) {
            ForEach(questions, id: \.question) { q in
                VStack(alignment: .leading, spacing: 4) {
                    // On a line of its own: the question can start with a list or a heading.
                    if let header = q.header {
                        Text(header).font(.caption.weight(.semibold))
                    }
                    MarkdownText(text: q.question, files: files).font(.caption)
                    ForEach(Array(q.options.enumerated()), id: \.offset) { i, o in
                        let picked = q.picked.contains(o.label)
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(verbatim: "\(i + 1).").monospacedDigit()
                            Text(o.label).fontWeight(picked ? .semibold : .regular)
                            if picked { Image(systemName: "checkmark").accessibilityLabel("Your pick") }
                        }
                        .font(.caption)
                        .foregroundStyle(picked ? .primary : .secondary)
                        // Its links open here, where nothing is picked by a tap on it.
                        if let d = o.description {
                            Text(MarkdownText.inline(d)).font(.caption).foregroundStyle(.secondary)
                        }
                        if let theirs = choices.first(where: { $0.question == q.question })?.options.first(where: { $0.label == o.label })?.files, !theirs.isEmpty {
                            SentFilesView(files: theirs, caption: nil)
                        }
                        if let preview = o.preview, picked || !answered {
                            ChoicePreviewView(preview: preview)
                        }
                    }
                    if !q.own.isEmpty {
                        Text("Your answer: \(q.own.joined(separator: ", "))").font(.caption).foregroundStyle(.primary)
                    }
                    if !q.answered && answered {
                        Text("Not answered").font(.caption).foregroundStyle(.tertiary)
                    }
                }
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: .rect(cornerRadius: 8))
    }
}

/// Inline Markdown, code spans and emphasis, keeping the text's own line breaks, with its links
/// settled as the Mac settles them (the core's `inline_markdown`): web links open, bare ones too.
private func inline(_ s: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    let settled = inlineMarkdown(text: s)
    return (try? AttributedString(markdown: settled, options: options)) ?? AttributedString(s)
}

/// The line at the end of a conversation while its agent works, there for the whole turn, as the
/// Mac's working line is (Working.tsx): the call it's running, by its own line where the
/// conversation has it, which opens to what went in, else as its Mac names it as it starts. A call
/// is on this line alone until it's over: in rows of its own that came and went, each moved the
/// whole conversation up and down again.
private struct WorkingLine: View {
    let call: Item?
    let tool: String?
    /// Its reply is being written over it.
    let writes: Bool
    /// The call that's open here, so it's still open in the conversation once it's over.
    @Binding var opened: String?
    /// How wide the spinner is, which grows with the words.
    @ScaledMetric(relativeTo: .caption) private var spinner = 16.0

    var body: some View {
        HStack(alignment: .top, spacing: 6) {
            // As tall as the words beside it, which it sits level with, whatever size they are.
            Text(verbatim: " ")
                .font(.caption)
                .frame(width: spinner)
                .overlay { ProgressView().controlSize(.mini) }
                .accessibilityHidden(true)
            if let call {
                // Another call's starts shut.
                ToolLine(item: call, opened: $opened, running: true).id(call.id)
            } else {
                Text(tool.map { Clock.text($0, now: .now) } ?? AttributedString(writes ? "Writing…" : "Working…"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// At the end of the conversation of a session that works only in that it waits, as the Mac's
/// thread says it in its working line's place (Working.tsx `Waiting`): "Running in Ghostty" and
/// the command you allowed there, which its agent waits on, "Your command in Ghostty" and one you
/// ran for it, with where what it prints goes under it, "Waiting on 3 background agents" with what
/// each is for under it (the Mac's hover), or "Waiting on" a command its turn left running in the
/// background. The command on a line; held, it can be copied whole. Its turn over, "Waiting on 2
/// helpers" and for how long, read again every half a minute.
struct WaitsOnLine: View {
    let waits: WaitsOn

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                StatusMark(status: .working, stalled: false, waiting: waits.waiting)
                Text(waits.lead)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                    .layoutPriority(1)
                if let since = waits.since {
                    TimelineView(.periodic(from: .now, by: 30)) { context in
                        Text(Clock.elapsed(since, now: context.date))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.tertiary)
                    }
                }
                if let command = waits.command {
                    Text(verbatim: command)
                        .font(.caption.monospaced())
                        .lineLimit(1)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(.background.secondary, in: .rect(cornerRadius: 4))
                }
            }
            ForEach(Array(waits.agents.enumerated()), id: \.offset) { _, errand in
                Text(verbatim: errand)
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .padding(.leading, 16)
            }
            if let then = waits.then {
                Text(then)
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .padding(.leading, 16)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .contextMenu {
            if let written = waits.written {
                Button("Copy command", systemImage: "doc.on.doc") { UIPasteboard.general.string = written }
            }
        }
    }
}

/// A tool's input or output as it was written, every character of it, its web links opening (the
/// core's `linked_output`), scrolling both ways past a few lines, with a button that copies it.
struct Block: View {
    /// What it shows, in pieces of whole lines laid out only as they scroll into view: the whole
    /// of an output its Mac cut for the page can be a megabyte (the core's `FullOutput`). Text
    /// the page has is one piece.
    let pieces: [String]
    /// All of it, for Copy.
    let text: String
    var failed = false
    /// How tall the text is: the box is as tall, up to a point, and scrolls past it.
    @State private var height: CGFloat = 0
    /// How wide the box is: the text is at least as wide, from its leading edge, since a lazy
    /// stack narrower than a box that scrolls both ways sits in its middle.
    @State private var width: CGFloat = 0

    init(text: String, failed: Bool = false) {
        self.init(pieces: [text], text: text, failed: failed)
    }

    init(pieces: [String], text: String, failed: Bool = false) {
        self.pieces = pieces
        self.text = text
        self.failed = failed
    }

    var body: some View {
        ScrollView([.horizontal, .vertical]) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(pieces.indices, id: \.self) { i in
                    BlockPiece(text: pieces[i], failed: failed)
                }
            }
            .frame(minWidth: max(width - 44, 0), alignment: .leading)
            .padding(8)
            .padding(.trailing, 28)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .frame(height: min(max(height, 32), 220))
        .frame(maxWidth: .infinity, alignment: .leading)
        .scrollBounceBehavior(.basedOnSize)
        .background(.background.secondary, in: .rect(cornerRadius: 8))
        .overlay(alignment: .topTrailing) { CopyButton(text: text) }
    }
}

/// A piece of a block's text, its links as the core finds them.
private struct BlockPiece: View, Equatable {
    let text: String
    let failed: Bool

    var body: some View {
        Text(linkedText(text))
            .font(.caption2.monospaced())
            .foregroundStyle(failed ? .red : .primary)
            .textSelection(.enabled)
    }
}

/// Text as it was written, its web links opening (the core's `linked_output`).
private func linkedText(_ text: String) -> AttributedString {
    var out = AttributedString()
    for span in linkedOutput(text: text) {
        var piece = AttributedString(span.text)
        if let url = span.url.flatMap(URL.init(string:)) { piece.link = url }
        out += piece
    }
    return out
}

/// What a call printed, or a command you ran, in its block. Where its Mac cut it for the page to
/// its start and end (`Item.clipped`), the whole is read from there, as the Mac's conversation
/// reads it (ThreadRows.tsx `ToolOutputBlock`): at once for a call you opened (`auto`), and on a
/// tap for a command you ran, which shows without being opened. What it has shows until the
/// whole comes.
private struct OutputView: View {
    let item: Item
    let output: String
    var auto = true
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.pressedOutput) private var pressed
    @State private var whole: Whole?

    enum Whole {
        case reading
        case failed(String)
        case read(FullOutput)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if case .read(let full) = whole {
                Block(pieces: full.pieces, text: full.output, failed: item.failed)
            } else {
                Block(text: output, failed: item.failed)
            }
            if let clipped = item.clipped { status(clipped) }
        }
        .task(id: item.clipped) {
            if auto, let clipped = item.clipped, whole == nil { await read(clipped) }
        }
        .onChange(of: pressed == item.id, initial: true) { _, now in
            if now, !auto, let clipped = item.clipped, whole == nil { Task { await read(clipped) } }
        }
    }

    @ViewBuilder
    private func status(_ clipped: Clipped) -> some View {
        Group {
            switch whole {
            case nil:
                if !auto {
                    Button("Show the whole output") { Task { await read(clipped) } }
                        .font(.caption.weight(.medium))
                        .buttonStyle(.borderless)
                        .accessibilityHint("Its Mac cut it to its start and end here")
                }
            case .reading:
                Text("Reading the whole output…").foregroundStyle(.secondary)
            case .failed(let why):
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text("Couldn’t read the whole output. \(why)").foregroundStyle(.red)
                    Button("Try again") { Task { await read(clipped) } }
                        .font(.caption.weight(.medium))
                        .buttonStyle(.borderless)
                }
            case .read(let full):
                Text(full.note).foregroundStyle(.secondary)
            }
        }
        .font(.caption)
    }

    private func read(_ clipped: Clipped) async {
        guard let key else { return }
        whole = .reading
        do {
            let full = try await store.fullOutput(key, clipped)
            whole = .read(full)
        } catch {
            whole = .failed(words(error))
        }
    }
}

/// What the phone keeps of a session's conversation: what a swipe slides in beside the session
/// shown.
struct Kept: Sendable {
    var items: [Item] = []
    var hasOlder = false
    /// What it waits on you for, read with it.
    var pending: Pending?
    /// How a message gets there, as its Mac said then.
    var way: Way?
    /// The repo it's about.
    var repo: RepoHere?
}

/// What a session's reply box says before you write: why it can't take a reply, what one does to
/// the call it waits on, else how a message gets there (`otherwise`).
private func replyWords(why: String?, pending: Pending?, account: String?, otherwise: () -> String) -> String {
    if let why { return why }
    if pending?.cannot != nil { return "It waits on you where it runs: send once that's answered" }
    // Questions are declined, as the Mac's box says it; a call is denied; another session's
    // message held for you to resume it with is dropped, and what you write goes in its place
    // (the Mac's wakeask.rs `answer`, `saying`).
    if let pending, let account {
        if pending.wake != nil { return "Drop it and write to \(account) yourself" }
        return pending.questions.isEmpty ? "Deny it and tell \(account) what to do instead" : "Decline it and write to \(account) instead"
    }
    return otherwise()
}

/// The session's side conversations being opened, with a question to ask as they do.
struct SideAsk: Identifiable {
    let id = UUID()
    var question: String?
    /// The one that answered, to show as they open.
    var reading: String?
    /// When a message from one that didn't say which came, to show the one it came from as they
    /// open (the core's `side_for_message`).
    var sentAt: Int64?

    /// What `/side` or `/btw` at the start of what's written asks, its lines kept: empty for the
    /// command alone, which shows the side conversations; nil when it isn't one.
    static func question(in text: String) -> String? {
        for name in ["/side", "/btw"] where text == name || text.hasPrefix(name + " ") || text.hasPrefix(name + "\n") {
            return String(text.dropFirst(name.count)).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return nil
    }
}

/// What a session's screen opens with when a swipe slid it in: what the swipe drew of it.
struct Opening {
    let kept: Kept
    /// How the page gone on from went.
    let outcome: Outcome?
}

/// A session beside the one shown, as a swipe brings it in: what the phone keeps of its
/// conversation, at its newest, and its reply box as its own screen first draws it. Drawn as that
/// screen draws them, so the screen takes its place without a change.
struct SessionGlance: View {
    let key: String
    let kept: Kept
    /// How the page gone on from went, as this one's screen will say it.
    let outcome: Outcome?
    /// The page a swipe goes on from to this one, and whether going on takes it out of what waits
    /// on you (marked done or archived) or sends it round after the rest (marked seen, it stays
    /// there until its Mac's feed has it seen): nil going back to one.
    var from: (key: String, leaves: Bool)?
    @Environment(Store.self) private var store
    @AppStorage("project") private var project = ""
    @ScaledMetric(relativeTo: .body) private var sendSize: CGFloat = 32
    /// More than a screen of the conversation's end: what's above it is off the top.
    private let shown = 40
    /// Its rows as the core lays them out, as its screen has them.
    @State private var laid = RowsMemo()

    private var row: SessionRow? { store.row(key) }
    private var why: String? { store.cannotReach(row) }
    /// Its Mac is connected, as the page's snooze buttons wait for.
    private var online: Bool {
        guard let row else { return false }
        return store.devices.contains { $0.key == row.device && $0.online }
    }
    private var rules: ReplyRules {
        ReplyRules(row: row, way: kept.way, choices: row.flatMap { store.choices[$0.device] }, resumePlace: nil, wakes: kept.pending?.wake != nil)
    }
    /// What waits on you after it, as its screen will have it once the swipe has gone on.
    private var after: [Waiting] { waitingAfter(key, from: from, store: store, project: project) }
    /// Where going on from it goes, as its screen will have it: gone on to, it's part of what
    /// you're going through.
    private var onward: Onward? { Onward.of(after, goingThrough: from != nil || store.goingThrough(key, project: project)) }

    var body: some View {
        glance.environment(\.imageMac, row?.device)
            .environment(\.repoHere, kept.repo)
            .environment(\.conversationKey, key)
    }

    @ViewBuilder
    private var glance: some View {
        // The call the card below shows has no line, as on its screen (`cardLine`).
        let cardLine = kept.pending.flatMap { p in kept.items.last.flatMap { cardShows(last: $0, pending: p) ? $0.id : nil } }
        let entries = laid.rows(kept.items, status: row?.status ?? .idle, inCard: cardLine, onTheWay: (store.outgoing[key] ?? []).contains(where: \.beginsTurn))
        // Its newest at the foot, what doesn't fit going off the top: laid over a screen's worth of
        // nothing, so it's a screen high however long the conversation is (a frame that fills the
        // screen grows to fit what's in it, and pushed the screen beside it down).
        Color.clear.overlay(alignment: .bottom) {
            VStack(alignment: .leading, spacing: 14) {
                if !kept.items.isEmpty && !kept.hasOlder && entries.count <= shown {
                    if let origin = row?.origin {
                        let listed = origin.title != nil
                        Text(origin.words)
                            .font(.caption)
                            .foregroundStyle(listed ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.tertiary))
                            .frame(maxWidth: .infinity)
                    }
                }
                // Its turns folded, as its screen first draws them.
                ConversationRows(shown: Array(entries.suffix(shown)), open: .constant([])) { item in
                    ItemView(item: item, putBack: why == nil && item.kind == .you ? { _ in } : nil)
                }
                ForEach((store.outgoing[key] ?? []).filter { !$0.read }) { o in
                    OutgoingView(outgoing: o, held: o.held(in: row), working: row?.status == .working) {}
                }
                if kept.items.isEmpty {
                    ProgressView().frame(maxWidth: .infinity).padding(.top, 40)
                }
                // The session's screen ends its conversation with a mark to scroll to.
                Color.clear.frame(height: 1)
            }
            .padding(.horizontal)
            .padding(.vertical, 12)
            .fixedSize(horizontal: false, vertical: true)
        }
        .clipped()
        // Its top fades out, as the conversation does going up under the bar.
        .mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 24)
                Color.black
            }
        }
        .safeAreaInset(edge: .bottom) { Apart { reply } }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// The reply box and what's over it, as the session's screen first draws them, from what was
    /// read with its conversation.
    private var reply: some View {
        // Read once, as in the page's `sessionMenu`.
        let row = self.row
        let canAct = why == nil
        let pending = kept.pending
        // As on the page itself (`SessionView.prompt`).
        let prompt = pending?.schedule == nil ? pending : nil
        let draft = store.drafts[key] ?? ""
        let attached = store.attached[key] ?? []
        let words = !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        // As the screen's `canSend`: attachments alone are a reply once each is kept on its Mac.
        let ready = canAct && pending?.cannot == nil && (words || (!attached.isEmpty && prompt == nil)) && !attached.contains(where: \.underWay)
        let open = !draft.isEmpty || !attached.isEmpty
        let boxless = row?.goesOnAs != nil || row?.hostApp != nil
        let replied = store.messageOnTheWay(key)
        let goesOn = onward.flatMap { next in
            boxless || !open ? GoOn<SwipeOn>(next: next, left: after.count, going: Going.of(SwipeOn.swipe(row: row), row: row, pending: pending, acted: replied), offers: SwipeOn.offers(row: row, pending: pending, acted: replied)) { _ in } : nil
        }
        return VStack(spacing: 8) {
            if let pending {
                if pending.questions.isEmpty || pending.cannot != nil {
                    // Its link to open as the page has it: opened or not.
                    ApprovalCard(pending: pending, hosted: row?.hosted == true, answerWhere: row?.answerWhere, canAct: canAct, why: why, answering: nil, held: pending.held, discardHeld: { _ in }, linkOpened: pending.link.map { store.linkOpened(key, $0) } ?? false, openLink: { _ in }, acceptAll: row?.acceptsAll == true ? nil : {}) { _ in }
                } else {
                    QuestionsCard(key: key, pending: pending, canAct: canAct, why: why, answering: nil, open: .constant(false), held: pending.held, usingHeld: nil, useHeld: nil, discardHeld: { _ in }) { _ in } decline: {}
                }
            }
            if let asked = row?.inputAsked {
                SessionNote(words: asked, symbol: "keyboard", tint: .orange, code: true)
            }
            if row?.acceptsAll == true, !(canAct && open) { SessionNote(words: AcceptAll.on, symbol: "bolt.fill", tint: .red) }
            if let waits = row?.helperWaits {
                SessionNote(words: waits, symbol: "terminal", tint: .orange)
            }
            if let limit = row?.limit {
                LimitLine(note: limit, suggested: row?.suggestedSnooze, carryOn: canAct && prompt == nil && !boxless ? {} : nil, snoozes: online, now: .now) { _ in }
            }
            if let limit = row?.accountLimit {
                AccountLimitLine(note: limit, snoozes: online, now: .now) { _ in }
            }
            if let error = row?.apiError {
                ApiErrorLine(note: error, tryAgain: canAct && prompt == nil && !boxless ? {} : nil)
            }
            if let out = row?.signedOut {
                SessionNote(words: out, symbol: "person.crop.circle.badge.exclamationmark", tint: .orange)
            }
            if let cut = row?.cutOff {
                CutOffLine(words: cut, carryOn: row?.carriesOn == true && canAct && prompt == nil && !boxless ? {} : nil)
            }
            FilterNotes(row: row)
            ForEach(AheadNote.notes(row), id: \.kind) { raised in
                if let by = raised.by {
                    if !store.commentHidden(key, raised) {
                        RaisedCard(raised: raised, by: by, whole: .constant(false), open: { _ in }) {}
                    }
                } else {
                    AheadNote(raised: raised)
                }
            }
            if row?.aside == true {
                SessionNote(words: SessionNote.aside, symbol: "bubble.left.and.bubble.right", tint: .blue)
            }
            if let finished = row?.finished {
                SessionNote(words: finished.says, symbol: finished.sure ? "checkmark.seal.fill" : "checkmark.seal", tint: finished.sure ? .green : .secondary)
            }
            if let seen = row?.agentSeen {
                SessionNote(words: seen, symbol: "eye", tint: .secondary)
            }
            if let after = row?.doneAfter {
                DoneAfterLine(note: after, cancel: canAct ? {} : nil)
            }
            if let commands = row?.background {
                BackgroundLine(background: commands) {}
            }
            OutcomeLines(outcomes: .constant(outcome.map { [$0] } ?? []), fading: false)
            if boxless, let goesOn {
                GoOnBar(on: goesOn)
            }
            if let suggested = row?.suggestedSnooze, suggested.why == .reply, Date.now.ms < suggested.offeredTill, !boxless {
                SnoozeSuggestionLine(suggested: suggested) {}
            }
            // Its bot's asks over its box, as the page draws them, so nothing moves as it takes over.
            if let bot = row?.bot, bot.current, !boxless, let over = store.sessionBotAsk(key, bot: bot.id) {
                BotAskTray(over: over) { _, _ in }
                    .allowsHitTesting(false)
            }
            if let suggestions = row?.suggestions, !boxless {
                SuggestedRepliesView(suggestions: suggestions, blocked: canAct && pending?.cannot == nil ? nil : why ?? "It waits on you where it runs: answer that there first") { _ in } edit: { _ in } dismiss: {}
            }
            // Folded unless something's written or attached, and buttons as the screen's are,
            // dimmed as theirs are while there's nothing to send.
            if let copy = row?.goesOnAs {
                MovedNote(copy: copy, open: nil)
            } else if let app = row?.hostApp {
                HostAppNote(app: app)
            } else {
                ReplyBox(open: open, size: sendSize, attach: canAct && prompt == nil ? { _ in } : nil) {
                    if canAct && prompt == nil && !attached.isEmpty {
                        AttachedRow(attachments: attached) { _ in }
                    }
                } field: {
                    let placeholder = replyWords(why: why, pending: prompt, account: row?.account) {
                        let words = store.replyPlaceholder(key, way: kept.way, resumePlace: rules.resuming ? rules.resumeAt?.id : nil, behind: rules.resuming && rules.resumeAt?.behind == true)
                        return open ? words.full : words.short
                    }
                    Text(draft.isEmpty ? placeholder : draft)
                        .foregroundStyle(draft.isEmpty ? .tertiary : .primary)
                        .lineLimit(draft.isEmpty ? 2 : 6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } tools: {
                    if canAct && (rules.resuming || rules.showsModel) {
                        ModelMenu(rules: rules, resumePlace: .constant(nil), resumeModel: .constant(nil), resumeEffort: .constant(nil), resumeMode: .constant(nil), switching: false, height: sendSize, acceptsAll: row?.acceptsAll == true) { _ in }
                    }
                    if canAct && row?.steerable == true && prompt == nil {
                        Button {} label: { SendNowMark(size: sendSize) }
                            .buttonStyle(.plain)
                            .disabled(!ready)
                    }
                } action: {
                    if let goesOn { GoOnCaret(on: goesOn, size: sendSize) }
                    if canAct && row?.stoppable == true && !words && attached.isEmpty {
                        Button {} label: { StopMark(stopping: false, size: sendSize) }
                            .buttonStyle(.plain)
                    } else {
                        Button {} label: { SendMark(ready: ready, size: sendSize) }
                            .buttonStyle(.plain)
                            .disabled(!ready)
                    }
                }
                if let goesOn { GoOnLine(on: goesOn) }
            }
        }
        .padding(.horizontal)
        .modifier(UnderBox(line: goesOn != nil && !boxless))
    }
}

/// Between the reply box's buttons and its edge.
let replyInset: CGFloat = 6

/// The reply box, a control in glass as Codex's phone app draws its own, at the foot of the
/// conversation, which goes under it at a hard edge rather than reading through it, and the quick
/// search's, which starts a session (StartBox.swift). While you
/// aren't writing it's folded to a line: the + that attaches, who a message goes to, and send, or stop while a
/// turn runs. Open, its field has the box's width to itself, over a row of its buttons: the + on
/// the left; the model, send now and send or stop on the right. The session's screen and a glance
/// of it both draw it, so a session slid in looks as its screen will.
struct ReplyBox<Above: View, Field: View, Tools: View, Action: View>: View {
    let open: Bool
    /// The send button's, which a line of the box matches.
    let size: CGFloat
    /// Picks photos or files to go with the reply; nil where none can go.
    let attach: ((AttachFrom) -> Void)?
    /// Takes one the camera took.
    let took: (Data) -> Void
    let attachDisabled: Bool
    /// Tinted with the page, where rows scroll under it that would read through its words.
    let tinted: Bool
    /// The + stays beside the field as it opens, where its tools take the row under it.
    let beside: Bool
    /// The camera is up: the box's own to say, but where something else puts it away too.
    let camera: Binding<Bool>?
    let above: Above
    let field: Field
    /// Beside the action while it's open.
    let tools: Tools
    /// Send, or stop.
    let action: Action
    /// The box's words are this much further in than its buttons, clear of its round corners.
    private let textInset: CGFloat = 10
    @State private var taking = false

    init(open: Bool, size: CGFloat, attach: ((AttachFrom) -> Void)?, took: @escaping (Data) -> Void = { _ in }, attachDisabled: Bool = false, tinted: Bool = false, beside: Bool = false, camera: Binding<Bool>? = nil, @ViewBuilder above: () -> Above, @ViewBuilder field: () -> Field, @ViewBuilder tools: () -> Tools, @ViewBuilder action: () -> Action) {
        self.open = open
        self.size = size
        self.attach = attach
        self.took = took
        self.attachDisabled = attachDisabled
        self.tinted = tinted
        self.beside = beside
        self.camera = camera
        self.above = above()
        self.field = field()
        self.tools = tools()
        self.action = action()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            above
            // The field keeps its place whichever way the box is, so it keeps the keyboard as the
            // box opens around it.
            HStack(alignment: open ? .top : .center, spacing: 8) {
                if !open || beside { plus }
                field
                    .frame(maxWidth: .infinity, minHeight: size, alignment: .leading)
                    .padding(.leading, (open && !beside) || attach == nil ? textInset : 0)
                    .padding(.trailing, open ? textInset : 0)
                if !open { action }
            }
            if open {
                HStack(alignment: .bottom, spacing: 8) {
                    if !beside {
                        plus
                        Spacer(minLength: 0)
                    }
                    tools
                    action
                }
            }
        }
        .padding(replyInset)
        .modifier(BoxGlass(tinted: tinted, radius: size / 2 + replyInset))
        .animation(.snappy(duration: 0.25), value: open)
        .camera(camera ?? $taking, took: took)
    }

    @ViewBuilder
    private var plus: some View {
        // What's picked goes with the reply, kept on its Mac as it's picked.
        if let attach {
            AttachMenu(pick: attach, camera: { (camera ?? $taking).wrappedValue = true }) {
                Image(systemName: "plus")
                    .font(.system(size: size / 2, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: size, height: size)
                    .contentShape(.circle)
            }
            .disabled(attachDisabled)
            .accessibilityLabel("Attach")
        }
    }
}

/// The glass a box is in. Over a list (`tinted`) it's tinted with the page, so the rows scrolling
/// under it don't read through its words, with a hairline round it: the tint takes its edge. That one
/// doesn't answer to touch: in the list's bar, interactive glass took the taps on what its own menus
/// drew over it, so their lowest items did nothing (the main checkout, the first account).
struct BoxGlass: ViewModifier {
    let tinted: Bool
    let radius: CGFloat

    func body(content: Content) -> some View {
        content
            .glassEffect(tinted ? .regular.tint(Color(.systemBackground).opacity(0.7)) : .regular.interactive(), in: .rect(cornerRadius: radius))
            .overlay {
                if tinted {
                    RoundedRectangle(cornerRadius: radius).strokeBorder(Color.primary.opacity(0.08)).allowsHitTesting(false)
                }
            }
    }
}

/// Send's face: the accent while there's something to send, a quiet grey while there isn't.
struct SendMark: View {
    let ready: Bool
    var sending = false
    let size: CGFloat

    var body: some View {
        ZStack {
            Circle().fill(ready ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.quaternary))
            if sending {
                ProgressView().controlSize(.small).tint(.white)
            } else {
                Image(systemName: "arrow.up")
                    .font(.system(size: size / 2, weight: .bold))
                    .foregroundStyle(ready ? AnyShapeStyle(.white) : AnyShapeStyle(.secondary))
            }
        }
        .frame(width: size, height: size)
    }
}

/// Stop's face, in send's place while a turn runs: a square on the text's color, as Codex's is.
/// A side conversation's box has it too.
struct StopMark: View {
    let stopping: Bool
    let size: CGFloat
    /// Black, or white in dark mode, as a color of its own: the glass draws the text's own color
    /// (`.primary`) faded into it, a grey that read as a button you can't press.
    private let ink = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? .white : .black })

    var body: some View {
        ZStack {
            Circle().fill(ink)
            if stopping {
                ProgressView().controlSize(.small).tint(Color(.systemBackground))
            } else {
                Image(systemName: "stop.fill")
                    .font(.system(size: size / 2.6, weight: .bold))
                    .foregroundStyle(Color(.systemBackground))
            }
        }
        .frame(width: size, height: size)
    }
}

/// Send now's face: into the turn it's taking, at once.
struct SendNowMark: View {
    let size: CGFloat

    var body: some View {
        Image(systemName: "bolt.fill")
            .font(.system(size: size / 2.4, weight: .semibold))
            .foregroundStyle(Color.accentColor)
            .frame(width: size, height: size)
            .contentShape(.circle)
    }
}

/// The model a reply goes on with, in the reply box beside send: a running session's, which
/// switches where its Mac can; for one that isn't running, where it goes on, and on what.
private struct ModelMenu: View {
    let rules: ReplyRules
    @Binding var resumePlace: String?
    @Binding var resumeModel: String?
    @Binding var resumeEffort: String?
    @Binding var resumeMode: String?
    let switching: Bool
    /// The send button's, so it lines up with it.
    let height: CGFloat
    /// The mode it's in, as switched here until its Mac says: by its id.
    var modePicked: String? = nil
    /// Its Mac's Codealong allows its tool calls for you, as turned on here or there.
    var acceptsAll = false
    let switchModel: (String) -> Void
    var switchEffort: (String) -> Void = { _ in }
    var switchMode: (String) -> Void = { _ in }
    var setAcceptAll: (Bool) -> Void = { _ in }

    var body: some View {
        // Quiet, as the box's words are: not a link's accent.
        menu.tint(.secondary)
    }

    @ViewBuilder
    private var menu: some View {
        if rules.resuming, let account = rules.account {
            let takesModel = rules.resumeTakesModel && !account.models.isEmpty
            let model = rules.goesOnModel(picked: resumeModel).map { modelName(model: $0, models: account.models) } ?? "Default model"
            let efforts = rules.goesOnEfforts(picked: resumeModel)
            let effort = efforts.first { $0.id == resumeEffort }?.label
            let place = rules.resumeAt?.label ?? "a terminal"
            let mode = rules.goesOnMode(picked: resumeMode)
            let picked = mode?.asked == nil ? nil : mode?.now?.label
            Menu {
                // Each with what it is under its name, as the Mac's place chip lists them; a
                // toggle, so the one picked is checked as a picker's is, VoiceOver saying so.
                Section("Goes on in") {
                    ForEach(account.resumes, id: \.id) { p in
                        Toggle(isOn: Binding(get: { p.id == rules.resumeAt?.id }, set: { on in
                            if on { resumePlace = p.id }
                        })) {
                            Text(p.label)
                            Text(p.note)
                        }
                    }
                }
                if let mode {
                    // By the place, which it depends on: the one it goes on in is checked, picked or
                    // not, each with what it means.
                    Section("Mode") {
                        ForEach(mode.offered, id: \.id) { m in
                            Toggle(isOn: Binding(get: { m.id == mode.now?.id }, set: { on in
                                if on { resumeMode = m.id }
                            })) {
                                Text(m.label)
                                Text(m.detail)
                            }
                        }
                    }
                }
                if takesModel {
                    Section("Model") {
                        Picker("Model", selection: $resumeModel) {
                            // What it goes on with unless you pick one: in Codealong, its own.
                            Text(rules.goesOnModel(picked: nil).map { "Default (\(modelName(model: $0, models: account.models)))" } ?? "Default").tag(String?.none)
                            ForEach(account.models, id: \.id) { m in Text(m.label).tag(Optional(m.id)) }
                        }
                    }
                    if !efforts.isEmpty {
                        Section("Effort") {
                            Picker("Effort", selection: $resumeEffort) {
                                Text("Default effort").tag(String?.none)
                                ForEach(efforts, id: \.id) { e in Text(e.label).tag(Optional(e.id)) }
                            }
                        }
                    }
                }
            } label: {
                // On what, and under it where, which the box's own words say too: so the mode you
                // picked stands there in its place.
                if takesModel {
                    label(Text([model, effort].compactMap { $0 }.joined(separator: " · ")), under: Text(picked ?? "in \(place)").foregroundStyle(.tertiary))
                } else {
                    label(Text("in \(place)"))
                }
            }
            .accessibilityLabel((takesModel ? "Goes on in \(place) on \(model)\(effort.map { ", " + effortPhrase(word: $0) } ?? "")" : "Goes on in \(place)") + (picked.map { ", \($0) mode" } ?? ""))
            // Another model, or another place to go on in, can take fewer levels: one it doesn't
            // goes, as the Mac's menu drops it.
            .onChange(of: "\(resumeModel ?? "") \(rules.resumeAt?.id ?? "")") { _, _ in
                if let e = resumeEffort, !rules.goesOnEfforts(picked: resumeModel).contains(where: { $0.id == e }) { resumeEffort = nil }
                if resumeMode != nil, rules.goesOnMode(picked: resumeMode)?.asked == nil { resumeMode = nil }
            }
        } else if rules.showsModel {
            let model = rules.row?.model.map { modelName(model: $0, models: rules.account?.models ?? []) }
            let effort = rules.row?.effort
            let shown = [model, effort].compactMap { $0 }.joined(separator: " · ")
            let modes = (rules.row?.modes ?? []).filter { !$0.id.isEmpty }
            // The one picked here until its Mac's feed has it: the feed's own once it does, which
            // says whether its Mac only expects it, though the switch's answer came after it.
            let fed = rules.row?.mode
            let mode = fed.flatMap { $0.id == modePicked ? $0 : nil } ?? modes.first { $0.id == modePicked } ?? fed
            // The mode as its harness names it, in italics while its Mac only expects it, having
            // pressed Shift+Tab in its terminal (the Mac's ModeLabel.tsx).
            let modeText = mode.map { Text($0.label).italic($0.expected) }
            let words = shown.isEmpty ? (modeText ?? Text("Model")) : Text(shown)
            // On, Accept all is what it asks by, so it stands in the mode's place, in red as on
            // the Mac; the mode is in the menu.
            let under = acceptsAll ? Text("\(Image(systemName: "bolt.fill")) Accepting all").foregroundStyle(.red) : shown.isEmpty ? nil : modeText?.foregroundStyle(.tertiary)
            let spoken = "\(model.map { "Model: \($0)" } ?? "Model")\(effort.map { ", " + effortPhrase(word: $0) } ?? "")\(mode.map { ", \($0.label) mode\($0.expected ? ", as its Mac expects until your next message" : "")" } ?? "")\(acceptsAll ? ", accepting all" : "")"
            if rules.switchesModel || rules.switchesEffort || rules.switchesMode || rules.takesAcceptAll {
                // A switch of model or effort waits while the command would go in as a prompt or
                // answer what it asks (`switchWaits`); an app takes one for its next turn, and a
                // mode any time.
                let why = rules.switchWaits
                let waits = switching || why != nil
                Menu {
                    // First, so it's the nearest the button: on, it's what you'd open this to turn off.
                    if rules.takesAcceptAll {
                        Section {
                            Toggle(isOn: Binding(get: { acceptsAll }, set: { on in setAcceptAll(on) })) {
                                Label("Dangerously accept all", systemImage: "bolt.fill")
                                Text("Its Mac allows its tool calls for you. \(AcceptAll.stillAsks)")
                            }
                        }
                        .disabled(switching)
                    }
                    if rules.switchesModel {
                        Section(!switching ? why.map { "Model, \($0)" } ?? "Model" : "Model") {
                            // Which of the names it's on isn't known for sure (a reply names the
                            // model without its context size), so none is checked; the label says it.
                            ForEach(rules.account?.models ?? [], id: \.id) { m in
                                Button(m.label) { switchModel(m.id) }
                            }
                        }
                        .disabled(waits)
                    }
                    if rules.switchesEffort {
                        // The levels as the Mac's chip says them (`xhigh`), the one it's on checked.
                        Section(!switching ? why.map { "Effort, \($0)" } ?? "Effort" : "Effort") {
                            ForEach(rules.switchEfforts, id: \.id) { e in
                                Button {
                                    if e.id != effort { switchEffort(e.id) }
                                } label: {
                                    if e.id == effort { Label(e.id, systemImage: "checkmark") } else { Text(e.id) }
                                }
                            }
                        }
                        .disabled(waits)
                    }
                    if rules.switchesMode {
                        Section("Mode") {
                            ForEach(modes, id: \.id) { m in
                                Button {
                                    if m.id != mode?.id { switchMode(m.id) }
                                } label: {
                                    if m.id == mode?.id {
                                        Label(m.label, systemImage: "checkmark")
                                    } else {
                                        Text(m.label)
                                    }
                                    Text(m.detail)
                                }
                            }
                        }
                        .disabled(switching)
                    }
                } label: {
                    label(switching ? Text("Switching…") : words, under: switching ? nil : under)
                }
                .accessibilityLabel(spoken)
                .accessibilityHint(rules.switchesNextTurn ? "Switches this session's model or effort, for it alone, from its next turn" : "Switches this session's \(rules.switchesWords), for it alone")
            } else {
                label(words, under: under, menu: false)
                    .accessibilityLabel(spoken)
            }
        }
    }

    private func label(_ text: Text, under: Text? = nil, menu: Bool = true) -> some View {
        UpToWide(most: 130) {
            HStack(spacing: 3) {
                VStack(alignment: .trailing, spacing: 0) {
                    text
                    if let under {
                        under.font(.caption2.weight(.regular))
                    }
                }
                .lineLimit(1)
                if menu {
                    Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold))
                }
            }
        }
        // A size under the box's words, so it reads as a setting of the box, not something said.
        .font(.caption.weight(.medium))
        .foregroundStyle(.secondary)
        .frame(height: height)
        .fixedSize(horizontal: false, vertical: true)
        .contentShape(.rect)
    }
}

/// As tall as the scroll view in it needs, up to `most`, past which it scrolls. Worked out in the
/// layout it's drawn in, so it's never drawn at another height first, as a height measured once
/// drawn was for a frame when a swipe slid its session in. It's no taller than it's offered
/// either: with the keyboard up, an open question over the reply box was taller than the room
/// between the keyboard and the top, and went up under the navigation bar, its chevron with it.
struct UpTo: Layout {
    let most: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let needs = subviews.first?.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil)) ?? .zero
        return CGSize(width: proposal.width ?? needs.width, height: min(needs.height, most, proposal.height ?? .infinity))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// As wide as what's in it needs, up to `most`, past which its words are cut. A frame with a
/// greatest width takes all of it whenever it's offered: beside send, a short model's name took
/// the whole 130 points and squeezed the reply box's field to the left.
private struct UpToWide: Layout {
    let most: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = min(proposal.width ?? .infinity, most)
        return subviews.first?.sizeThatFits(ProposedViewSize(width: width, height: proposal.height)) ?? .zero
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// A prompt of yours opens Edit from here's sheet by its id.
extension Item: Identifiable {}
