import Foundation
import Observation
import UIKit

/// What the app shows, from the Rust core: the linked Macs and their sessions. The core calls
/// back when its snapshot changes; the store takes the new one on the main actor.
@MainActor @Observable
final class Store {
    private(set) var devices: [DeviceRow] = []
    private(set) var sessions: [SessionRow] = []
    /// Sessions open here or gone on from that `sessions` doesn't list, by key: older ones and
    /// archived ones, which only a search finds (`follow`), and ones a swipe marked done or
    /// archived, which swiping back goes to (`trail`).
    private var others: [String: SessionRow] = [:]
    /// The keys of the pages open in the list's path, the sessions among them read from the core
    /// when `sessions` doesn't have them (`follow`).
    @ObservationIgnored private var followed: [String] = []
    /// Every PR the Macs list, once each.
    private(set) var prs: [PrRow] = []
    /// The PRs waiting on your review, in every project, in the order what waits on you goes
    /// through them (`reviewsWaiting`): read once as the PRs change, not each time the queue is.
    private var reviews: [PrRow] = []
    /// The todos that are due, where a Mac's queue has them.
    private(set) var due: [DueRow] = []
    /// The order Queue goes by: a Mac's Settings › Queue.
    private var queueOrder = QueueOrder(kinds: [], newestFirst: false)
    /// What was last read of each PR's page, by its key: a page opens with it, and one a swipe
    /// slides in is drawn from it.
    private(set) var prDetails: [String: PrDetail] = [:]
    @ObservationIgnored private var prReadAt: [String: Date] = [:]
    /// How many reads of each PR's page have been asked for: the latest is the one kept.
    @ObservationIgnored private var prReads: [String: Int] = [:]
    private(set) var projects: [String] = []
    private(set) var todoProjectVersion: UInt64 = 0
    /// The projects of the PRs page's PRs, for its pills.
    private(set) var prProjects: [String] = []
    /// The GitHub accounts the Macs are signed in as, and which of them the PRs page counts as yours.
    private(set) var github: [GithubAccount] = []
    private(set) var problem: String?
    /// Goes up with every change the core reports, rows or not: a reply being written comes this way.
    private(set) var tick = 0
    private(set) var linking = false
    var linkError: String?
    /// A link code the app was opened with (a QR code the camera read), waiting for you to say yes.
    var offeredLink: String?
    /// A session just started here, to open as soon as its Mac lists it.
    var openWhenListed: String?
    /// `/side` and a question, typed into the box of the session a test opens (`SIDE=… scripts/run.sh`).
    var sideWhenOpen: String?
    /// What to press there, for a test (`PRESS=… scripts/run.sh`).
    var pressWhenOpen: String?
    /// Something to tell you once: what's next after a start that needs you at the Mac, say.
    var notice: String?
    /// How the session you just moved on from went ("Sent to …"), for the next one to say.
    var outcome: Outcome?
    /// How what a swipe did to the sessions it went on from went, once their Macs answered, oldest
    /// first: the session shown then says them all, in place of `outcome` (`doneLater`,
    /// `archiveLater`). Several can come in during one slide, and none is lost.
    var lateOutcomes: [Outcome] = []
    /// Sessions you replied to or answered here, with the time of the status each had then: one is
    /// left out of what's next until it waits on you anew, since the Mac's feed takes a moment to
    /// show an answer.
    private var handled: [String: Int64] = [:] {
        // Dealt with here, or back again, it's so on the lock screen before its Mac says anything.
        didSet { if handled != oldValue { showStatus() } }
    }
    /// Where the page shown stood the last time it waited on you (queue.ts `QueueView.was`):
    /// answered, it can stop waiting before you go on from it, and what's next goes on from where
    /// it stood rather than from the top (the core's `leftAfter`). Only the page shown's, as the
    /// Mac keeps only the shown session's: one opened from the list that waited once, and doesn't
    /// now, goes from the top.
    @ObservationIgnored private var was: QueuePlace?
    /// The page gone on from to the end of what waits (`EndView`), as it was then, which the end
    /// doesn't offer straight back: marked seen, it waits until its Mac has that, and skipped, it
    /// would come round at once. It's offered again once it changes, once it's left what waits and
    /// come back (a snooze that ends), or when what going on did to it didn't go (`comeRound`).
    private var endedFrom: (key: String, stamp: Int64)?
    /// The sessions and PRs you went on from to the one shown, by their keys in the list's path,
    /// the latest last: swiping back goes to them in turn. Back at the list it starts again.
    private(set) var trail: [String] = []
    /// The pages opened from Queue's list, and gone on or back to, since you were last at the list
    /// (`cameByQueue`).
    private var queueOpened: Set<String> = []
    /// When each step of the trail had begun to wait as you went on from it, and when that was, in
    /// its order: the most recent first, those come round after everything else (the core's
    /// `leftAfter`). A step each, as a page can be on the trail twice and going back takes off only
    /// the later; nil for one that wasn't listed.
    @ObservationIgnored private var passed: [QueuePassed?] = []
    /// What you've written to each session and not sent, by key: kept as you go from one to
    /// another, and where a message that didn't go comes back. A PR's review is here too, under
    /// its key after `PrView.prefix`.
    var drafts: [String: String] = [:]
    /// Your picks and words so far for each bot's asks, by the bot's key and the ask's (`AskCard`):
    /// kept as you go between its page and its session's, and as earlier pages read in, until
    /// it's answered.
    var askDrafts: [String: AskDraft] = [:]
    /// The asks whose answers are on their way, by the same keys: every card of one holds still.
    var askSending: Set<String> = []
    /// The asks the feed last listed open, by the same keys: a draft goes once its ask leaves
    /// them, not while the feed has yet to list one a conversation read first.
    @ObservationIgnored private var asksOpen: Set<String> = []
    /// Why the last answer to an ask, or its dismissal, didn't go, by the same keys: said on its
    /// card, and on its line while it's folded or another shows, until it's tried again.
    var askFailed: [String: String] = [:]
    /// Which of a bot's open asks shows over a box and whether they're folded, by the bot's key: the
    /// same over its session's box as on its own page, as the Mac's windows share it (`BotAskUi`),
    /// until none of its asks is open.
    private(set) var askTrays: [String: AskTray] = [:]
    /// What you've done with what PRs ask you (`asking`), by the PR's key.
    private(set) var prAsks: [String: PrAskState] = [:]
    /// Asks answered or dismissed here, by the keys their drafts go by: they leave the box at once,
    /// the next taking their place, as the Mac's tray goes on to it, before the feed brings the bot
    /// without them.
    private(set) var asksClosed: Set<String> = []
    /// What's attached to each session's reply and not sent, by key, kept as its draft is.
    var attached: [String: [Attachment]] = [:]
    /// Why something attached to a box couldn't go with it, by the box's key, for its page to say once:
    /// whichever page shows the box by then.
    var unattached: [String: String] = [:]
    /// Your picks and words so far for the questions each session waits on you to answer, by key,
    /// for the call they're for: there again as you go to another session and back, until the call
    /// is answered, as the Mac keeps them (drafts.ts `AnswersDraft`). Kept while the app runs, as
    /// what you write in a box is.
    @ObservationIgnored private var answers: [String: KeptAnswers] = [:]
    /// The images Macs keep for prompts, as read from them.
    @ObservationIgnored let images = ImageCache()
    /// The files sessions handed you, as read from their Macs.
    @ObservationIgnored let sentFiles = SentFiles()
    /// Messages on their way to each session, by key, oldest first: shown in its conversation at
    /// once, as the Mac's windows show theirs (ahead.ts), until its record has them.
    private(set) var outgoing: [String: [Outgoing]] = [:]
    /// The session a swipe just slid in, and what the swipe showed of it: its screen opens with
    /// that, so nothing changes as it takes the swipe's place. A PR's page opens with what was
    /// last read of it (`prDetails`).
    @ObservationIgnored var slidIn: (key: String, opening: Opening)?
    /// What each Mac can start, by device, as it last said: a session's screen has its account's
    /// models and places from its first frame.
    private(set) var choices: [String: StartChoices] = [:]
    /// What came of a session's last message where that needs saying, for its screen to say once:
    /// why it didn't go, or that its bot took it elsewhere.
    var sendNotes: [String: SendNote] = [:]
    /// The stop at its usage limit (`LimitNote.at`) each session was told to carry on from here:
    /// Carry on stays pressed for it until its Mac says the limit is past, which can come after
    /// the message shows in the conversation, whether or not its page stayed open meanwhile.
    var carriedOn: [String: Int64] = [:]
    /// The session shown now, if one is, or a PR's page (its key after `PrView.prefix`): a message
    /// that fails elsewhere is said in an alert.
    var showing: String? {
        didSet {
            if showing != oldValue { came = showing == nil ? nil : Int64(Date.now.timeIntervalSince1970 * 1000) }
            keepPlace()
        }
    }
    /// When the page shown came up: what's moved to the top of what waits on you after that goes
    /// next, though it's ahead of where you are (the core's `leftAfter`). This phone's clock, and
    /// a move's time is its Mac's: a few seconds apart at worst, and it comes round after the rest.
    @ObservationIgnored private var came: Int64?
    /// Messages a session's harness held, taken out from here: gone from the conversation at once,
    /// until its Mac no longer lists them, and `going` while it's at it.
    private(set) var removals: [String: [Removal]] = [:]
    /// The answer each session's side conversations last brought up since the app opened: put
    /// away, it doesn't come back up.
    @ObservationIgnored private var broughtUp: [String: SideAnswer] = [:]
    /// The latest of each session's closed side conversations' answers brought up, by when it came,
    /// kept across launches (`side_answer_due`): a session waiting on a question it asked can't be
    /// marked seen, so its Mac goes on sending the answer.
    @ObservationIgnored private var putAway: [String: Int64] = (UserDefaults.standard.dictionary(forKey: "sideAnswersPutAway") as? [String: Int64]) ?? [:]
    private static let putAwayKey = "sideAnswersPutAway"
    /// How many sessions' put-away answers are kept: the latest, since a session not seen for a
    /// while is done with, or its answer was seen.
    private static let putAwayKept = 200
    /// The links MCP servers asked sessions to open that were opened from here (`LinkAsk`), by
    /// session and asking, the latest last, kept across launches: opening one sends you to the
    /// browser, and iOS may close the app while you sign in there, so its card offers Continue
    /// when you come back, as the Mac keeps it in storage for its notch.
    private(set) var linksOpened: [String] = UserDefaults.standard.stringArray(forKey: "linksOpened") ?? []
    private static let linksOpenedKept = 50

    /// Whether the link `link` asks `key` to open was opened from here.
    func linkOpened(_ key: String, _ link: LinkAsk) -> Bool { linksOpened.contains("\(key) \(link.asked)") }

    /// Keeps that the link `link` asks `key` to open was opened from here.
    func openedLink(_ key: String, _ link: LinkAsk) {
        let opened = "\(key) \(link.asked)"
        linksOpened = Array((linksOpened.filter { $0 != opened } + [opened]).suffix(Self.linksOpenedKept))
        UserDefaults.standard.set(linksOpened, forKey: "linksOpened")
    }

    /// The comments of agents that moved sessions to the top (`RaisedCard`) hidden here, by session
    /// and when it was moved, the latest last, kept across launches: moved again, it has another
    /// comment. The session stays at the top.
    private(set) var commentsHidden: [String] = UserDefaults.standard.stringArray(forKey: "commentsHidden") ?? []
    private static let commentsHiddenKept = 200

    /// Whether the comment of the agent that moved `key` to the top was hidden here.
    func commentHidden(_ key: String, _ raised: Raised) -> Bool { commentsHidden.contains("\(key) \(raised.at)") }

    /// Hides the comment of the agent that moved `key` to the top, or shows it again.
    func hideComment(_ key: String, _ raised: Raised, _ hidden: Bool) {
        // One a session: an earlier move's comment is gone for good, and needn't take a place.
        commentsHidden = Array((commentsHidden.filter { !$0.hasPrefix("\(key) ") } + (hidden ? ["\(key) \(raised.at)"] : [])).suffix(Self.commentsHiddenKept))
        UserDefaults.standard.set(commentsHidden, forKey: "commentsHidden")
    }

    /// Sessions whose messages are going now: one at a time each, so they arrive in order.
    @ObservationIgnored private var pumping: Set<String> = []

    @ObservationIgnored private var core: Core?
    /// The last start or stop of the core asked for: each runs once the one before it is done.
    @ObservationIgnored private var lifecycle: Task<Void, Never>?
    /// The stop waiting for the app to stay in the background (`leave`).
    @ObservationIgnored private var leaving: Task<Void, Never>?
    /// The time iOS gave the app to stay connected in the background, until it's handed back.
    @ObservationIgnored private var backgroundTime = UIBackgroundTaskIdentifier.invalid
    /// How long it stays connected in the background: within the half minute or so iOS gives.
    private static let stayConnected: Duration = .seconds(20)
    /// How long Refresh waits for a Mac to answer (`refreshBehind`), within that.
    private static let awaitAnswer: Duration = .seconds(12)
    /// The app is open in front: sounds play only then, not while it stays connected behind
    /// another app.
    @ObservationIgnored private var inFront = false
    /// The app is connected to its Macs, or connecting: from `start` until `stop`.
    @ObservationIgnored private var connected = false
    /// Your sessions on the lock screen, in the Dynamic Island and in the widgets.
    @ObservationIgnored private lazy var liveStatus = LiveStatus(.init(inFront: { [weak self] in self?.inFront == true }, read: { [weak self] in
        guard let self, let core else { return nil }
        if devices.isEmpty { return .unlinked }
        let glance = core.glance(projects: focus, handled: dealt)
        return connected && hearsAMac ? .live(glance) : .saved(glance, heard: devices.compactMap(\.lastSeen).max().map(Date.init(ms:)))
    }, picture: { [weak self] in await self?.image(mac: $0, path: $1) }))
    /// A Mac is connected and has sent its feed since: one that forgot this phone sends none.
    private var hearsAMac: Bool { devices.contains { $0.current && $0.linkedBack } }
    /// Your sessions in the phone's own search.
    @ObservationIgnored private let sessionSearch = SessionSearch()
    /// The projects the Focus on now narrows Queue to (`QueueFocus`); none for all of them.
    private(set) var focus: [String] = QueueFocus.on
    /// Something outside the app asked for Queue: the list goes to it.
    var queueAsked = false
    /// And for a todo that's due in it, by its key there.
    var dueAsked: String?
    /// A todo is being written: what's asked for from outside the app waits for it to be saved or
    /// let go, as its page would take it along.
    var writingTodo = false
    /// And asked to talk with it (`TalkView`).
    var talkAsked = false
    /// The share sheet has the connection to the Macs for now, by which time of its saying so
    /// (`lend`).
    @ObservationIgnored private var lent: UUID?
    /// Letting go of the Macs for the share sheet, until it's been told.
    @ObservationIgnored private var lending: Task<Void, Never>?
    /// A session listening through this phone, which goes on behind a locked screen: the app stays
    /// connected for as long as it does.
    @ObservationIgnored private(set) lazy var listening = Listening(store: self)
    /// Talking with a session, a bot or the queue, which goes on behind a locked screen too.
    @ObservationIgnored private(set) lazy var calling = Calling(store: self)
    /// Notifications for what asks you something, which the Macs send while the app is closed too.
    let notices = PhoneNotices()
    /// Reads and sends for the Watch app.
    @ObservationIgnored private lazy var wrist = WristDesk(store: self)
    /// The app stays connected behind a locked screen, for what goes on there.
    private var staysBehind: Bool { listening.on != nil || calling.on != nil || wrist.busy }

    /// What went on behind a locked screen is over: it's let go of as when you leave the app.
    func leaveIfBehind() {
        if !staysBehind, !inFront, connected { leave() }
    }

    var listeningCore: Core? { core }
    /// Whether session `key` can listen through this phone: its Mac's here and takes it, and brings it
    /// back where it's archived.
    func canListen(_ key: String) -> Bool {
        // A bot's session can be in a worktree the list leaves out.
        guard let row = rows([key]).first, row.listens, cannotReach(row) == nil else { return false }
        return devices.contains { $0.key == row.device && $0.takesEars }
    }
    /// Whether `key`, a session's or a bot's address, can be called from this phone: its Mac's here and
    /// takes it, and brings it back where it's archived.
    func canCall(_ key: String) -> Bool {
        let mac: String
        if let bot = bot(at: key) { mac = bot.device } else {
            guard let row = rows([key]).first, row.calls, cannotReach(row) == nil else { return false }
            mac = row.device
        }
        return devices.contains { $0.key == mac && $0.takesCalls }
    }
    /// The bot whose address `key` is (`botAddress`), if it's one's.
    func bot(at key: String) -> BotRow? { botAt(address: key).flatMap { bot($0) } }
    /// The page of who's called by `key`, as the list's path has it.
    func page(of key: String) -> String { botAt(address: key).map { BotView.prefix + $0 } ?? key }
    /// Whether a Mac is connected, by its key.
    func isHere(_ mac: String) -> Bool { devices.contains { $0.key == mac && $0.online } }
    /// Whether it's connected and lets this phone act there.
    func takesOrders(_ mac: String) -> Bool { devices.contains { $0.key == mac && $0.online && $0.remoteControl } }
    func listeningEnded() { leaveIfBehind() }

    /// Words likely to be said to session `key` that a speech model wouldn't guess: what sessions
    /// and projects are called.
    func listeningHints(_ key: String) -> [String] {
        let titles = rows([key]) + sessions.prefix(40)
        return Array(Set(projects + titles.map(\.title) + titles.compactMap(\.branch))).filter { !$0.isEmpty }.prefix(100).map(\.self)
    }
    /// Launched for a check that goes through your real sessions (`LOOK_ONLY=1 scripts/run.sh`):
    /// nothing gone on from here is marked seen or done on its Mac, so the check leaves them as they
    /// were.
    private let lookOnly = ProcessInfo.processInfo.environment["CODEALONG_LOOK_ONLY"] == "1"
    /// The sessions a check goes through, in order, in place of what waits on you
    /// (`QUEUE=<key>,<key> scripts/run.sh`): any sessions, waiting or not.
    private let testQueue = ProcessInfo.processInfo.environment["CODEALONG_QUEUE"].flatMap { $0.isEmpty ? nil : $0.split(separator: ",").map(String.init) }

    /// The app's one, which a Focus coming on reaches with no window open (`QueueFocus`).
    static let shared = Store()

    /// Makes the core, as the app starts, or as it opens where it couldn't then (before the phone
    /// was first unlocked).
    private func makeCore() {
        let dir = Self.folder
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        do {
            let key = try DeviceKey.loadOrCreate(fallback: dir)
            DeviceKey.share(key)
            core = try Core(dir: dir.path(percentEncoded: false), key: key, name: UIDevice.current.name, tablet: UIDevice.current.userInterfaceIdiom == .pad, listener: Relay { [weak self] in
                Task { @MainActor in self?.refresh() }
            })
            core?.hears(ear: EarRelay { [weak self] in self?.listening })
            core?.noticesAt(notices: notices.place)
            notices.changed = { [weak self] in
                guard let core = self?.core else { return }
                Task.detached { core.noticesChanged() }
            }
            problem = nil
        } catch {
            problem = words(error)
        }
    }

    /// Where the core keeps its links and the last feeds.
    private static let folder = URL.applicationSupportDirectory.appending(path: "Codealong", directoryHint: .isDirectory)

    init() {
        makeCore()
        wrist.open()
        listening.tidy()
        calling.tidy()
        Asked.take = { [weak self] in self?.take($0) }
        ShareKit.when(.connecting) { [weak self] in if ShareKit.isClaimed { self?.lend() } }
        ShareKit.when(.done) { [weak self] in if !ShareKit.isClaimed { self?.takeBack() } }
        Self.sayWeekStart()
        // Past midnight, this week starts a day later: a Mac before 0.54's rows say Done by it.
        NotificationCenter.default.addObserver(forName: .NSCalendarDayChanged, object: nil, queue: .main) { [weak self] _ in
            Self.sayWeekStart()
            MainActor.assumeIsolated { self?.refresh() }
        }
        refresh()
    }

    /// Tells the core where this week starts on the phone's calendar, midnight six days before
    /// today, where the Mac's Last 7 days heading starts: on a Mac before 0.54, which keeps no
    /// record of what Mark as done keeps, archived sessions since are Done, as it said Recently
    /// done.
    nonisolated private static func sayWeekStart() {
        let calendar = Calendar.current
        guard let start = calendar.date(byAdding: .day, value: -6, to: calendar.startOfDay(for: .now)) else { return }
        setWeekStart(at: start.ms)
    }

    /// A session's row, wherever it is: in the list, or open from a search that found it outside
    /// it (`follow`).
    func row(_ key: String) -> SessionRow? {
        sessions.first { $0.key == key } ?? others[key]
    }

    /// The Macs have this session, listed or not: a link to an older or archived one opens it too.
    func has(_ key: String) -> Bool {
        row(key) != nil || core?.sessions(keys: [key]).isEmpty == false
    }

    /// The rows of the sessions `keys`, in their order, listed or not: a PR lists the archived
    /// sessions that worked on it too, which the list leaves out. The Macs are asked only for
    /// the ones it doesn't have.
    func rows(_ keys: [String]) -> [SessionRow] {
        // Read again with every change the core reports, as the list's are: nothing else here
        // keeps the ones it leaves out.
        _ = tick
        let missing = keys.filter { row($0) == nil }
        let read = missing.isEmpty ? [] : core?.sessions(keys: missing) ?? []
        return keys.compactMap { key in row(key) ?? read.first { $0.key == key } }
    }

    /// The other sessions that own the PRs `row` is on, as its header names them (the core's
    /// `prOwners`): read again with every change the core reports, as an archived owner its Mac is
    /// asked for comes in later.
    func prOwners(_ row: SessionRow) -> [PrOwner] {
        _ = tick
        return core?.prOwners(session: row, prs: prs) ?? []
    }

    /// What's pulled down from a session's title says of it, as its Mac's header does (the core's
    /// `sessionDetails`): read again with every change the core reports.
    func details(_ row: SessionRow) -> SessionDetails {
        _ = tick
        let models = choices[row.device]?.accounts.first { $0.name == row.account }?.models ?? []
        return core?.sessionDetails(session: row, models: models) ?? SessionDetails(stands: "", came: [], pages: [], facts: [])
    }

    /// The open todos the session `key` is on, as its Mac `device` has them now: none from one that
    /// can't say (away, or of a build from before a phone could ask).
    func todos(of key: String, on device: String) async -> [TodoRow] {
        var answers: [String: TodoAnswer] = [:]
        try? await readTodos(devices: [device], done: false, previous: [:]) { answers[$0] = $1 }
        return todoPage(answers: answers, project: "", done: false).groups.flatMap(\.rows).filter { $0.sessions.contains(key) }
    }

    /// What `openWhenListed` opens, once it's listed: a page's key as it is, or the session a link
    /// to one names (`sessionNamed`), when one does.
    func listedKey(_ wanted: String) -> String? {
        guard wanted.hasPrefix("codealong://") else { return wanted }
        return URL(string: wanted).flatMap { sessionNamed($0, on: nil) }
    }

    /// The session a link to one names (`codealong://session/<name>`), by its key here, on `mac`
    /// (`DeviceRow.key`), whose conversation has the link; any Mac's without one. None for any
    /// other link, and when it names none or more than one (the core's `sessionNamed`).
    func sessionNamed(_ url: URL, on mac: String?) -> String? {
        core?.sessionNamed(url: url.absoluteString, on: mac)
    }

    /// The session a link to a bot (`codealong://bot/<slug>`) in the conversation of `page` names:
    /// the one that bot keeps going on that session's Mac (the core's `botNamed`).
    func botNamed(_ url: URL, from page: String) -> String? {
        core?.botNamed(url: url.absoluteString, page: page)
    }

    /// Whether a Mac is being asked for the session a link names, an archived one it keeps off
    /// its feed (the core's `sessionNamedAsked`): it's named once that Mac answers.
    func sessionNamedAsked(_ url: URL, on mac: String?) -> Bool {
        core?.sessionNamedAsked(url: url.absoluteString, on: mac) ?? false
    }

    /// Whether the last ask of a Mac for the session a link names went unanswered.
    func sessionNamedFailed(_ url: URL, on mac: String?) -> Bool {
        core?.sessionNamedFailed(url: url.absoluteString, on: mac) ?? false
    }

    /// The pages open now, by their keys in the list's path: the sessions among them that the list
    /// doesn't have (older ones, archived ones, opened from a search) are read from the core as
    /// their Macs change them, so their pages have their rows.
    func follow(_ keys: [String]) {
        followed = keys.filter { !$0.hasPrefix(PrView.prefix) && !$0.hasPrefix(BotView.prefix) && $0 != EndView.key }
        readOthers()
    }

    /// The sessions shown on pages of their bots, by page: each has its row while that's open, as a
    /// session's own page does, for what it holds, stops and left running.
    private var onBots: [String: String] = [:]

    /// The page of a bot, `page`, shows `session` of it now, or with nil has gone.
    func follow(_ session: String?, on page: String) {
        guard onBots[page] != session else { return }
        onBots[page] = session
        readOthers()
    }

    private func readOthers() {
        let listed = Set(sessions.map(\.key))
        // One a message is on its way to as well, written on its bot's page: its row says what it holds.
        let shown = Set(followed + trail.filter { !$0.hasPrefix(PrView.prefix) } + outgoing.filter { !$0.value.isEmpty }.keys + onBots.values)
        let wanted = shown.subtracting(listed)
        // The listed ones' rows come with the list; the archived sessions they name are asked for.
        let listedShown = shown.intersection(listed)
        if !listedShown.isEmpty { core?.readArchived(keys: Array(listedShown)) }
        let read = wanted.isEmpty ? [] : core?.sessions(keys: Array(wanted)) ?? []
        let now = Dictionary(read.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        if now != others { others = now }
    }

    func refresh() {
        guard let core else { return }
        let snap = core.snapshot()
        tick &+= 1
        if snap.devices != devices {
            // One no longer linked, from either side, says nothing of its sessions here again.
            for gone in devices where !snap.devices.contains(where: { $0.key == gone.key }) { NoticeKeys.forget(gone.short) }
            devices = snap.devices
        }
        let waits = snap.sessions != sessions || snap.prs != prs
        if snap.sessions != sessions { sessions = snap.sessions }
        readOthers()
        settleRemovals()
        settleReturned()
        if snap.prs != prs {
            prs = snap.prs
            reviews = reviewsWaiting()
        }
        if waits { keepPlace() }
        if snap.projects != projects {
            projects = snap.projects
            UserDefaults.standard.set(projects, forKey: ProjectQuery.key)
        }
        if snap.due != due { due = snap.due }
        if listening.on != nil { listening.stands(core.listenings()) }
        listening.settleOwed()
        if snap.queueOrder != queueOrder { queueOrder = snap.queueOrder }
        if snap.todoProjectVersion != todoProjectVersion {
            todoProjectVersion = snap.todoProjectVersion
            QueueFocus.know(core.noticeProjects())
        }
        if snap.prProjects != prProjects { prProjects = snap.prProjects }
        if snap.github != github { github = snap.github }
        // What was begun of answers to asks the feed listed open and has closed since (answered on
        // their Macs, or withdrawn) goes.
        let asks = core.openAsks()
        let open = Set(asks.map { AskDraft.key(bot: $0.bot, ask: $0.ask) })
        for key in asksOpen.subtracting(open) {
            if askDrafts[key] != nil { askDrafts[key] = nil }
            if askFailed[key] != nil { askFailed[key] = nil }
        }
        asksOpen = open
        // Those closed here are kept from the box only while the feed is behind: once it has
        // dropped one, what it says of it after is what stands.
        if !asksClosed.isSubset(of: open) { asksClosed.formIntersection(open) }
        // A bot that asks again after all its asks closed starts unfolded, at its oldest.
        let asking = Set(asks.filter { !asksClosed.contains(AskDraft.key(bot: $0.bot, ask: $0.ask)) }.map(\.bot))
        if !asking.isSuperset(of: askTrays.keys) { askTrays = askTrays.filter { asking.contains($0.key) } }
        if let ended = endedFrom, !queue(after: EndView.key, project: "").contains(where: { $0.key == ended.key }) {
            endedFrom = nil
        }
        // Asked at every change, so what came meanwhile isn't news later; behind another app with
        // none on, so a sound that wouldn't play doesn't hold back the next one.
        if let sound = core.sound(on: inFront ? Sounds.on : []) { Sounds.play(sound) }
        if inFront { notices.tidy(core) }
        showStatus()
        sessionSearch.changed { [weak self] in self?.sessions }
    }

    /// Has the lock screen, the Dynamic Island and the widgets show the sessions as they are now,
    /// or the first two nothing once that's turned off.
    func showStatus() {
        liveStatus.changed()
    }

    /// A Focus that narrows Queue came on, or went, which can be with the app closed: the lock
    /// screen and the widgets go by it at once, from what the Macs last sent.
    func focusChanged() async {
        focus = QueueFocus.on
        await liveStatus.now()
    }

    /// Queue shows every project again, till a Focus next comes on or goes.
    func showAllProjects() {
        Task { await QueueFocus.take([]) }
    }

    /// `project` is in Queue: one picked, or with none picked, any the Focus on now leaves in.
    private func inQueue(_ its: String, _ project: String, _ focused: Bool) -> Bool {
        project.isEmpty ? !focused || focus.isEmpty || focus.contains(its) : its == project
    }

    /// Something outside the app asked for it (`Asked`).
    private func take(_ asked: Asked) {
        switch asked {
        case .queue: queueAsked = true
        case .talk: (queueAsked, talkAsked) = (true, true)
        }
    }

    func start() {
        if core == nil {
            makeCore()
            refresh()
        }
        guard let core else { return }
        inFront = true
        // What came to want the lock screen's line while the app was behind couldn't start it there,
        // and you may be gone again in a moment.
        Task { await liveStatus.now() }
        listening.cameToFront()
        calling.cameToFront()
        notices.cameToFront()
        // Back before the stop it was waiting to make: it's still connected.
        leaving?.cancel()
        leaving = nil
        endBackgroundTime()
        Task { await QueueFocus.catchUp() }
        let started = connect(core)
        Task {
            if let why = await started.value { problem = why }
            // A link code handed to the app when it's launched for a test links it at once, and a
            // session's key opens it once its Mac lists it.
            if let code = ProcessInfo.processInfo.environment["CODEALONG_LINK_CODE"], !code.isEmpty {
                await link(code)
            }
            if let key = ProcessInfo.processInfo.environment["CODEALONG_OPEN"], !key.isEmpty {
                openWhenListed = key
                sideWhenOpen = ProcessInfo.processInfo.environment["CODEALONG_SIDE"].flatMap { $0.isEmpty ? nil : $0 }
                pressWhenOpen = ProcessInfo.processInfo.environment["CODEALONG_PRESS"].flatMap { $0.isEmpty ? nil : $0 }
            }
            // Improve Codealong pressed for a test (`IMPROVE=1 scripts/run.sh`), once the Macs have
            // answered and a session OPEN asked for is up, so the picture is of that screen.
            if ProcessInfo.processInfo.environment["CODEALONG_IMPROVE"] == "1" {
                try? await Task.sleep(for: .seconds(8))
                improveCodealong()
            }
        }
    }

    /// Connects to the Macs, or finds it's connected already. Why it couldn't, once it's tried.
    private func connect(_ core: Core) -> Task<String?, Never> {
        connected = true
        Self.sayWeekStart()
        // With the connection lent, it's back once that ends (`takeBack`): lent while the app
        // wasn't running too, and over if it ended while iOS had the app suspended.
        if !ShareKit.isClaimed { self.lent = nil } else if self.lent == nil { lend() }
        let lent = self.lent != nil
        return inTurn {
            if lent { return nil }
            do {
                try core.start()
                return nil
            } catch {
                return words(error)
            }
        }
    }

    /// Refresh, on the lock screen or the Watch (`RefreshGlance`): iOS runs the app behind for it.
    /// It connects, shows how things are once a Mac says, and stays connected as long as it does
    /// after you leave it, which it says it was up to.
    func refreshBehind() async {
        if core == nil {
            makeCore()
            refresh()
        }
        // Open in front, it's connected and shows how things are by itself.
        guard core != nil, !inFront else { return await liveStatus.now() }
        await liveStatus.refresh { [self] in await reachBehind() }
    }

    /// Connects while the app is behind, for the lock screen or the Watch, and stays connected as
    /// long as it does after you leave it. Whether a Mac says how things are now, within a while.
    /// Open in front, it only waits for one.
    func reachBehind() async -> Bool {
        if core == nil {
            makeCore()
            refresh()
        }
        guard let core else { return false }
        let until = ContinuousClock.now + Self.awaitAnswer
        // Whether there's more waiting to do: not once the time's up, or iOS wants it over.
        let wait = { () async -> Bool in
            guard .now < until else { return false }
            return (try? await Task.sleep(for: .milliseconds(200))) != nil
        }
        var begun = false
        while true {
            // The share sheet has the connection to the Macs, and is soon done with it.
            while ShareKit.isClaimed, !inFront { guard await wait() else { return false } }
            // Opened meanwhile, it's connecting already.
            if !inFront, !begun || !connected {
                begun = true
                // iOS may have suspended the app before it heard that the Macs were let go, or
                // while it was letting them go: what they said then isn't an answer.
                refresh()
                leaving?.cancel()
                leaving = nil
                let started = connect(core)
                // Time of its own: what's left of the last may be handed back any moment (`stop`).
                endBackgroundTime()
                leave()
                _ = await started.value
                refresh()
            }
            while connected, !hearsAMac { guard await wait() else { return false } }
            if connected { return true }
            // Let go of meanwhile, for the share sheet: again once that's done.
            guard await wait() else { return false }
        }
    }

    /// The app went to the background: it stays connected for a while, so back from another app
    /// it shows what's new at once, then stops. iOS gives it that time, and when it wants the
    /// time back sooner, it stops then.
    func leave() {
        inFront = false
        liveStatus.wentBehind()
        handToShareSheet()
        guard core != nil, connected, leaving == nil, !staysBehind else { return }
        if backgroundTime == .invalid {
            backgroundTime = UIApplication.shared.beginBackgroundTask(withName: "Stay connected") { [weak self] in
                self?.stop(timeIsUp: true)
            }
        }
        leaving = Task { [weak self] in
            try? await Task.sleep(for: Store.stayConnected)
            // Something begun since has the Macs still: what was sent from the Watch, say.
            while !Task.isCancelled, self?.staysBehind == true { try? await Task.sleep(for: .seconds(1)) }
            guard !Task.isCancelled else { return }
            self?.stop(timeIsUp: false)
        }
    }

    /// Disconnects and saves the last feeds. With `timeIsUp`, iOS wants its time back at once, so
    /// it's handed back without waiting for the stop, even one begun before, which ends when the
    /// app next runs: iOS kills an app that keeps the time past that.
    private func stop(timeIsUp: Bool) {
        defer { if timeIsUp { endBackgroundTime() } }
        guard let core, connected else { return }
        leaving?.cancel()
        leaving = nil
        connected = false
        // When it was, whenever iOS next lets the app say so.
        let (online, at) = (hearsAMac, Date.now)
        let stopped = inTurn { core.stop() }
        let left = Task { await liveStatus.leave(online: online, at: at) }
        let time = backgroundTime
        guard !timeIsUp, time != .invalid else { return }
        Task {
            await stopped.value
            await handToShareSheet().value
            await left.value
            // Told only that much later, it would wait for the app in vain.
            await lending?.value
            // Handed back meanwhile, any it has now is for another time behind.
            if backgroundTime == time { endBackgroundTime() }
        }
    }

    /// The share sheet is about to connect, as this phone: this lets go of the Macs first, hands it
    /// their links and feeds as they are now, and says so. It's back, in front or talking,
    /// or as it next is, once the share sheet says it's done, or hasn't said for a while that it's
    /// still there (`ShareKit.lease`).
    private func lend() {
        ShareKit.say(.hearing)
        let borrowed = lent != nil
        let mine = UUID()
        // Without a core there's no connection to be back on, and opening it looks again.
        if core != nil { lent = mine }
        if connected, !borrowed {
            if inFront || staysBehind, let core { _ = inTurn { core.stop() } } else { stop(timeIsUp: false) }
        }
        let stopped = lifecycle
        let lending = Task {
            await stopped?.value
            await handToShareSheet().value
            ShareKit.say(.letGo)
        }
        self.lending = lending
        Task {
            await lending.value
            try? await Task.sleep(for: ShareKit.lease)
            // Said again meanwhile, or for another share, it's that one's to end.
            if lent == mine { takeBack() }
        }
    }

    private func takeBack() {
        guard lent != nil else { return }
        lent = nil
        guard connected, let core else { return }
        _ = inTurn { try? core.start() }
    }

    /// Where you last started a session, and the project the list shows.
    var lastStart: ShareKit.Last {
        let kept = { UserDefaults.standard.string(forKey: $0) ?? "" }
        return ShareKit.Last(device: kept("start.device"), account: kept("start.account"), place: kept("start.place"), project: kept("project"))
    }

    /// Gives the share sheet what it needs to send by itself: the links and last feeds as the core
    /// has saved them, and where you last started a session.
    @discardableResult
    private func handToShareSheet() -> Task<Void, Never> {
        let (folder, last) = (Self.folder, lastStart)
        // The feeds are a few megabytes, so not on the main thread.
        return Task.detached { ShareKit.hand(from: folder, last: last) }
    }

    private func endBackgroundTime() {
        guard backgroundTime != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTime)
        backgroundTime = .invalid
    }

    /// Runs a start or a stop of the core off the main actor once the one before it is done: a
    /// stop still closing when the app comes back would close what the start opened.
    private func inTurn<T: Sendable>(_ work: @escaping @Sendable () -> T) -> Task<T, Never> {
        let before = lifecycle
        let task = Task.detached {
            await before?.value
            return work()
        }
        lifecycle = Task { _ = await task.value }
        return task
    }

    /// Links with the Mac whose code this is. Why it didn't, as this try found it (`linkError` is
    /// the last try's, which another can have changed meanwhile).
    @discardableResult
    func link(_ code: String) async -> String? {
        guard let core else { return nil }
        linking = true
        linkError = nil
        var why: String?
        do {
            _ = try await Task.detached { try core.link(code: code) }.value
        } catch {
            why = words(error)
            linkError = why
        }
        linking = false
        refresh()
        return why
    }

    func unlink(_ device: DeviceRow) {
        guard let core else { return }
        try? core.unlink(device: device.key)
        refresh()
        // A share sheet at it has the links as they were: it's to stop, and the next has these.
        Task {
            await handToShareSheet().value
            ShareKit.say(.unlinked)
        }
    }

    /// A link from outside the app: a Mac's link code (`codealong://link/<code>`), which waits for
    /// you to say yes, since any page could open one; or a session to show
    /// (`codealong://session/<key>`), for a notification or a widget to open.
    func open(_ url: URL) {
        guard url.scheme == "codealong" else { return }
        // A talk with the queue goes on, its page out of the way of what's opened.
        if url.host() != "link" { calling.showing = false }
        switch url.host() {
        case "link": offeredLink = url.absoluteString
        // A link to a session, from elsewhere: by its key here, or as a Mac writes one, which any
        // Mac's session it alone names answers to. Kept as the link, and named once the session
        // it names is listed (`listedKey`), which can be after the Macs answer.
        case "session": openWhenListed = url.absoluteString
        // What the widgets open: Queue, or a page by its key.
        case "queue": queueAsked = true
        case "page":
            guard let key = Links.pageKey(url) else { break }
            open(page: key)
        default: break
        }
    }

    /// The due todo Queue has by `key`, or by another Mac's key for it.
    func dueTodo(_ key: String) -> DueRow? { due.first { $0.key == key || $0.also.contains(key) } }

    /// Shows a page by its key: a session's, a PR's after `PrView.prefix`, or a due todo's.
    func open(page key: String) {
        if key.hasPrefix("@") || key.hasPrefix(PrView.prefix) { openWhenListed = key }
        // A todo has no page: Queue opens it over the list.
        if key.hasPrefix(DueTodoSheet.prefix) { (queueAsked, dueAsked) = (true, key) }
    }

    /// What waits on you besides `key` (a page's key in the list's path: a session's, or a PR's
    /// after `PrView.prefix`), the next first, as the Mac's windows go through it (the core's
    /// `leftAfter`, queue.ts there): by kind, in the order of its Settings › Queue (sessions that
    /// need you, PRs waiting on your review or ready to merge, Your turn), each the longest wait
    /// first, going on from where `key` stands and round to the
    /// ones before it after the rest, so the ones you went on from come round again. Ones you've
    /// dealt with stay out until they wait on you anew; a review asked for again (a new
    /// `requestedAt`) waits anew. `project` narrows it as the inbox is.
    func queue(after key: String, project: String) -> [Waiting] {
        if let fixed = testQueue {
            // Those after it in the list, as a real queue has gone past the ones before; none
            // after the end of them.
            if key == EndView.key { return [] }
            let rest = fixed.firstIndex(of: key).map { fixed[($0 + 1)...] } ?? fixed[...]
            return rest.compactMap { waiting($0) }
        }
        let all = waitingNow(project: project)
        let byKey = Dictionary(all.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        return leftAfter(places: all.map(\.place), key: key, handled: dealt, was: was, came: key == showing ? came : nil, order: queueOrder, passed: passed.compactMap { $0 }).compactMap { byKey[$0] }
    }

    /// What Queue lists, in its order: what a swipe goes along (`queue`), and the todos that are
    /// due, which have no page and open over the list.
    func queueRows(project: String) -> [(place: QueuePlace, row: QuickRow)] {
        let waiting = testQueue == nil ? waitingNow(project: project) : queue(after: "", project: project)
        let rows = waiting.map { (place: $0.place, row: $0.listed) }
        guard testQueue == nil else { return rows }
        let todos = due.filter { inQueue($0.project, project, true) }.map { (place: $0.place, row: QuickRow.todo(todo: $0)) }
        let byKey = Dictionary((rows + todos).map { ($0.place.key, $0) }, uniquingKeysWith: { first, _ in first })
        return leftAfter(places: (rows + todos).map(\.place), key: "", handled: dealt, was: nil, came: nil, order: queueOrder, passed: []).compactMap { byKey[$0] }
    }

    /// Keeps where the page shown stands while it waits on you (`was`).
    private func keepPlace() {
        guard let showing, let shown = waitingNow(project: "", focused: false).first(where: { $0.key == showing }) else { return }
        was = shown.place
    }

    /// What waits on you in `project` (empty for all, less what a Focus leaves out unless not
    /// `focused`), in no order: the sessions that need you or whose turn ended, and the PRs
    /// waiting on your review or ready to merge.
    private func waitingNow(project: String, focused: Bool = true) -> [Waiting] {
        // A helper can be listed under its session without waiting on you. A Mac from before
        // the helpers' rule calls its turns Your turn, so the queue checks unattended too.
        let rows = sessions.filter { row in
            !row.unattended && (row.section == .needsYou || row.section == .yourTurn) && inQueue(row.project, project, focused)
        }
        return rows.map(Waiting.session) + reviews.filter { inQueue($0.project, project, focused) }.map(Waiting.pr)
    }

    /// `key` (a page's key in the list's path) is part of what you're going through: it waits on
    /// you, or you came to it going on from another. Going back to it, what's before it on the
    /// trail is what will be once you're there. Going on from the last of what waits goes to the
    /// end of it (`EndView`) only then, not from a session opened from the list to read.
    func goingThrough(_ key: String, project: String) -> Bool {
        let before = trail.lastIndex(of: key).map { trail[..<$0] } ?? trail[...]
        return !before.isEmpty || queue(after: "", project: project).contains { $0.key == key }
    }

    /// You came to `key` by Queue: from its list, or going on from another. What you settle there goes
    /// on by itself, where a session opened from Sessions, a search, a link or a notification stays, as
    /// the Mac's Queue page and its Sessions do (queue.ts `promptsAdvance`). One a link opens over a
    /// session you went on to stays too, though the trail leads there (`goingThrough`): Back is that one.
    func cameByQueue(_ key: String) -> Bool { queueOpened.contains(key) }

    /// `key`, a session's page, was opened from Queue's list, or gone on or back to.
    func openedInQueue(_ key: String) { queueOpened.insert(key) }

    /// `key`, a session's page, was opened by a link or a notification, though you came to it by Queue
    /// before.
    func openedByLink(_ key: String) { queueOpened.remove(key) }

    /// Going on from `key` to the end of what waits: it's left out there as it is now, taken as
    /// you go on rather than once the end shows, so what comes to it during the slide still is.
    func goingToEnd(from key: String) {
        endedFrom = waiting(key).map { ($0.key, $0.stamp) }
    }

    /// What the end of what waits offers: what waits on you, less the page gone on from to it
    /// while it's as it was (`endedFrom`).
    func atEnd(project: String) -> [Waiting] {
        queue(after: EndView.key, project: project).filter { !($0.key == endedFrom?.key && $0.stamp == endedFrom?.stamp) }
    }

    /// How many todos are due in Queue, which going through it says at its end: the swipe doesn't
    /// come to them.
    func dueCount(project: String) -> Int {
        due.filter { inQueue($0.project, project, true) }.count
    }

    /// Queue and its end page both say how many sessions are working when nothing waits.
    func workingCount(project: String) -> UInt32 {
        _ = tick
        return core?.workingCount(projects: project.isEmpty ? focus : [project]) ?? 0
    }

    /// The PRs in Queue, waiting on your review or ready to merge, pinned or not, as the Mac's queue
    /// has them (the core's rules). Only ones its Mac can read can be opened here.
    private func reviewsWaiting() -> [PrRow] {
        (core?.prQueue() ?? []).filter { !$0.slug.isEmpty }
    }

    /// What waits on you by its key in the list's path, while it's listed.
    func waiting(_ key: String) -> Waiting? {
        if key.hasPrefix(PrView.prefix) { return pr(String(key.dropFirst(PrView.prefix.count))).map(Waiting.pr) }
        return sessions.first { $0.key == key }.map(Waiting.session)
    }

    /// You replied to or answered `key`, a session; or reviewed it, a PR (its key after
    /// `PrView.prefix`), which GitHub takes as the review asked of you.
    func dealtWith(_ key: String) {
        if let since = waiting(key)?.since { handled[key] = since }
    }

    /// You wrote to `key`, a session, which deals with it, but for one whose schedule's commands wait
    /// to be allowed: your words don't answer those, so it still waits on you. Whether they did.
    @discardableResult
    func wrote(to key: String) -> Bool {
        guard row(key)?.scheduleAsks != true else { return false }
        dealtWith(key)
        return true
    }

    /// `key` was dealt with as it waited `since` (`waiting(key)?.since` when asked): what waits on
    /// you anew meanwhile, while its Mac took its time, still waits.
    func dealtWith(_ key: String, since: Int64?) {
        guard let since else { return }
        handled[key] = max(handled[key] ?? since, since)
    }

    /// What's been dealt with here, as what's left goes by it (the core's `stillDealt`): not a session
    /// whose bot asks you something still.
    private var dealt: [String: Int64] {
        let asking = sessions.filter { row in
            guard handled[row.key] != nil, let bot = row.bot, bot.current else { return false }
            return sessionBotAsk(row.key, bot: bot.id) != nil
        }
        return asking.isEmpty ? handled : stillDealt(handled: handled, asking: asking.map(\.key))
    }

    /// `key`, dealt with here, waits on you again with nothing on its row to say so (another
    /// message its harness held came up once one was answered): it's back among what's next.
    func waitsAgain(_ key: String) {
        handled[key] = nil
    }

    /// `key`, a session dealt with here, waits on you again since: it's back in what waits, as the
    /// core's `leftAfter` has it.
    func waitsAnew(_ key: String) -> Bool { handled[key] != nil && waits(key, after: dealt[key] ?? 0) }

    /// `key`, a session, waits on you for what began after `since`: not one that went back to work then.
    func waits(_ key: String, after since: Int64) -> Bool {
        guard let row = sessions.first(where: { $0.key == key }), row.section == .needsYou || row.section == .yourTurn else { return false }
        return Waiting.session(row).since > since
    }

    func conversation(_ key: String) -> Conversation? {
        try? core?.conversation(key: key)
    }

    /// The words iOS's corrections are checked against in a session's box, or in one that's no
    /// session's (`Corrections`).
    func vocabulary(_ key: String?) async -> Vocabulary? {
        guard let core else { return nil }
        return await Task.detached(priority: .userInitiated) { core.vocabulary(key: key) }.value
    }

    /// A word you put back after it was changed as you typed, kept as typed from now on.
    func keepWord(_ word: String) {
        guard let core else { return }
        Task.detached(priority: .utility) { core.keepWord(word: word) }
    }

    /// Reads a session's conversation ahead of its being opened, in the background: the next
    /// that waits on you shows at once when you go on to it.
    func prefetch(_ key: String) {
        guard let core else { return }
        Task.detached(priority: .utility) { core.prefetch(key: key) }
    }

    /// What the phone keeps of a session's conversation, for a swipe to slide in; with `read`, read
    /// from its Mac first when it hasn't been lately. With it, what its screen shows over the reply
    /// box: what it waits on you for, and how a message gets there, both its Mac's to say.
    func kept(_ key: String, read: Bool) async -> Kept? {
        guard let core, let conv = conversation(key) else { return nil }
        let waits = row(key)?.status == .needs
        return await Task.detached(priority: .utility) {
            if read { core.prefetch(key: key) }
            let pending = waits ? try? conv.pending() : nil
            return Kept(items: conv.kept(), hasOlder: conv.hasOlder(), pending: pending, way: try? conv.way(), repo: conv.repoHere())
        }.value
    }

    /// What the phone keeps of a session's conversation, as `kept` has it, with nothing asked of its
    /// Mac: a slide to it can't wait on one that's slow to answer.
    func keptHere(_ key: String) async -> Kept? {
        guard let conv = conversation(key) else { return nil }
        return await Task.detached(priority: .userInitiated) { Kept(items: conv.kept(), hasOlder: conv.hasOlder(), repo: conv.repoHere()) }.value
    }

    /// Why a reply or an answer can't go to a session from here, or nil when it can: only a
    /// connected Mac with remote control on takes one.
    func cannotReach(_ row: SessionRow?) -> String? {
        if let why = cannotRead(row) { return why }
        guard let row, let device = devices.first(where: { $0.key == row.device }), !device.remoteControl else { return nil }
        return "Remote control is off on \(device.name)"
    }

    /// Why a session can't be read from here, or nil when it can: any connected Mac says what its
    /// sessions said.
    private func cannotRead(_ row: SessionRow?) -> String? {
        guard let row, let device = devices.first(where: { $0.key == row.device }) else { return "That session isn't on a linked Mac any more" }
        return device.online ? nil : "\(device.name) isn't connected"
    }

    /// What `row` comes to aloud (the core's `spokenTurn`) and what it waits on you for, read from
    /// its Mac now, with the row as it was both before and after: a reply goes only while it's
    /// still so (`waitsAsRead`), so the words read out have to be those of that turn. When they
    /// can't be had, `stale` says why, in a sentence. `last` is the last thing in it, by its id.
    func spoken(_ row: SessionRow) async -> (row: SessionRow, turn: SpokenTurn, pending: Pending?, last: String?, stale: String?) {
        var row = self.row(row.key) ?? row
        // One that paged you, or whose bot asked you something, with its turn still going has why to say,
        // and nothing to wait for.
        if row.pagedMidturn || row.askedMidturn { return (row, spokenTurn(row: row, pending: nil, items: [], now: Date.now.ms), nil, nil, nil) }
        var why = cannotRead(row)
        if why == nil, let conv = conversation(row.key) {
            // Once more, or twice, when it changed as it was read.
            for _ in 0..<3 {
                let asks = row.status == .needs
                guard let (items, pending) = try? await Task.detached(priority: .userInitiated, operation: { (try conv.refresh(), asks ? try conv.pending() : nil) }).value else {
                    why = "Its Mac didn't say what it said last"
                    break
                }
                if waitsAsRead(row) { return (row, spokenTurn(row: row, pending: pending, items: items, now: Date.now.ms), pending, items.last?.id, nil) }
                guard let now = self.row(row.key) else { break }
                row = now
            }
        }
        let working = why == nil && row.status == .working
        let stale = working ? "It has gone on working since." : "\(why ?? "It's changing as I read it"), so I'll leave it in your queue."
        return (row, spokenTurn(row: row, pending: nil, items: [], now: Date.now.ms), nil, nil, stale)
    }

    /// What came of a reply sent by voice, which has no conversation open to show it.
    enum Went: Equatable {
        case sent
        /// Its Mac hasn't said yet.
        case going
        /// It may have, and its Mac couldn't tell: what it says of that.
        case unsure(String)
        /// It didn't go, and why, in a sentence.
        case not(String)
    }

    /// What came of the replies sent by voice, by their ids in `outgoing`, until that's told.
    @ObservationIgnored private var fates: [String: Went] = [:]

    /// Of those, the ones a bot took in the session it keeps going now, and what its Mac says of that.
    @ObservationIgnored private var tookIt: [String: String] = [:]

    /// What `went` leaves out of the reply `id` that went: that a bot took it elsewhere. Said once.
    func tookElsewhere(_ id: String) -> String? { tookIt.removeValue(forKey: id) }

    /// `row`, as it was read out, still waits as it did: nobody has prompted it since, nothing has
    /// happened in it (a helper's report can start a turn by itself), and it wants of you what it
    /// wanted then. Marked seen elsewhere, it does.
    private func waitsAsRead(_ row: SessionRow) -> Bool {
        guard let now = self.row(row.key), now.lastPromptAt == row.lastPromptAt, now.lastActivity == row.lastActivity, now.status != .working else { return false }
        return now.status == .idle || (now.status == row.status && now.statusSince == row.statusSince)
    }

    /// Sends `row`, as it was read out, what you said, as its box sends a message: into it while it
    /// runs, and where its Mac would go on with it while it doesn't. One that has moved on, or has
    /// come to ask you to allow something, isn't told words meant for what it said before. With
    /// the reply's id while its Mac hasn't said it took it (`went`). `last` is the last thing in it
    /// as it was read out (`spoken`): its Mac is asked again just before, since what it last sent
    /// of the session can be a moment behind.
    func reply(_ row: SessionRow, _ text: String, after last: String?) async -> (Went, id: String?) {
        let kept = "So I haven't sent that, and it's still in your queue."
        let not = { (why: String) -> (Went, id: String?) in (.not("\(why) \(kept)"), nil) }
        if let why = cannotReach(self.row(row.key)) { return not("\(why).") }
        guard let conv = conversation(row.key) else { return not("That session isn't on a linked Mac any more.") }
        if self.row(row.key)?.status == .needs {
            do {
                if try await Task.detached(operation: { try conv.pending() }).value != nil { return not("It's asking you for something else now.") }
            } catch {
                return not("Its Mac didn't say what it's waiting on.")
            }
        }
        let way = await Task.detached { try? conv.way() }.value
        let offered = if let known = choices[row.device] { known } else { try? await startChoices(row.device) }
        let movedOn = (Went.not("It has moved on since I read it out, so I haven't sent that."), id: String?.none)
        do {
            guard try await Task.detached(operation: { try conv.refresh().last?.id }).value == last else { return movedOn }
        } catch {
            return not("Its Mac didn't say whether it has moved on.")
        }
        // One sent before that the conversation has now isn't on its way any more.
        shown(row.key, conv: conv)
        // Last, with nothing waited for after it.
        guard waitsAsRead(row) else { return movedOn }
        guard !Task.isCancelled else { return not("I stopped.") }
        // Behind another it would go whenever that did, to whatever the session says by then: one its
        // Mac hasn't answered for can have left the list already, as the session has it. One its Mac
        // took can be starting a turn that neither the row nor the conversation shows yet.
        guard !pumping.contains(row.key), (outgoing[row.key] ?? []).allSatisfy({ if case .sent = $0.state { !$0.beginsTurn } else { false } }) else { return not("Another message to it is still on its way.") }
        let rules = ReplyRules(row: self.row(row.key) ?? row, way: way, choices: offered, resumePlace: nil)
        let how: Outgoing.How = if rules.resuming, let place = rules.resumeAt { .resume(place: place.id, model: nil, effort: nil, mode: nil) } else { .send(now: false) }
        return await tell(row, text, how: how)
    }

    /// Sends `row` what you said, whatever it has said since: with the message's id while its Mac
    /// hasn't said it took it (`went`).
    func tell(_ row: SessionRow, _ text: String, how: Outgoing.How = .send(now: false)) async -> (Went, id: String?) {
        guard !lookOnly else { return (.sent, nil) }
        let id = UUID().uuidString
        fates[id] = .going
        post(row.key, title: row.title, text: plainMessage(said: text, shared: "", images: []), how: how, id: id)
        dealtWith(row.key, since: Waiting.session(row).since)
        return (await went(id, within: .seconds(8)), id)
    }

    /// What came of the reply `id`, waiting for its Mac to say as long as `time`.
    func went(_ id: String, within time: Duration) async -> Went {
        let until = ContinuousClock.now + time
        while fates[id] == .going, ContinuousClock.now < until, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(150)) }
        guard let fate = fates[id], fate != .going else { return .going }
        fates[id] = nil
        return fate
    }

    /// Nobody waits to hear what came of the reply `id` any more.
    func forget(_ id: String) { fates[id] = nil }

    /// Answers the questions `row` waits on, where they're still the ones read out (`pending`): a
    /// Mac started again can ask others under the same id.
    func answer(_ row: SessionRow, _ pending: Pending, _ answers: [QuestionAnswer]) async throws {
        guard let conv = conversation(row.key) else { throw CoreError.Failed(message: "That session isn't on a linked Mac any more.") }
        let now = try await Task.detached { try conv.pending() }.value
        guard let now, now.id == pending.id, now.instance == pending.instance, now.questions == pending.questions else {
            throw CoreError.Failed(message: "It's asking something else now.")
        }
        try Task.checkCancellation()
        guard !lookOnly else { return }
        let sentAt = Date.now
        _ = try await Task.detached { try conv.answerQuestions(id: pending.id, answers: answers) }.value
        if pending.keepsAnswers { answeredWith("", answers: givenAnswers(questions: pending.questions, answers: answers), key: row.key, at: sentAt) }
        dealtWith(row.key, since: Waiting.session(row).since)
    }

    func markSeen(_ key: String) {
        guard let core, !lookOnly else { return }
        Task.detached { core.markSeen(keys: [key]) }
    }

    /// Improve Codealong: a session that improves Codealong itself, as the Mac's button beside
    /// New session starts one, from the lightbulb on any screen (ImproveButton). Pressing it takes
    /// a picture of that screen and sets this; the list (QuickView) takes it up: goes onto
    /// Codealong's own project and worktree on the Mac the core picks, shows the picture under
    /// its input, asks what to change, and clears this when the session starts or you cancel.
    var improving: Improving?

    struct Improving: Identifiable {
        let id = UUID()
        let target: ImproveTarget
        /// The picture of the screen, shown under the input until it's taken off.
        var thumb: UIImage?
        /// How the prompt refers to it once its Mac has it; nil while it's on its way or taken off.
        var shot: ImproveShot?
        var keeping = false
        var problem: String?
    }

    /// Where a session that improves Codealong itself starts: this app's own source on one of the
    /// Macs, else the Mac app's, a connected Mac first (the core's rule). Nil when no Mac has one.
    func improveTarget() -> ImproveTarget? {
        _ = tick
        return core?.improveTarget()
    }

    /// The lightbulb pressed: a picture of the screen as it is, first, before anything changes,
    /// then on its way to the target's Mac for the prompt. With no Mac marking Codealong's source
    /// (none has it, or they run a Codealong from before the mark), it says so and changes nothing.
    func improveCodealong() {
        guard let target = improveTarget() else {
            notice = "No Mac lists the source of Codealong for iPhone. Clone github.com/codealong/codealong-ios into a folder Codealong searches on a Mac, in a project there."
            return
        }
        let picture = Store.screenshot()
        let begun = Improving(target: target, thumb: picture?.image, shot: nil, keeping: picture != nil)
        improving = begun
        guard let picture else { return }
        Task {
            do {
                let reference = try await keepScreenshot(picture.data, on: target.device)
                // Taken off meanwhile, or pressed again, or cancelled: the picture stays out.
                guard improving?.id == begun.id, improving?.thumb != nil else { return }
                improving?.shot = ImproveShot(name: "iPhone screen", reference: reference)
                improving?.keeping = false
            } catch {
                guard improving?.id == begun.id else { return }
                improving?.thumb = nil
                improving?.keeping = false
                improving?.problem = "The picture couldn’t be kept on the Mac: \(words(error))"
            }
        }
    }

    /// `shot`, the picture of the screen kept on the Mac improving began with, kept on `device` as
    /// well, for a prompt to a session there: a Mac reads only the images it keeps.
    func keepImproveShot(_ shot: ImproveShot, picture: UIImage?, on device: String) async throws -> ImproveShot {
        guard let data = picture?.pngData() else { throw CoreError.Failed(message: "The picture of the screen is gone.") }
        return ImproveShot(name: shot.name, reference: try await keepScreenshot(data, on: device))
    }

    /// Keeps a picture of this phone's screen on `device` for the prompt of a session that
    /// improves Codealong, answering how the prompt refers to it.
    private func keepScreenshot(_ data: Data, on device: String) async throws -> String {
        let core = try running()
        guard let prepared = ImagePrep.jpeg(data) else { throw CoreError.Failed(message: "The screen couldn't be pictured.") }
        let bytes = prepared.data
        return try await Task.detached { try core.keepImage(device: device, name: "iphone-screen.jpg", bytes: bytes) }.value
    }

    /// The screen as it's drawn now, as PNG bytes and an image, or nil with no window to draw.
    private static func screenshot() -> (data: Data, image: UIImage)? {
        guard let window = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).flatMap(\.windows).first(where: \.isKeyWindow) else { return nil }
        let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: false)
        }
        guard let data = image.pngData() else { return nil }
        return (data, image)
    }

    /// The session or PR you went on from to `key`, the latest the Macs still have: where swiping
    /// back goes. One that going on marked done or archived has left the list, and is gone back
    /// to all the same.
    func previous(of key: String) -> Waiting? {
        for k in trail.reversed() where k != key {
            if let w = waiting(k) ?? others[k].map(Waiting.session) { return w }
        }
        return nil
    }

    /// Going on from the page `key`, by a swipe or a pick of what waits, to another.
    func goneOn(from key: String) {
        trail.append(key)
        passed.append(waiting(key).map { QueuePassed(key: key, since: $0.since, at: Int64(Date.now.timeIntervalSince1970 * 1000)) })
    }

    /// Back at the list, which swiping starts again from.
    func backAtList() {
        queueOpened.removeAll()
        trail.removeAll()
        passed.removeAll()
    }

    /// Back to the session you went on from: it and what was gone on to from it come off the trail.
    func back(to key: String) {
        guard let i = trail.lastIndex(of: key) else { return }
        trail.removeSubrange(i...)
        passed.removeSubrange(i...)
    }

    /// A PR by its key (`owner/name#number`), or any its Macs name it by, in any case
    /// (`PrRow.knownAs`): a session's worktree can name it as its repo was called before a rename,
    /// or spell the repo otherwise.
    func pr(_ key: String) -> PrRow? {
        prs.first { $0.key == key } ?? prs.first { $0.knownAs.contains(key.lowercased()) }
    }

    /// The PRs listed among the ones a session is on (`SessionRow.prs`, `rowPrs`), in their order.
    func prs(of linked: [SessionPr]) -> [PrRow] {
        linked.compactMap { pr($0.key) }
    }

    /// A PR's description, reviews, comments, changed files and your draft review of it, as its
    /// Mac's `gh` reads them; kept, so its page opens with it at once next time (`prDetails`).
    /// Reads of one PR can overlap (one ahead, its page's, one after a review): only the latest
    /// asked for is kept, so an older answer coming in last doesn't put back what it said.
    func prDetail(_ pr: PrRow) async throws -> PrDetail {
        let core = try running()
        let asked = (prReads[pr.key] ?? 0) + 1
        prReads[pr.key] = asked
        let read = try await Task.detached { try core.prDetail(device: pr.device, repo: pr.slug, number: pr.number) }.value
        if prReads[pr.key] == asked {
            prDetails[pr.key] = read
            prReadAt[pr.key] = .now
        }
        return read
    }

    /// Lets go of what was read of a PR, which a review given here has overtaken: its page opens
    /// reading it again rather than as it was.
    func forgetPrDetail(_ key: String) {
        prDetails[key] = nil
        prReadAt[key] = nil
        // A read asked for before it, answering after, isn't kept either.
        prReads[key] = (prReads[key] ?? 0) + 1
    }

    /// Reads a PR's page ahead of its being opened, unless it was read lately: the next that waits
    /// on you slides in as it is. Its page reads it again as it opens.
    func readAhead(_ pr: PrRow) async {
        if let at = prReadAt[pr.key], Date.now.timeIntervalSince(at) < 30 { return }
        _ = try? await prDetail(pr)
    }

    /// Snoozes your review of a PR a swipe went on from, without holding up the swipe: one its Mac
    /// didn't snooze comes round again, saying why.
    func snoozeLater(_ pr: PrRow, until: Date, wake: SnoozeWake? = nil) {
        Task {
            do {
                try await prSnooze(pr, until: until, wake: wake)
            } catch {
                comeRound(PrView.prefix + pr.key)
                tellLater(.problem("Your review of #\(pr.number) wasn’t snoozed: \(words(error))"))
            }
        }
    }

    /// What a PR's merge box offers you, as its Mac's `gh` reads it.
    func prMergeBox(_ pr: PrRow) async throws -> MergeBox {
        let core = try running()
        return try await Task.detached { try core.prMergeBox(device: pr.device, repo: pr.slug, number: pr.number) }.value
    }

    /// Why a bot's ask's merge isn't to be picked any more, by its PR's merge box as the bot's Mac
    /// reads it now (the core's `bot_merge_stale`): none while it's as asked. Throws when it can't
    /// be read, so what was known of it stays, as the Mac's card keeps its words then.
    func mergeStale(_ merge: BotMerge, mac: String) async throws -> String? {
        let core = try running()
        let read = try await Task.detached { try core.prMergeBox(device: mac, repo: merge.repo, number: merge.number) }.value
        return botMergeStale(merge: merge, mergeBox: read)
    }

    /// Starts signing `account` in on `device` (SignInSheet): the Mac runs its sign-in, and says
    /// the page to sign in on.
    func signIn(device: String, account: String) async throws -> SignInRun {
        let core = try running()
        return try await Task.detached { try core.signIn(device: device, account: account) }.value
    }

    /// Hands a sign-in on `device` the code its page gave you.
    func signInCode(device: String, id: String, code: String) async throws -> SignInRun {
        let core = try running()
        return try await Task.detached { try core.signInCode(device: device, id: id, code: code) }.value
    }

    /// Where a sign-in on `device` stands.
    func signInState(device: String, id: String) async throws -> SignInRun {
        let core = try running()
        return try await Task.detached { try core.signInState(device: device, id: id) }.value
    }

    /// Stops a sign-in on `device` that isn't done, whatever comes of asking.
    func signInCancel(device: String, id: String) {
        guard let core = try? running() else { return }
        Task.detached { try? core.signInCancel(device: device, id: id) }
    }

    /// Reviews a PR as you on GitHub, through its Mac. `draft` is the stamp of the draft review
    /// shown with it: the Mac refuses to submit another, or one changed since.
    func prReview(_ pr: PrRow, verdict: PrVerdict, body: String, draft: String?) async throws -> UInt64? {
        let core = try running()
        return try await Task.detached { try core.prReview(device: pr.device, repo: pr.slug, number: pr.number, verdict: verdict, body: body, draft: draft) }.value
    }

    /// What `pr` asks you as its page shows it: the bot of yours that asks, else its reviewer's
    /// questions, less those answered or put away here; none once there's nothing left of it.
    func asking(_ pr: PrRow) -> PrAsking? {
        guard var asked = pr.asked else { return nil }
        if asked.bot != nil {
            _ = tick
            guard var over = core?.prBotAsk(pr: pr) else { return nil }
            over.asks.removeAll { asksClosed.contains(AskDraft.key(bot: over.key, ask: $0.key)) }
            return over.asks.isEmpty ? nil : PrAsking(asked: asked, bot: over, card: nil, preparing: nil, reply: nil)
        }
        let state = prAsks[pr.key] ?? PrAskState()
        guard var card = asked.card else { return nil }
        let left = zip(card.questions, asked.answers).filter { !state.settled.contains(asked.settling($0.0.question)) }
        if left.isEmpty { return nil }
        (card.questions, asked.answers) = (left.map(\.0), left.map(\.1))
        asked.card = card
        if let preparing = asked.preparing, !state.seen { return PrAsking(asked: asked, bot: nil, card: nil, preparing: preparing, reply: nil) }
        let draft = askDrafts[PrAsking.draftKey(pr)] ?? AskDraft()
        let given = card.questions.map { PrGiven(question: $0.question, pick: draft.picks[$0.question]?.first, words: draft.own[$0.question] ?? "") }
        return PrAsking(asked: asked, bot: nil, card: card, preparing: nil, reply: prAskedReply(asked: asked, given: given))
    }

    /// Folds a PR's questions over its box to a line, or opens them again.
    func foldAsked(_ pr: PrRow, _ folded: Bool = true) {
        if (prAsks[pr.key]?.folded ?? false) != folded { prAsks[pr.key, default: PrAskState()].folded = folded }
    }

    /// Shows the questions as they came while a bot has them to put to you.
    func seeAsked(_ pr: PrRow) { prAsks[pr.key, default: PrAskState()].seen = true }

    /// Has `questions` that `pr` asks gone from here now, or back where answering them failed.
    func settleAsked(_ pr: PrRow, _ questions: [String], back: Bool = false) {
        let words = questions.map { pr.asked?.settling($0) ?? $0 }
        if back { prAsks[pr.key]?.settled.subtract(words) } else { prAsks[pr.key, default: PrAskState()].settled.formUnion(words) }
    }

    /// Why what `pr` asks you can't be answered, or put away, from here now, where it can't.
    func askedCannot(_ pr: PrRow) -> PrAskedCannot {
        // Read again as the core reports changes: a Mac comes and goes.
        _ = tick
        return core?.prAskedCannot(pr: pr) ?? PrAskedCannot(post: nil, dismiss: nil)
    }

    /// Something you said is on its way to `pr` with your answers in it: by Post reply or a verdict, never
    /// both.
    func answeringAsked(_ pr: PrRow) -> Bool { askSending.contains(PrAsking.sendingKey(pr)) }

    /// Holds a PR's answers as sent while `send` has them on their way, so they go once.
    func whileAnswering<T>(_ pr: PrRow, _ send: () async throws -> T) async rethrows -> T {
        let key = PrAsking.sendingKey(pr)
        askSending.insert(key)
        defer { askSending.remove(key) }
        return try await send()
    }

    /// Posts `text`, your answers to `questions` that `pr` asks you, as your comment on it.
    func answerAsked(_ pr: PrRow, questions: [String], text: String) async throws -> String {
        let core = try running()
        let but = try await Task.detached { try core.answerPr(pr: pr, questions: questions, text: text) }.value
        closeAsked(pr, questions)
        return but ?? "Answered \(questions.count == 1 ? "1 question" : "\(questions.count) questions") on #\(pr.number)."
    }

    /// Puts `questions` that `pr` asks you away, telling nobody.
    func putAskedAway(_ pr: PrRow, questions: [String]) async throws -> String {
        let core = try running()
        try await Task.detached { try core.putPrQuestionsAway(pr: pr, questions: questions) }.value
        closeAsked(pr, questions)
        return "Put away what \(pr.asked?.from?.name ?? "#\(pr.number)") asks. Nobody was told."
    }

    /// The same, once a verdict's text has answered them: nothing's said where it can't, since what you
    /// said on the PR answers them too, once GitHub is read.
    func answeredByVerdict(_ pr: PrRow, questions: [String]) {
        closeAsked(pr, questions)
        guard let core else { return }
        Task.detached { try? core.putPrQuestionsAway(pr: pr, questions: questions) }
    }

    /// `questions` are answered or put away: they're gone from here, with what was picked for them.
    private func closeAsked(_ pr: PrRow, _ questions: [String]) {
        spendAsked(pr, questions)
        settleAsked(pr, questions)
    }

    /// Lets go of a pick that `card` no longer offers, a later review having asked the same with other
    /// choices: offered again, it's not yours until you pick it.
    func dropUnoffered(_ pr: PrRow, _ card: BotAskView) {
        let key = PrAsking.draftKey(pr)
        guard var kept = askDrafts[key] else { return }
        for q in card.questions {
            if let pick = kept.picks[q.question]?.first, !q.options.contains(where: { $0.label == pick }) { kept.picks[q.question] = nil }
        }
        if kept != askDrafts[key] { askDrafts[key] = kept.isEmpty ? nil : kept }
    }

    /// Lets go of what was picked for `questions` alone: another that came meanwhile keeps its answer.
    func spendAsked(_ pr: PrRow, _ questions: [String]) {
        let key = PrAsking.draftKey(pr)
        guard var kept = askDrafts[key] else { return }
        for q in questions { (kept.picks[q], kept.own[q]) = (nil, nil) }
        askDrafts[key] = kept.isEmpty ? nil : kept
    }

    /// Does one thing a PR's merge box does, as you on GitHub, through its Mac.
    func prMerge(_ pr: PrRow, id: String, act: MergeAct) async throws -> MergeDone {
        let core = try running()
        return try await Task.detached { try core.prMerge(device: pr.device, repo: pr.slug, number: pr.number, id: id, act: act) }.value
    }

    /// Snoozes your review of a PR until `until`, or wakes it with none, on its Mac. With `wake`,
    /// until that happens (its checks finishing, activity on it), `until` at the latest.
    func prSnooze(_ pr: PrRow, until: Date?, wake: SnoozeWake? = nil) async throws {
        let core = try running()
        let ms = until.map { Int64($0.timeIntervalSince1970 * 1000) }
        try await Task.detached { try core.prSnooze(device: pr.device, repo: pr.slug, number: pr.number, until: ms, wake: wake) }.value
    }

    /// Snoozes a session until `until`, or wakes it with none, on its Mac: off Needs you and Your
    /// turn everywhere until then. With `wake`, until that happens, `until` at the latest: its
    /// account having room again (the core's `SnoozeWhy.room`), or what Auto snooze picked (its
    /// PR's checks finishing, activity on its PR, its turn ending). Snoozed, it isn't kept as dealt
    /// with, so it's back in what waits when the snooze ends though the time of its status hasn't
    /// moved (a turn that ended on its usage limit, woken once its account has room), as the
    /// Mac's queue has it.
    /// `asked`: what its Mac is asked of, where that's more than the session (a bot's, `BotRow.snoozedAs`).
    func snooze(_ key: String, as asked: [String]? = nil, until: Date?, wake: SnoozeWake? = nil) async throws {
        let core = try running()
        let ms = until.map { Int64($0.timeIntervalSince1970 * 1000) }
        try await Task.detached { try core.snooze(keys: asked ?? [key], until: ms, wake: wake) }.value
        if until != nil { handled[key] = nil }
    }

    /// What Auto snooze picks for a session now, by this phone's clock, to offer first in its
    /// Snooze menu: none on a Mac before 0.38, or for one that isn't snoozed (the core's
    /// `auto_snooze`).
    func autoSnooze(_ key: String, now: Date = .now) -> AutoSnooze? {
        core?.autoSnooze(key: key, clock: Snooze.clock(now: now))
    }

    /// What Auto snooze picks for your review of a PR now, as `autoSnooze` does for a session.
    func autoSnooze(_ pr: PrRow, now: Date = .now) -> AutoSnooze? {
        core?.autoPrSnooze(pr: pr, clock: Snooze.clock(now: now))
    }

    /// Whether a session is Quiet, or its bot: on a Mac here from before a bot was, the session alone.
    func isQuiet(_ row: SessionRow) -> Bool {
        devices.contains { $0.key == row.device && $0.online && !$0.takesLoud } ? row.quieted : row.quiet
    }

    /// Quiets a session, or makes it heard again, on its Mac: a quiet one's turns don't wait on
    /// you, and it comes to you only when it needs you.
    func quiet(_ key: String, _ on: Bool) async throws {
        let core = try running()
        try await Task.detached { try core.quiet(keys: [key], quiet: on) }.value
    }

    /// Has its Mac mark a session done once the turn it's taking finishes with nothing left for
    /// you, or calls that off. What its Mac said of it.
    @discardableResult
    func doneAfter(_ key: String, _ armed: Bool) async throws -> String {
        let core = try running()
        return try await Task.detached { try core.doneAfter(key: key, armed: armed) }.value
    }

    /// Moves a session to the top of what waits on you, or back in line, on its Mac: every queue
    /// goes to it first until you take it up.
    func raise(_ key: String, _ on: Bool) async throws {
        let core = try running()
        try await Task.detached { try core.raise(keys: [key], raised: on) }.value
    }

    /// Clears that a session's work is urgent, on its Mac.
    func clearUrgent(_ key: String) async throws {
        let core = try running()
        try await Task.detached { try core.clearUrgent(keys: [key]) }.value
    }

    /// Whether Loud can be said of a session, or of its bot, from here: its Mac's here and knows of it.
    func canBeLoud(_ row: SessionRow) -> Bool {
        row.canBeLoud && devices.contains { $0.key == row.device && $0.takesLoud }
    }

    /// Makes a session Loud, or its bot, or takes that off, on its Mac: it goes ahead of the rest each
    /// time it waits on you, there and here, until you say otherwise.
    func loud(_ key: String, _ on: Bool) async throws {
        let core = try running()
        try await Task.detached { try core.loud(keys: [key], loud: on) }.value
    }

    /// What an `@` at the start of the start box comes to: the bot it names, or could. `cursor` is where
    /// the cursor is in it, its end for nil.
    func botMention(_ text: String, cursor: Int?, project: String) -> BotMention? {
        core?.botMention(text: text, cursor: cursor.map { UInt32($0) }, project: project)
    }

    /// The bots and sessions a prompt can be sent to, `project`'s first, with `query` those it finds.
    func sendTargets(project: String, query: String) -> [Suggestion] {
        _ = tick
        return core?.sendTargets(project: project, query: query) ?? []
    }

    /// The bots a prompt is offered to at once: those of `project` you write to most.
    func offeredBots(project: String) -> [Suggestion] { core?.offeredBots(project: project) ?? [] }

    /// Whether the session `key` takes a prompt now; none once it's gone from its Mac.
    func sendsTo(_ key: String) -> Bool? { core?.sendsTo(key: key) }

    /// Hands a bot what's written, from outside its page. Its Mac can take it without being sure it
    /// got there (`uncertain`), which its message says.
    func hand(_ text: String, to bot: String) async throws -> SendOutcome {
        guard let talk = botTalk(bot) else { throw CoreError.Failed(message: "That bot isn't on a linked Mac any more.") }
        return try await Task.detached { try talk.send(text: text) }.value
    }

    /// Whether what a side conversation answered comes up now: once for each answer, however you
    /// come back to the session, and a closed one put away not again after a relaunch.
    func bringUp(_ key: String, _ answer: SideAnswer) -> Bool {
        let was = putAway[key] ?? 0
        guard let keep = sideAnswerDue(answer: answer, last: broughtUp[key], putAway: was) else { return false }
        broughtUp[key] = answer
        if keep != was {
            putAway[key] = keep
            if putAway.count > Self.putAwayKept {
                let latest = putAway.sorted { $0.value > $1.value }.prefix(Self.putAwayKept)
                putAway = Dictionary(uniqueKeysWithValues: latest.map { ($0.key, $0.value) })
            }
            UserDefaults.standard.set(putAway, forKey: Self.putAwayKey)
        }
        return true
    }

    /// What was picked and written for the questions of the call `call` a session waits on, if
    /// any was.
    func keptAnswers(_ key: String, call: String) -> KeptAnswers? {
        answers[key].flatMap { $0.call == call ? $0 : nil }
    }

    /// Keeps what's picked and written for a call's questions, or with nothing, forgets them.
    func keepAnswers(_ key: String, _ kept: KeptAnswers) {
        answers[key] = kept.isEmpty ? nil : kept
    }

    /// Forgets what was picked for a session's questions: they're answered, or declined.
    func forgetAnswers(_ key: String) {
        answers[key] = nil
    }

    /// Pins a session at the top of its Mac's pins, or unpins it.
    func pin(_ key: String, _ on: Bool) async throws {
        let core = try running()
        try await Task.detached { try core.pin(keys: [key], pinned: on) }.value
    }

    /// Puts labels on a session and takes others off, on its Mac, by name: a name its Mac's labels
    /// don't have is made one there.
    func label(_ key: String, add: [String], remove: [String]) async throws {
        let core = try running()
        try await Task.detached { try core.label(keys: [key], add: add, remove: remove) }.value
    }

    /// The labels a session's menu offers: its Mac's, checked where it wears them.
    func labelChoices(_ key: String) -> [LabelChoice] {
        core?.labelChoices(key: key) ?? []
    }

    /// Takes away the replies suggested for a session, on its Mac.
    func dismissSuggestions(_ key: String) async throws {
        let core = try running()
        try await Task.detached { try core.dismissSuggestions(key: key) }.value
    }

    /// Marks a session unread on its Mac: Your turn again, everywhere, until it's seen or prompted.
    func markUnread(_ key: String) async throws {
        let core = try running()
        try await Task.detached { try core.markUnread(keys: [key]) }.value
    }

    func archive(_ key: String) {
        guard let core else { return }
        Task.detached { try? core.archive(key: key, archived: true) }
    }

    /// Brings an archived session back on its Mac, which lists it again, here too.
    func unarchive(_ key: String) async throws {
        let core = try running()
        try await Task.detached { try core.archive(key: key, archived: false) }.value
    }

    /// A Mac's worktrees, from its feed.
    func worktrees(_ device: String) -> [Worktree] {
        core?.worktrees(device: device) ?? []
    }

    func startChoices(_ device: String) async throws -> StartChoices {
        let core = try running()
        let read = try await Task.detached { try core.startChoices(device: device) }.value
        choices[device] = read
        return read
    }

    /// The checkout a new worktree is made from for a start in a worktree on `device` (the core's
    /// rule).
    func newWorktreeFrom(_ device: String, worktree: String) -> Worktree? {
        core?.newWorktreeFrom(device: device, worktree: worktree)
    }

    /// The repo of a worktree on one Mac as another has it (the core's rule), for a start moved to
    /// that Mac; none where it hasn't got it.
    func repoOn(_ device: String, of worktree: String, from: String) -> RepoThere? {
        core?.repoOn(from: from, worktree: worktree, onto: device)
    }

    /// Where new work starts on `device` in `project` unless you pick a worktree, at a place that
    /// moves a session out of the main checkouts `isolatesIn` before it changes anything (the
    /// core's rule).
    func startWorktree(_ device: String, project: String, isolatesIn: [String]) -> Worktree? {
        _ = tick
        return core?.startWorktree(device: device, project: project, isolatesIn: isolatesIn)
    }

    /// The repos a new session can start in on `device`, in `project` (empty for any), with where
    /// it starts in each at a place that isolates it in `isolatesIn` (the core's rule).
    func startRepos(_ device: String, project: String, isolatesIn: [String]) -> [StartRepo] {
        _ = tick
        return core?.startRepos(device: device, project: project, isolatesIn: isolatesIn) ?? []
    }

    /// The worktrees of the repo a worktree on `device` is of, as the worktree menu lists them (the
    /// core's rule).
    func repoWorktrees(_ device: String, of worktree: String) -> RepoWorktrees? {
        _ = tick
        return core?.repoWorktrees(device: device, worktree: worktree)
    }

    /// Where a session starts in a repo on `device` unless you pick its worktree, at a place that
    /// isolates it in `isolatesIn`; with `newWorktree`, the checkout a new one is made from (the
    /// core's rule).
    func startWorktreeIn(_ device: String, project: String, repo: String, newWorktree: Bool, isolatesIn: [String] = []) -> Worktree? {
        core?.startWorktreeIn(device: device, project: project, repo: repo, newWorktree: newWorktree, isolatesIn: isolatesIn)
    }

    func startSession(device: String, worktree: String, account: String, place: String, prompt: String, model: String?, effort: String?, newWorktree: Bool, incognito: Bool = false) async throws -> StartedSession {
        let core = try running()
        return try await Task.detached {
            try core.startSession(device: device, worktree: worktree, account: account, place: place, prompt: prompt, model: model, effort: effort, newWorktree: newWorktree, incognito: incognito)
        }.value
    }

    /// Forks a session into a copy that goes on without a window on its Mac, on `prompt` when
    /// there's one.
    func fork(_ key: String, prompt: String) async throws -> StartedSession {
        let core = try running()
        return try await Task.detached { try core.fork(key: key, prompt: prompt) }.value
    }

    /// Opens a copy of a session at `at` on its Mac, as its windows' Fork and Fork from here do: it
    /// waits for your next message there, or goes on from `prompt`, your edit, where one was asked
    /// for.
    func forkAt(_ key: String, at: ForkAt, prompt: String = "") async throws -> StartedSession {
        let core = try running()
        return try await Task.detached { try core.forkAt(key: key, at: at, prompt: prompt) }.value
    }

    /// Opens a fork's copy once it's listed, for as long as its Mac takes to list one, as the Mac's
    /// window waits for it: one listed only later isn't opened then, from wherever you are.
    func openCopyWhenListed(_ copy: String) {
        openWhenListed = copy
        Task {
            try? await Task.sleep(for: .seconds(60))
            if openWhenListed == copy { openWhenListed = nil }
        }
    }

    /// Puts the prompt a fork went back before in the copy's box, as the Mac's window drafts it
    /// there: its words, and the images it came with, kept on the copy's Mac, which is its own.
    /// The images go in with the words, so a send goes with both, and are drawn as they're read.
    func draftForCopy(_ copy: String, prompt: String, mac: String) {
        guard boxEmpty(copy) else { return }
        let edit = promptEdit(text: prompt)
        if !edit.words.isEmpty { drafts[copy] = edit.words }
        guard !edit.images.isEmpty else { return }
        let placeholder = UIImage(systemName: "photo") ?? UIImage()
        let images = edit.images.map { Attachment(shows: .picture(placeholder), state: .kept(reference: $0.reference)) }
        attached[copy] = images
        Task {
            for (image, held) in zip(edit.images, images) {
                guard let shown = await self.image(mac: mac, path: image.path) else { continue }
                // Where it's still attached: it may have been sent or taken out meanwhile.
                if let i = attached[copy]?.firstIndex(where: { $0.id == held.id }) { attached[copy]?[i].shows = .picture(ImagePrep.thumb(shown)) }
            }
        }
    }

    /// Done with a session (Mark as done), with `stop` ending work under way too, and its helpers
    /// whose work isn't over as `helpers` says, where Mark as done asked (`doneHelpers`); without
    /// it its Mac makes them yours. With `cleanUp` it's Archive, as the Mac's own: it ends alike,
    /// and what was made for it goes now rather than in a few days (`archiveEnds`).
    /// One at a time for a session, wherever it was asked (a page, a row, the caret): Mark as done and
    /// Archive keep different things, and its Mac would take both at once.
    func done(_ key: String, stop: Bool, helpers: HelpersAnswer? = nil, cleanUp: Bool = false) async throws -> DoneOutcome {
        let core = try running()
        guard finishing.insert(key).inserted else {
            throw CoreError.Failed(message: "It’s being wrapped up already: its Mac hasn’t answered yet.")
        }
        defer { finishing.remove(key) }
        return try await Task.detached { try core.done(key: key, stop: stop, helpers: helpers, cleanUp: cleanUp) }.value
    }

    /// The sessions whose Mark as done or Archive waits on their Mac (`done`).
    private(set) var finishing: Set<String> = []

    /// Whether a session's Mac ends it as it's archived, as Mark as done does (0.54 and later):
    /// then Archive holds on work under way and asks about its helpers, as Mark as done does. One
    /// before only archives it (`archive`).
    func archiveEnds(_ key: String) -> Bool {
        core?.archiveEnds(key: key) ?? false
    }

    /// What Mark as done asks first about a session's helpers whose work isn't over, as the Mac's
    /// windows ask it; nil when there's nothing to ask.
    /// `cleanUp`: it's Archive's.
    func doneHelpers(_ key: String, cleanUp: Bool = false) -> DoneHelpersAsk? {
        core?.doneHelpers(key: key, cleanUp: cleanUp)
    }

    /// Marks a session done that a swipe went on from, without holding up the swipe. Once its Mac
    /// answers, the session shown then says how it went (`tellLater`). Work under way holds it, as
    /// it holds Mark as done, and one held or not reached comes round again.
    /// `helpers` is what Mark as done in the caret's menu was answered for its helpers; a swipe asks
    /// nothing, and its Mac makes those whose work isn't over yours.
    func doneLater(_ key: String, title: String, helpers: HelpersAnswer? = nil) {
        // A swipe marks a finished turn done, so a check going through real sessions would end
        // them: there it comes round again, as one left unseen does.
        guard !lookOnly else { return comeRound(key) }
        // Marked done or archived from elsewhere a moment ago, that says how it went.
        guard !finishing.contains(key) else { return }
        Task {
            do {
                let outcome = try await done(key, stop: false, helpers: helpers)
                if !outcome.done { comeRound(key) }
                tellLater(.done(outcome, title: title))
            } catch {
                comeRound(key)
                // Its Mac's words say whether it failed, or wasn't heard from and may have gone.
                tellLater(.problem("Marking “\(title)” as done: \(words(error))"))
            }
        }
    }

    /// Archives a session a swipe went on from, without holding up the swipe, as the Mac's Archive
    /// does where it ends what it archives (`done` with `cleanUp`): one its Mac didn't archive, or
    /// that work under way there held, comes round again, saying why. It asks nothing about its
    /// helpers, as a swipe's Mark as done doesn't: its Mac makes those whose work isn't over yours.
    /// `helpers` is what Archive in the caret's menu was answered for its helpers.
    /// Where its Mac ends what it archives, the session shown then says how it went, as for Mark as
    /// done; elsewhere it was said as it went, and only one that didn't go is said again.
    func archiveLater(_ key: String, title: String, helpers: HelpersAnswer? = nil) {
        guard core != nil else { return }
        // Archive ends a session on a Mac of 0.54 or later, so a check going through real sessions
        // leaves it be, as it does Mark as done.
        guard !lookOnly else { return comeRound(key) }
        guard !finishing.contains(key) else { return }
        let ends = archiveEnds(key)
        Task {
            do {
                let outcome = try await done(key, stop: false, helpers: helpers, cleanUp: true)
                if !outcome.done { comeRound(key) }
                if ends || !outcome.done || outcome.noted { tellLater(.archived(outcome, title: title)) }
            } catch {
                comeRound(key)
                tellLater(.problem("Archiving “\(title)”: \(words(error))"))
            }
        }
    }

    /// Snoozes a session a swipe went on from, without holding up the swipe, as its Snooze does:
    /// off Needs you and Your turn everywhere until `until`. Not one with a message on its way,
    /// whose prompt would end the snooze as it lands (`Going.of`). It goes after the rest until its Mac
    /// has it snoozed, and isn't kept as dealt with, so it's back when the snooze ends, as the
    /// Mac's queue has it; one its Mac didn't snooze comes round again, saying why.
    /// With `wake`, until that happens, `until` the latest. The end of what waits leaves it out as
    /// it is now, as it does any gone on from, even where its Mac ends the snooze as it makes it.
    func snoozeLater(_ key: String, title: String, until: Date, wake: SnoozeWake? = nil) {
        handled[key] = nil
        Task {
            do {
                try await snooze(key, until: until, wake: wake)
            } catch {
                comeRound(key)
                tellLater(.problem("“\(title)” wasn’t snoozed: \(words(error))"))
            }
        }
    }

    /// The page shown says `lateOutcomes`: a session's, a PR's and the end's do, and a bot's has
    /// nowhere to.
    private var saysOutcomes: Bool { showing.map { !$0.hasPrefix(BotView.prefix) } ?? false }

    /// Says how what a swipe did went: on the session shown then, or with none shown (you went back
    /// to the list meanwhile), in an alert when it didn't go as asked.
    func tellLater(_ outcome: Outcome) {
        if saysOutcomes {
            lateOutcomes.append(outcome)
        } else if outcome.mark == .problem {
            notice = [notice, outcome.words].compactMap { $0 }.joined(separator: "\n\n")
        }
    }

    /// A session a swipe went on from was to leave what waits on you and didn't: it comes round
    /// again after the rest, as one gone on from without a reply does.
    private func comeRound(_ key: String) {
        handled[key] = nil
        backAtEnd(key)
    }

    /// The end of what waits leaves `key` out no longer: it offers it again if it still waits.
    func backAtEnd(_ key: String) {
        if endedFrom?.key == key { endedFrom = nil }
    }

    /// Names a session on its Mac, where its harness keeps its name, and its bot with it where
    /// that's what was `asked`: which its Mac does goes by its remote control as this reaches it,
    /// so what changed since is asked again.
    func rename(_ key: String, to name: String, asked: RenameAsk) async throws {
        let core = try running()
        guard rows([key]).first?.rename?.bot == asked.bot else {
            throw CoreError.Failed(message: asked.bot ? "Its Mac no longer names the bot from here. Rename it again to name only its session." : "Its Mac names its bot with it now. Rename it again to name both.")
        }
        try await Task.detached { try core.rename(key: key, name: name) }.value
    }

    /// What a session's reply box says before you write, in full and folded to a line (the core's
    /// words).
    func replyPlaceholder(_ key: String, way: Way?, resumePlace: String?, behind: Bool) -> ReplyPlaceholder {
        _ = tick
        return core?.replyPlaceholder(key: key, way: way, resumePlace: resumePlace, behind: behind) ?? ReplyPlaceholder(short: "Reply", full: "Reply")
    }

    /// What the quick search lists (the core's rules), archived sessions too when `archived` asks
    /// for them. Reads `tick`, so a view that shows it updates with every change the Macs send.
    func quick(project: String, query: String, said: [SaidHit], ranked: [String], archived: Bool = false) -> QuickList {
        _ = tick
        return core?.quick(project: project, query: query, said: said, ranked: ranked, archived: archived) ?? QuickList(sections: [], nothingWaits: false, working: 0, archivedFound: 0)
    }

    /// Counts the PRs `login` opened as yours, or not, from now on. One account stays yours.
    func setYours(_ login: String, _ yours: Bool) {
        let picked = github.filter { $0.yours && $0.login != login }.map(\.login) + (yours ? [login] : [])
        guard !picked.isEmpty else { return }
        core?.setGithubYours(picked: picked)
        refresh()
    }

    /// The PRs page's groups under `tab`, with how many are your move under each tab (the core's
    /// rules). Reads `tick`, as `quick` does.
    func prList(project: String, tab: PrTab) -> PrPage {
        _ = tick
        return core?.prList(project: project, tab: tab) ?? PrPage(sections: [], moves: PrMoves(all: 0, mine: 0, others: 0))
    }

    /// The list's sessions by project and worktree. Reads `tick`.
    func byProject(project: String) -> [ProjectGroup] {
        _ = tick
        return core?.byProject(project: project) ?? []
    }

    /// The list's pinned sessions, in their Macs' order, which lead By project and Recent. Reads
    /// `tick`.
    func pinned(project: String) -> [SessionRow] {
        _ = tick
        return core?.pinned(project: project) ?? []
    }

    /// The sessions hearing a meeting now in `project`, which lead By project and Recent above the
    /// pinned ones.
    func listening(project: String) -> [SessionRow] {
        _ = tick
        return core?.listening(project: project) ?? []
    }

    /// What leads the list under `project` (empty for all), worked out once: the bots' faces, and
    /// the orchestrators' and bots' sessions in rows under them.
    func botLeads(project: String) -> BotLeads {
        _ = tick
        return core?.botLeads(project: project) ?? BotLeads(bots: [], rows: [])
    }

    func botList(project: String) -> BotPage {
        _ = tick
        return core?.botList(project: project) ?? BotPage(projects: [], bots: [], rows: [])
    }

    func todoPage(answers: [String: TodoAnswer], project: String, done: Bool) -> TodoPage {
        core?.todoPage(answers: answers, project: project, done: done)
            ?? TodoPage(macs: [], newOn: nil, problems: [], projects: [], groups: [])
    }

    /// Report each Mac as it answers. A Mac that went to sleep can take the whole
    /// timeout, so keep its blocking read off the threads that run Swift tasks.
    func readTodos(devices: [String], done: Bool, previous: [String: TodoAnswer], received: (String, TodoAnswer) -> Void) async throws {
        let core = try running()
        await withTaskGroup(of: (String, TodoAnswer).self) { group in
            for key in devices {
                group.addTask {
                    await withCheckedContinuation { continuation in
                        DispatchQueue.global(qos: .userInitiated).async {
                            continuation.resume(returning: (key, core.readTodos(device: key, done: done, previous: previous[key])))
                        }
                    }
                }
            }
            for await (key, answer) in group where !Task.isCancelled { received(key, answer) }
        }
    }

    func saveTodo(device: String, draft: TodoDraft, original: TodoRow?) async throws {
        let core = try running()
        try await Task.detached { try core.saveTodo(device: device, draft: draft, original: original) }.value
    }

    /// The bot whose key here this is (`BotRow.key`), or that a link to one or its handle names
    /// among the bots of the Mac `on`, or every Mac's without one.
    func bot(_ key: String, on mac: String? = nil) -> BotRow? {
        _ = tick
        return core?.bot(key: key, on: mac)
    }

    /// The bot a link in the conversation of session `page` names, among its Mac's bots alone.
    func botLinked(_ url: URL, from page: String) -> BotRow? {
        core?.botLinked(url: url.absoluteString, page: page)
    }

    /// The asks to you still open of `bot` (its id), on the Mac of session `key` or of the bot whose
    /// key that is, for over its box: but those answered or dismissed here, and none once they all are.
    func sessionBotAsk(_ key: String, bot: String) -> BotAskOver? {
        // Read again as the core reports changes: a bot's card changes alone when it's answered
        // elsewhere.
        _ = tick
        guard var over = core?.sessionBotAsk(page: key, bot: bot) else { return nil }
        over.asks.removeAll { asksClosed.contains(AskDraft.key(bot: over.key, ask: $0.key)) }
        return over.asks.isEmpty ? nil : over
    }

    /// What waits to go to `bot` (its id), whose session `key` is, in a sentence; nil for nothing.
    func sessionBotWaits(_ key: String, bot: String) -> String? {
        _ = tick
        return core?.sessionBotWaits(page: key, bot: bot)
    }

    /// Folds the asks of `bot` (its key) over a box to a line, or opens them again.
    func foldAsks(of bot: String, _ folded: Bool = true) {
        guard (askTrays[bot] ?? AskTray()).folded != folded else { return }
        askTrays[bot, default: AskTray()].folded = folded
    }

    /// Brings `ask` (its key) up over its bot's box, unfolded.
    func showAsk(_ ask: String, of bot: String) {
        askTrays[bot] = AskTray(selected: ask)
    }

    /// An ask answered or dismissed here goes from the box now, for its bot's oldest still open.
    /// Another brought up while its answer was on its way stays up, and folded they stay folded, but
    /// for the last, after which what it asks next starts afresh.
    func closedAsk(_ ask: String, of bot: String) {
        asksClosed.insert(AskDraft.key(bot: bot, ask: ask))
        let left = core?.openAsks().contains { $0.bot == bot && !asksClosed.contains(AskDraft.key(bot: bot, ask: $0.ask)) } == true
        if !left { askTrays[bot] = nil } else if askTrays[bot]?.selected == ask { askTrays[bot]?.selected = nil }
    }

    /// A bot's conversation, read from its Mac and kept while the app runs.
    func botTalk(_ key: String) -> BotTalk? {
        try? core?.botTalk(key: key)
    }

    /// The list's sessions, the last active first. Reads `tick`.
    func recent(project: String) -> [SessionRow] {
        _ = tick
        return core?.recent(project: project) ?? []
    }

    /// What was said in sessions, searched on every connected Mac.
    func searchSaid(_ query: String) async -> SaidFound {
        guard let core else { return SaidFound(hits: [], building: false) }
        return await Task.detached { core.searchSaid(query: query) }.value
    }

    /// Where typed text goes, as `device` suggests it.
    func route(device: String, project: String, text: String, isolatesIn: [String]) async throws -> RouteAnswer {
        let core = try running()
        return try await Task.detached { try core.route(device: device, project: project, text: text, isolatesIn: isolatesIn) }.value
    }

    /// Sends a session a message, or goes on with one that isn't running on it (`how`), without
    /// waiting: it shows in the conversation at once, going after any still on their way to that
    /// session. One that doesn't go is back in the session's box with why, with any after it.
    /// `box` is the page whose box it was written in, where that isn't the session's own: a bot's,
    /// whose session this is.
    func post(_ key: String, title: String, text: String, how: Outgoing.How, id: String = UUID().uuidString, box: String? = nil) {
        // A message to a session that isn't taking a turn starts one, as the Mac's `sendAhead` says.
        // Going on with one that isn't running does too.
        let starts = switch how {
        case .send: rows([key]).first.map { !$0.midTurn } ?? false
        case .resume: true
        case .steer, .answer: false
        }
        outgoing[key, default: []].append(Outgoing(id: id, text: text, at: .now, how: how, state: .queued, starts: starts, box: box))
        sendNotes[box ?? key] = nil
        if row(key) == nil { readOthers() }
        pump(key, title: title)
    }

    private func pump(_ key: String, title: String) {
        guard let core, !pumping.contains(key), let i = outgoing[key]?.firstIndex(where: { $0.state == .queued }), let next = outgoing[key]?[i] else { return }
        pumping.insert(key)
        outgoing[key]?[i].state = .sending
        Task {
            do {
                let sent = try await Task.detached {
                    let conv = try core.conversation(key: key)
                    switch next.how {
                    case .send(let now, let doneAfter): return try conv.send(text: next.text, now: now, doneAfter: doneAfter)
                    case .resume(let place, let model, let effort, let mode, let doneAfter): return try conv.resume(place: place, model: model, effort: effort, mode: mode, prompt: next.text, doneAfter: doneAfter)
                    case .steer(let id): return SendOutcome(message: try conv.steer(id: id), queued: nil, uncertain: false, toBot: false)
                    // It went as its answer did (`answeredWith`), so it never waits here to go.
                    case .answer: return SendOutcome(message: "", queued: nil, uncertain: false, toBot: false)
                    }
                }.value
                if fates[next.id] != nil {
                    fates[next.id] = sent.uncertain ? .unsure(sent.message) : .sent
                    if sent.toBot { tookIt[next.id] = sent.message }
                }
                if sent.toBot {
                    // Its bot takes it in the session it keeps going now: nothing comes of it
                    // here, so it isn't waited for here, and where it went is said.
                    outgoing[key]?.removeAll { $0.id == next.id }
                    let away = Outcome(.note, sent.message, fades: false)
                    if let box = next.box, showing == box {
                        // The bot's own page, whose conversation has it: nothing to say.
                    } else if showing == key {
                        sendNotes[key] = SendNote(here: sent.message, away: away)
                    } else if saysOutcomes {
                        lateOutcomes.append(away)
                    } else {
                        // Back at the list, or on its bot's page, nothing else would say it.
                        notice = [notice, sent.message].compactMap { $0 }.joined(separator: "\n\n")
                    }
                } else if let j = outgoing[key]?.firstIndex(where: { $0.id == next.id }), outgoing[key]?[j].read == true, !(row(key)?.queued ?? []).contains(where: { $0.id == sent.queued }) {
                    outgoing[key]?.remove(at: j)
                } else if let j = outgoing[key]?.firstIndex(where: { $0.id == next.id }) {
                    outgoing[key]?[j].state = .sent(sent.message, at: .now, held: sent.queued)
                    // Its harness lists it as held, so it isn't in the record, whatever looked like it.
                    outgoing[key]?[j].read = false
                    if next.starts, sent.queued == nil { outgoing[key]?[j].taken = .now }
                }
            } catch {
                failed(key, title: title, from: next.id, why: words(error))
            }
            pumping.remove(key)
            pump(key, title: title)
        }
    }

    /// A message didn't go: it and those after it, which wait on it, go back in the box in order,
    /// before what's written there now.
    private func failed(_ key: String, title: String, from id: String, why: String) {
        guard let list = outgoing[key], let i = list.firstIndex(where: { $0.id == id }) else { return }
        // A queued message sent into the turn (`steer`) went its own way, and waits on nothing.
        let back = list[i...].filter { o in
            if case .sent = o.state { return false }
            if case .steer = o.how { return false }
            return true
        }
        outgoing[key] = list.filter { o in !back.contains { $0.id == o.id } }
        // Its Mac was asked, and never said: it may have it.
        for o in back where fates[o.id] != nil { fates[o.id] = o.id == id && mayBeDone(error: why) ? .unsure(why) : .not("Your message to \(title) didn't go: \(why) It's back in its box.") }
        // Send took it off Queue at once. If the message came back, its question still waits.
        if !back.isEmpty { comeRound(key) }
        // Each in the box it was written in: the session's own, or its bot's.
        var boxes: [String] = []
        for o in back where !boxes.contains(o.box ?? key) { boxes.append(o.box ?? key) }
        for box in boxes {
            drafts[box] = putBack(sends: back.filter { ($0.box ?? key) == box }.map { PutBack(text: $0.text, doneAfter: $0.doneAfter) }, draft: drafts[box] ?? "")
        }
        let away = "Your message to “\(title)” didn't go: \(why) It's back in its box."
        for box in boxes.isEmpty ? [key] : boxes {
            sendNotes[box] = SendNote(here: "Your message didn't go: \(why) It's back in the box.", away: .problem(away))
        }
        if !(boxes.isEmpty ? [key] : boxes).contains(showing ?? "") { notice = away }
    }

    /// The session's conversation, `conv`, has these now (`Conversation::sends_in_record`): they
    /// go. One its harness still holds can't be in the record yet, however long the turn it waits
    /// on goes on. Asked and settled at once, so what it found is for what's on its way now.
    func shown(_ key: String, conv: Conversation) {
        shown(key) { conv.sendsInRecord(sends: $0) }
    }

    /// The same by the conversation of the bot whose session it is, `talk`: what you write to either
    /// shows on both, and is in the bot's once its Mac notes it there (`BotTalk::sends_in_record`).
    func shown(_ key: String, talk: BotTalk) {
        shown(key) { talk.sendsInRecord(sends: $0) }
    }

    private func shown(_ key: String, inRecord: ([SentAt]) -> [String]) {
        guard let list = outgoing[key], !list.isEmpty else { return }
        let row = self.row(key)
        let ms = { (at: Date) in Int64(at.timeIntervalSince1970 * 1000) }
        // One its harness lists as held can't be there. One that only holds something may hold a
        // later one, so this is looked for all the same, by its words.
        let going = list.filter { $0.state != .queued && !$0.read && !($0.held(in: row) && $0.heldAs != nil) }
            .map { SentAt(id: $0.id, at: ms($0.at), text: $0.text, sentAs: $0.sentAs, picked: $0.answers, takenAt: $0.taken.map(ms), maybeHeld: $0.held(in: row)) }
        let found = going.isEmpty ? [] : Set(inRecord(going))
        // A message goes after a while whatever the record says: its bubble has said what it knows.
        // That's from when its session took it, however long its harness held it. One its Mac hasn't
        // answered for is only kept out of sight: it goes back in the box if it didn't go after all.
        let kept = list.compactMap { o -> Outgoing? in
            if found.contains(o.id) {
                guard o.state == .sending else { return nil }
                var o = o
                o.read = true
                return o
            }
            return !givenBack(o, in: row) && (o.held(in: row) || Date.now.timeIntervalSince(o.taken ?? o.at) < Outgoing.longest) ? o : nil
        }
        if kept != list { outgoing[key] = kept }
    }

    /// One Codealong held and gave back to the box, as the turn it waited for was stopped or ended
    /// on an error: it was never sent, so it goes at once (ahead.ts `settled`).
    private func givenBack(_ o: Outgoing, in row: SessionRow?) -> Bool {
        guard let id = o.heldAs, let row else { return false }
        return row.returned.contains { $0.id == id }
    }

    /// Those given back go as soon as the feed says so, with no read of the conversation to wait
    /// on; one that left what its harness holds has been taken, from then on.
    private func settleReturned() {
        for (key, list) in outgoing {
            let row = row(key)
            let kept = list.map { $0.seen(in: row, at: .now) }.filter { !givenBack($0, in: row) }
            if kept != list { outgoing[key] = kept }
        }
    }

    /// A message from here is on its way to `key`, or not in its conversation yet: not what you
    /// answered it, which went as it was answered.
    func messageOnTheWay(_ key: String) -> Bool {
        (outgoing[key] ?? []).contains { $0.sentAs == .prompt }
    }

    /// The prompt a new session was started with at `at`, shown in its conversation from when that
    /// opens until its record has it: its Mac can list the session before there's a record to read
    /// (the Mac's ahead.ts `startedAhead`).
    func startedWith(_ prompt: String, key: String, at: Date) {
        guard !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        outgoing[key, default: []].append(Outgoing(id: UUID().uuidString, text: prompt, at: at, how: .send(now: false), state: .sent("", at: .now), starts: true, taken: .now))
    }

    /// What you said with an answer to what a session waited on, which its Mac took: the words of a
    /// No, or your answers to its questions (`answers`), in its conversation at once, until its
    /// record has it. `at` is when the answer went.
    func answeredWith(_ words: String, answers: [AnswerLine] = [], key: String, at: Date) {
        guard !words.isEmpty || !answers.isEmpty else { return }
        let row = row(key)
        let went = Outgoing(id: UUID().uuidString, text: words, at: at, how: .answer(answers), state: .sent("", at: .now), taken: .now).seen(in: row, at: .now)
        // Given back before its Mac answered, it's in the box again already.
        guard !givenBack(went, in: row) else { return }
        outgoing[key, default: []].append(went)
    }

    /// Sends a message the session's harness holds until its turn ends into the turn it's taking
    /// now (Send now beside it, as Steer in the Codex app): it shows in its place as sent until the
    /// session's record has it. Says why when it couldn't.
    func steer(_ key: String, message: HeldMessage) async -> String? {
        let core: Core
        do { core = try running() } catch { return words(error) }
        // One sent from here goes in its own place, and comes back as it was if it doesn't go, as
        // the Mac's `steerAhead` has it.
        let mine = outgoing[key]?.firstIndex { o in
            if case .sent(_, _, message.id) = o.state { true } else { false }
        }
        let before = mine.flatMap { outgoing[key]?[$0] }
        let o = Outgoing(id: before?.id ?? UUID().uuidString, text: message.text, at: .now, how: .steer(message.id), state: .sending, card: message.notYours)
        if let mine { outgoing[key]?[mine] = o } else { outgoing[key, default: []].append(o) }
        do {
            let said = try await Task.detached { try core.conversation(key: key).steer(id: message.id) }.value
            if let j = outgoing[key]?.firstIndex(where: { $0.id == o.id }) {
                if outgoing[key]?[j].read == true {
                    outgoing[key]?.remove(at: j)
                } else {
                    outgoing[key]?[j].state = .sent(said, at: .now)
                }
            }
            return nil
        } catch {
            if let j = outgoing[key]?.firstIndex(where: { $0.id == o.id }) {
                if let before { outgoing[key]?[j] = before } else { outgoing[key]?.remove(at: j) }
            }
            return words(error)
        }
    }

    /// Takes a message the session's harness holds out of what it holds, so it never goes: it
    /// leaves the conversation at once, and one sent from here with it, and both are back if it's
    /// still held after all, as the Mac's `unqueueAhead` has it. Claude Code gives back all it
    /// holds and they go in again under new ids, so one of yours among them goes on showing as
    /// held. Says why when it couldn't.
    func unqueue(_ key: String, message: HeldMessage) async -> String? {
        let core: Core
        do { core = try running() } catch { return words(error) }
        let mine = outgoing[key]?.firstIndex { $0.heldAs == message.id }
        let before = mine.flatMap { outgoing[key]?[$0] }
        if let mine { outgoing[key]?.remove(at: mine) }
        removals[key, default: []].append(Removal(id: message.id, going: true))
        do {
            let done = try await Task.detached { try core.conversation(key: key).unqueue(id: message.id) }.value
            for moved in done.requeued {
                guard let j = outgoing[key]?.firstIndex(where: { $0.heldAs == moved.was }), case .sent(let said, let at, _)? = outgoing[key]?[j].state else { continue }
                outgoing[key]?[j].state = .sent(said, at: at, held: moved.now)
            }
            if let j = removals[key]?.firstIndex(where: { $0.id == message.id }) { removals[key]?[j].going = false }
            settleRemovals()
            return nil
        } catch {
            removals[key]?.removeAll { $0.id == message.id }
            if removals[key]?.isEmpty == true { removals[key] = nil }
            if let before { outgoing[key, default: []].append(before) }
            return words(error)
        }
    }

    /// The last of what a command a session left running in the background printed, as its Mac
    /// reads it (the core's `taskOutput`); nil when it hasn't printed anything yet.
    func taskOutput(_ key: String, id: String) async throws -> String? {
        let core = try running()
        return try await Task.detached { try core.conversation(key: key).taskOutput(id: id) }.value
    }

    /// The whole of an output a session's Mac cut for the page (the core's `fullOutput`, which
    /// keeps the last few read).
    func fullOutput(_ key: String, _ clipped: Clipped) async throws -> FullOutput {
        let core = try running()
        return try await Task.detached { try core.conversation(key: key).fullOutput(clipped: clipped) }.value
    }

    /// Stops a command a session left running in the background: its Mac ends it and what it
    /// started, and its harness tells the agent it ended. Says how that went, or why it didn't.
    func stopTask(_ key: String, id: String) async -> String {
        do {
            let core = try running()
            return try await Task.detached { try core.conversation(key: key).taskStop(id: id) }.value
        } catch {
            return words(error)
        }
    }

    /// What a message taken out comes to once its Mac no longer lists it: nothing to hide.
    private func settleRemovals() {
        for (key, list) in removals {
            let held = Set(row(key)?.queued.map(\.id) ?? [])
            let left = list.filter { $0.going || held.contains($0.id) }
            if left != list { removals[key] = left.isEmpty ? nil : left }
        }
    }

    /// A held message's words to write again (Edit): one sent from here as you wrote it, else as
    /// its harness lists it, where that has all of it.
    func heldWords(_ key: String, _ message: HeldMessage) -> String? {
        outgoing[key]?.first { $0.heldAs == message.id }?.text ?? message.words
    }

    /// Puts a message that went away: the session didn't show it, and you've seen that.
    func dismissOutgoing(_ key: String, id: String) {
        outgoing[key]?.removeAll { $0.id == id }
    }

    /// Attaches what was picked to a session's reply: in it at once, so the reply waits for it wherever
    /// you go meanwhile, then read, and kept on its Mac, so it's ready when you send. One that couldn't
    /// be is taken off, and its page says why (`unattached`).
    func attach(_ item: PickedItem, to key: String, mac: String) {
        let picked = Attachment(reading: item)
        attached[key, default: []].append(picked)
        Task {
            var attachment = picked
            do {
                guard attachment.read(try await item.read()), case .held(let bytes) = attachment.state else { throw CoreError.Failed(message: "That isn't an image.") }
                attachment.state = .keeping
                // Taken off while it was read, it doesn't go.
                guard settle(attachment) else { return }
                // Nor does one taken off while it waited for those before it.
                guard let reference = try await keep(bytes, attachment.shows, on: mac, wanted: { self.attachedKey(of: picked.id) != nil }) else { return }
                attachment.state = .kept(reference: reference)
                settle(attachment)
            } catch {
                guard let now = attachedKey(of: picked.id) else { return }
                detach(picked.id, from: now)
                unattached[now] = [unattached[now], words(error)].compactMap { $0 }.joined(separator: " ")
            }
        }
    }

    /// A picture read already (a photo just taken, an image pasted), attached the same way.
    func attach(picture data: Data, to key: String, mac: String) {
        attach(PickedItem(name: nil) { .picture(data) }, to: key, mac: mac)
    }

    /// An attachment as it stands now, in the box it's in, which can be another's by now (`carryDraft`);
    /// false once it was taken off.
    @discardableResult
    private func settle(_ attachment: Attachment) -> Bool {
        guard let key = attachedKey(of: attachment.id), let at = attached[key]?.firstIndex(where: { $0.id == attachment.id }) else { return false }
        attached[key]?[at] = attachment
        return true
    }

    /// The session whose reply an attachment is with now.
    private func attachedKey(of id: UUID) -> String? {
        attached.first { entry in entry.value.contains { $0.id == id } }?.key
    }

    func detach(_ id: UUID, from key: String) {
        attached[key]?.removeAll { $0.id == id }
        if attached[key]?.isEmpty == true { attached[key] = nil }
    }

    /// Nothing is written or attached in a session's box.
    func boxEmpty(_ key: String) -> Bool {
        drafts[key] == nil && attached[key] == nil
    }

    /// Takes what's written to a session its Mac says moved on as a copy (`SessionRow.goesOnAs`),
    /// and what's attached with it, into the copy's box as they are, as its page opens the copy, where
    /// that box is empty: its own box has given way to the line that opens the copy, on the same
    /// Mac, which keeps the attachments for either. Where it isn't, nothing moves, so nothing joins onto
    /// what's written there (a `!` command, say), and the page offers its words to copy. Only as
    /// you open it, so nothing comes back into the copy's box after.
    func carryDraft(from: String, to: String) {
        guard boxEmpty(to) else { return }
        if let words = drafts.removeValue(forKey: from) { drafts[to] = words }
        if let attachments = attached.removeValue(forKey: from) { attached[to] = attachments }
    }

    /// Keeps what's held for a new session's prompt on the Mac it starts on, answering how the prompt
    /// refers to each, in order.
    func keep(_ held: [Attachment], on mac: String) async throws -> [String] {
        var references: [String] = []
        for attachment in held {
            guard case .held(let bytes) = attachment.state else { continue }
            if let reference = try await keep(bytes, attachment.shows, on: mac) { references.append(reference) }
        }
        return references
    }

    /// The last attachment on its way to each Mac.
    private var keeping: [String: Task<String?, any Error>] = [:]

    /// Keeps an attachment's bytes on `mac` for a prompt, answering how the prompt refers to it: after
    /// any on their way there, since each can be tens of megabytes more in memory as it goes. Nil for
    /// one that isn't `wanted` any more once its turn comes.
    private func keep(_ bytes: Data, _ shows: Attachment.Shows, on mac: String, wanted: @escaping () -> Bool = { true }) async throws -> String? {
        let before = keeping[mac]
        let mine = Task {
            _ = try? await before?.value
            return wanted() ? try await keepNow(bytes, shows, on: mac) : nil
        }
        keeping[mac] = mine
        defer { if keeping[mac] == mine { keeping[mac] = nil } }
        return try await mine.value
    }

    private func keepNow(_ bytes: Data, _ shows: Attachment.Shows, on mac: String) async throws -> String {
        let core = try running()
        switch shows {
        case .file(let name, _):
            return try await Task.detached { try core.keepFile(device: mac, name: name, bytes: bytes) }.value
        case .picture:
            let reference = try await Task.detached { try core.keepImage(device: mac, name: "image.jpg", bytes: bytes) }.value
            // Kept here too, so the prompt shows it at once.
            if let path = ImagePrep.path(of: reference) { images.put(bytes, at: path) }
            return reference
        }
    }

    /// An image a prompt on `mac` refers to, read from there once and kept.
    func image(mac: String, path: String) async -> UIImage? {
        guard let core = try? running() else { return nil }
        return await images.image(path) { try await Task.detached { try core.readImage(device: mac, path: path) }.value }
    }

    /// An image on `mac` as it is there now, and whether it's animated: not one kept here from before.
    func imageNow(mac: String, path: String) async -> (image: UIImage, moves: Bool)? {
        guard let core = try? running(), let data = try? await Task.detached(operation: { try core.readImage(device: mac, path: path) }).value, let image = ImageCache.decoded(data) else { return nil }
        return (image, ImageCache.frames(data) > 1)
    }

    /// Where a file a session handed you is on the phone, read from its Mac once and kept; `asked`
    /// for one you tapped, which is read however big it is.
    func sentFile(_ key: String, _ file: SentFile, on mac: String?, asked: Bool) async throws -> URL {
        let core = try running()
        return try await sentFiles.file(file, of: key, on: mac ?? "", asked: asked) { from in
            try await Task.detached { try core.conversation(key: key).sentFile(file: file, from: from) }.value
        }
    }

    private func running() throws -> Core {
        guard let core else { throw CoreError.Failed(message: problem ?? "Codealong's core didn't start.") }
        return core
    }
}

/// A message on its way to a session from here.
struct Outgoing: Identifiable, Equatable {
    let id: String
    let text: String
    let at: Date
    let how: How
    var state: State
    /// It went to a session that wasn't working, so it starts a turn: what's written next may be
    /// a reply to it, whatever the conversation ends on before it.
    var starts = false
    /// A message its harness held that isn't yours, Codealong's own or another session's, sent
    /// into the turn from here (`steer`): it shows on its way as its card, not as yours (the Mac's
    /// ThreadRows.tsx `Unsaid`).
    var card: HeldCard?
    /// When its session took it, where that's known (the core's `SentAt::taken_at`): the agent going
    /// on well past that with no sign of it in the record is the last of it.
    var taken: Date?
    /// The page whose box it was written in, where that isn't its session's own (`Store.post`): it goes
    /// back there if it doesn't go.
    var box: String?
    /// The record has it, though its Mac hasn't said yet that it went: out of sight till it does.
    var read = false
    /// Its harness was seen holding it.
    private var wasHeld = false

    init(id: String, text: String, at: Date, how: How, state: State, starts: Bool = false, card: HeldCard? = nil, taken: Date? = nil, box: String? = nil) {
        (self.id, self.text, self.at, self.how, self.state, self.starts, self.card, self.taken, self.box) = (id, text, at, how, state, starts, card, taken, box)
    }

    enum How: Equatable {
        /// A message, into the running turn at once with `now`; with `doneAfter`, its Mac marks the
        /// session done once the turn it starts finishes with nothing left for you.
        case send(now: Bool, doneAfter: Bool = false)
        /// Going on with a session that isn't running, where and on what you picked.
        case resume(place: String, model: String?, effort: String?, mode: String?, doneAfter: Bool = false)
        /// A message the session's harness held (by its id there), sent into the turn now.
        case steer(String)
        /// It went as the answer to what the session waited on: the words of a No, or your answers
        /// to its questions, which show as they will once its record has them.
        case answer([AnswerLine])
    }

    enum State: Equatable {
        /// Waiting for one before it to go.
        case queued
        case sending
        /// Its Mac took it, and said this; `held` is the id the session's harness holds it under
        /// until its turn ends, where its send said one (the Codex app's queue).
        case sent(String, at: Date, held: String? = nil)
    }

    /// Its Mac marks the session done once the turn it starts finishes.
    var doneAfter: Bool {
        switch how {
        case .send(_, let after), .resume(_, _, _, _, let after): after
        case .steer, .answer: false
        }
    }

    /// What it was to its session, which its record keeps it by.
    var sentAs: SentAs {
        if case .answer(let answers) = how { answers.isEmpty ? .words : .picks } else { .prompt }
    }

    /// Your answers to its questions, where it was those.
    var answers: [AnswerLine] {
        if case .answer(let answers) = how { answers } else { [] }
    }

    /// As its session's `row` has it now: held, or taken once it isn't any more.
    func seen(in row: SessionRow?, at now: Date) -> Outgoing {
        guard case .sent(let said, let went, let id) = state, let row else { return self }
        var o = self
        // The words of a No go as a message once the call is denied, which Codealong can hold until
        // the turn ends, or have given back already, and the answer doesn't say under what id: it's
        // the one that says them, as its Mac trims them.
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if id == nil, sentAs == .words, let m = (row.queued + row.returned).first(where: { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) == words && Double($0.at) >= at.timeIntervalSince1970 * 1000 - Self.slack }) {
            o.state = .sent(said, at: went, held: m.id)
        }
        if o.held(in: row) {
            (o.wasHeld, o.taken) = (true, nil)
        } else if wasHeld, taken == nil {
            o.taken = now
        }
        return o
    }

    /// The id the session's harness holds it under, where its send said one.
    var heldAs: String? {
        if case .sent(_, _, let id) = state { id } else { nil }
    }

    /// The session's harness holds it until its turn ends, as the Mac's thread reads the board
    /// (ahead.ts `settle`): while the session lists the id its send said it went under, or, where
    /// it lists none, while something it holds came after it went.
    func held(in row: SessionRow?) -> Bool {
        guard case .sent(_, _, let id) = state, let row else { return false }
        if id != nil || !row.queued.isEmpty {
            return id.map { id in row.queued.contains { $0.id == id } } ?? false
        }
        return row.queuedAt.map { Double($0) >= at.timeIntervalSince1970 * 1000 - Self.slack } ?? false
    }

    /// It's on its way into a new turn, as opposed to one its harness holds, or that shows no sign of
    /// having got there (`confirm`): what its session goes on with is that turn (the Mac's
    /// aheadModel.ts `startsNewTurn`).
    var beginsTurn: Bool {
        guard starts, heldAs == nil else { return false }
        if case .sent(_, let went, _) = state { return went.timeIntervalSinceNow > -Self.confirm }
        return true
    }

    /// Something held a little before it went still counts as it: the Mac's clock may be behind.
    static let slack: Double = 1_000

    /// One the session shows no sign of this long after it went says it may not have reached it.
    static let confirm: TimeInterval = 20
    /// One goes after this, whatever the record says.
    static let longest: TimeInterval = 10 * 60
}

/// Something that waits on you, as a swipe goes along it: a session, or a PR waiting on your
/// review or ready to merge.
enum Waiting: Equatable {
    case session(SessionRow)
    case pr(PrRow)

    /// Its page's key in the list's path: a session's key, or a PR's after `PrView.prefix`.
    var key: String {
        switch self {
        case .session(let row): row.key
        case .pr(let pr): PrView.prefix + pr.key
        }
    }

    var title: String {
        switch self {
        case .session(let row): row.title
        case .pr(let pr): pr.title
        }
    }

    /// When it last changed: what's read of it ahead is read again then.
    var stamp: Int64 {
        switch self {
        case .session(let row): row.lastActivity
        case .pr(let pr): pr.updatedAt
        }
    }

    /// When it began waiting on you as it does, as the Mac's queue has it: a session's status, the
    /// latest request for your review, or when one that's yours to merge last changed.
    var since: Int64 {
        switch self {
        case .session(let row): row.statusSince ?? row.lastActivity
        case .pr(let pr): pr.queuedSince
        }
    }

    /// Its row in Queue.
    var listed: QuickRow {
        switch self {
        case .session(let row): .session(row: row, said: nil)
        case .pr(let pr): .pr(pr: pr)
        }
    }

    /// Where it stands in what waits on you, while it waits.
    var place: QueuePlace {
        switch self {
        case .session(let row): QueuePlace(key: key, waits: row.section == .needsYou ? .needs : .unread, since: since, raised: row.raised, finished: row.waitsFinished, first: false)
        case .pr(let pr): QueuePlace(key: key, waits: pr.queued ?? .reviews, since: since, raised: nil, finished: false, first: pr.reviewFirst)
        }
    }
}

extension DueRow {
    var place: QueuePlace { QueuePlace(key: key, waits: .due, since: since, raised: nil, finished: false, first: false) }
}

/// Your picks and words for the questions of one call a session waits on, and the question
/// showing (`Store.keptAnswers`).
struct KeptAnswers: Equatable {
    /// The call they're for (`Pending.id`), which holds while it waits, through a restart of its
    /// Mac's server too: another call's questions start afresh, though they ask the same.
    let call: String
    /// The choices picked, by question. They were picked among the questions as asked then, which
    /// can change as it waits (a background job's take more from its transcript), so the card
    /// takes only those still offered.
    var picks: [String: [String]]
    var own: [String: String]
    var at: Int

    var isEmpty: Bool {
        picks.values.allSatisfy(\.isEmpty) && own.values.allSatisfy(\.isEmpty) && at == 0
    }
}

/// A message taken out of what a session's harness holds (`Store.unqueue`).
struct Removal: Equatable {
    let id: String
    var going: Bool
}

/// Hands the core's change notices to the store; the core calls it on a thread of its own.
private final class Relay: Listener {
    private let onChange: @Sendable () -> Void

    init(_ onChange: @escaping @Sendable () -> Void) {
        self.onChange = onChange
    }

    func changed() {
        onChange()
    }
}

/// What came of a message to a session (`Store.sendNotes`): as its own page says it, and as the
/// page gone on to does, where you left as it came.
struct SendNote: Equatable {
    let here: String
    let away: Outcome
}
