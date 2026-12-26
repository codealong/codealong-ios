import ActivityKit
import Observation
import SwiftUI

/// A session, or a bot's, listening through this phone: you talk with it as you work, or it hears a
/// meeting. The phone hears and turns it into words (`PhoneEar`); the session's Mac runs the
/// listening as it does its own (the core's listening.rs), so its transcript, its notes and what
/// its agent is told are as they'd be on the Mac. One at a time. It goes on behind a locked screen,
/// where a Live Activity says so and stops it.
@MainActor @Observable
final class Listening {
    struct On: Equatable {
        /// The session's key, which can change under it: one resumed as a copy goes on as that.
        var key: String
        let role: ListenRole
        let since: Date
    }

    private(set) var on: On?
    /// It's being set up: hearing already, with its Mac still to say yes.
    private(set) var starting = false
    /// The words being said, and the last that settled.
    private(set) var saying = ""
    private(set) var said = ""
    private(set) var level = 0.0
    /// What holds up the hearing, or that the Mac says holds up the rest.
    private(set) var note: String?
    /// What the session last said that was something, for a glance: a coach's line.
    private(set) var cue: String?

    @ObservationIgnored private unowned let store: Store
    @ObservationIgnored private var ear: (any Hears)?
    /// Where what's heard goes: the Mac, and its name for the listening. None until it asks, or while
    /// it's away.
    @ObservationIgnored private var to: (mac: String, listening: String)?
    /// Settled words not handed over yet, kept for when there's somewhere for them to go.
    @ObservationIgnored private var held: [EarHeard] = []
    private static let heldMost = 400
    @ObservationIgnored private var sentPartial = Date.distantPast
    @ObservationIgnored private var sentLevel = Date.distantPast
    @ObservationIgnored private var toldActivity = Date.distantPast

    init(store: Store) { self.store = store }

    /// Has session `key` listen. The microphone comes on first, so nothing said meanwhile is missed.
    func start(_ key: String, as role: ListenRole, prompt: String = "") async {
        if on != nil { await stop() }
        await settleLeft(for: key)
        guard let core = store.listeningCore, on == nil else { return }
        let mine = On(key: key, role: role, since: .now)
        (on, starting, saying, said, note, lost, held) = (mine, true, "", "", nil, nil, [])
        cue = nil
        let ear: any Hears = ScriptedEar.scripted().map { ScriptedEar($0) } ?? PhoneEar()
        self.ear = ear
        do {
            try await ear.start(hints: store.listeningHints(key)) { [weak self] in self?.heard($0) }
            guard on?.since == mine.since else { return await ear.stop() }
            begin()
            left = key
            let result = await Task.detached { Result { try core.listen(key: key, role: role, prompt: prompt) } }.value
            // Stopped meanwhile, and maybe another started: what the Mac says is about neither.
            guard on?.since == mine.since else { return }
            on?.key = try result.get()
            left = on?.key
            starting = false
        } catch {
            guard on?.since == mine.since else { return }
            left = nil
            await end()
            store.notice = words(error)
        }
    }

    /// Stops hearing at once, whatever the session's Mac says, and has it end the listening.
    func stop() async {
        guard let was = on, let core = store.listeningCore else { return await end() }
        // The last words first: ended, the Mac takes no more.
        await ear?.stop()
        ear = nil
        // This tells its Mac, not `settleLeft`.
        settling = true
        defer { settling = false }
        await end()
        let result = await Task.detached { Result { try core.stopListening(key: was.key) } }.value
        switch result {
        case .success: left = nil
        case .failure(let error):
            // Kept as left where its Mac is away, which is told once it's back.
            if store.reaches(was.key) { left = nil }
            store.notice = "This phone stopped listening. \(words(error))"
        }
    }

    // MARK: One its Mac still counts on

    /// The session that listens as its Mac has it, kept past the app: one iOS ended, or stopped here
    /// while that Mac was away, goes on there with nothing to hear until it's told.
    private var left: String? {
        get { UserDefaults.standard.string(forKey: "listening.left") }
        set { UserDefaults.standard.set(newValue, forKey: "listening.left") }
    }
    @ObservationIgnored private var settling = false

    /// Has the Mac end one that's left, once it's here.
    func settleLeft() {
        guard on == nil, !settling, let key = left, store.reaches(key) else { return }
        Task { await settleLeft(for: key) }
    }

    private func settleLeft(for key: String) async {
        guard on == nil, !settling, left == key, let core = store.listeningCore else { return }
        settling = true
        // It can have ended by itself since, which its Mac says as a refusal.
        _ = await Task.detached { try? core.stopListening(key: key) }.value
        if left == key { left = nil }
        settling = false
    }

    /// The app is open again, where iOS gives the microphone back.
    func cameToFront() {
        if lost != nil { ear?.resume() }
    }

    /// Nothing here listens any more.
    private func end() async {
        await ear?.stop()
        ear = nil
        (on, starting, to, held, saying, level, note) = (nil, false, nil, [], "", 0, nil)
        await Self.endActivities()
        store.listeningEnded()
    }

    // MARK: What the Mac asks

    /// A Mac asks for the ear, for one asked for here or to go on with it once it's back.
    func wanted(by mac: String, for listening: String, key: String) -> String? {
        guard var now = on, ear != nil, now.key == key || starting || to?.listening == listening else { return "This phone isn't listening for that session." }
        now.key = key
        (on, to) = (now, (mac, listening))
        send(held)
        return nil
    }

    /// A Mac has it stop, for good or until it asks again.
    func unwanted(_ listening: String, done: Bool) async {
        guard to?.listening == listening else { return }
        guard done else { return to = nil }
        // Asked by `stop`, it has let go of the ear already and ends the rest itself.
        guard ear != nil else { return }
        await ear?.stop()
        ear = nil
        left = nil
        await end()
    }

    /// Where its Mac says it stands, and what its session last said that was something.
    func stands(_ rows: [ListeningRow]) {
        guard on != nil, let to, let row = rows.first(where: { $0.listening == to.listening }) else { return }
        if on?.key != row.key {
            on?.key = row.key
            left = row.key
        }
        if note != row.problem, lost == nil { note = row.problem }
        if cue != row.cue { cue = row.cue }
    }

    // MARK: What's heard

    /// Why the microphone isn't heard now, which says more than the Mac can.
    @ObservationIgnored private var lost: String?

    private func heard(_ event: EarEvent) {
        guard on != nil else { return }
        switch event {
        case .partial(let text):
            if !text.isEmpty || saying.isEmpty == false { saying = text }
            guard text.isEmpty || Date.now.timeIntervalSince(sentPartial) > 0.15 else { return }
            sentPartial = .now
            hand(.partial(text: text))
        case .final(let text, let at, let until):
            said = text
            held.append(.final(text: text, at: at, until: until))
            send(held)
            showActivity()
        case .level(let level):
            self.level = level
            guard Date.now.timeIntervalSince(sentLevel) > 0.25 else { return }
            sentLevel = .now
            hand(.level(level: level))
        case .ready:
            (lost, note) = (nil, nil)
            hand(.ready)
            showActivity()
        case .waiting(let why): note = why
        case .lost(let why):
            (lost, note, saying, level) = (why, why, "", 0)
            hand(.lost(message: why))
            showActivity()
        }
    }

    /// Hands over what only matters now.
    private func hand(_ event: EarHeard) {
        guard let to, let core = store.listeningCore else { return }
        _ = core.heard(mac: to.mac, listening: to.listening, events: [event])
    }

    /// Hands over settled words, in order, keeping them while their Mac is away.
    private func send(_ events: [EarHeard]) {
        guard !events.isEmpty else { return }
        if let to, let core = store.listeningCore, core.heard(mac: to.mac, listening: to.listening, events: events) {
            held = []
        } else {
            held = Array(events.suffix(Self.heldMost))
        }
    }

    // MARK: On the lock screen

    private func begin() {
        guard ActivityAuthorizationInfo().areActivitiesEnabled, let on else { return }
        let row = store.row(on.key)
        let attributes = ListeningAttributes(title: row?.title ?? "A session", emoji: row?.emblem?.emoji, picture: LiveStatus.here(row?.emblem), what: on.role.doing, since: on.since)
        _ = try? Activity.request(attributes: attributes, content: Self.content(.init()))
    }

    /// Over Queue's own on the lock screen, and the one in the Dynamic Island: it's what goes on now,
    /// with the Stop you'd look for.
    nonisolated private static func content(_ state: ListeningAttributes.ContentState) -> ActivityContent<ListeningAttributes.ContentState> {
        .init(state: state, staleDate: nil, relevanceScore: 100)
    }

    // There's only ever one up, bar one left from a launch iOS ended.

    nonisolated private static func update(_ state: ListeningAttributes.ContentState) async {
        for one in Activity<ListeningAttributes>.activities { await one.update(content(state)) }
    }

    nonisolated static func endActivities() async {
        for one in Activity<ListeningAttributes>.activities { await one.end(nil, dismissalPolicy: .immediate) }
    }

    /// The last words said, now and then: iOS takes only so many changes.
    private func showActivity() {
        guard lost != nil || Date.now.timeIntervalSince(toldActivity) > 4 else { return }
        toldActivity = .now
        let state = ListeningAttributes.ContentState(said: String(said.suffix(160)), problem: lost)
        Task { await Self.update(state) }
    }
}

extension ListenRole {
    var title: String {
        switch self {
        case .talk: "Talk"
        case .notes: "Notes"
        case .coach: "Coach"
        case .requests: "Requests"
        case .custom: "Your own…"
        }
    }

    /// What it's for, in the menu.
    var hint: String {
        switch self {
        case .talk: "What you say goes to it as yours"
        case .notes: "Keeps notes of a meeting as it goes"
        case .coach: "A few short lines to glance at"
        case .requests: "A todo for each thing asked for"
        case .custom: "Tell it what to do with what it hears"
        }
    }

    var symbol: String {
        switch self {
        case .talk: "bubble.left.and.text.bubble.right"
        case .notes: "note.text"
        case .coach: "sparkles"
        case .requests: "checklist"
        case .custom: "pencil"
        }
    }

    /// What it's doing, while it listens.
    var doing: String {
        switch self {
        case .talk: "Talking"
        case .notes: "Taking notes"
        case .coach: "Coaching"
        case .requests: "Listening for requests"
        case .custom: "Listening"
        }
    }
}

/// Answers the Macs' asks for this phone's ear, on a thread of the core's which waits for it.
final class EarRelay: Ear, @unchecked Sendable {
    private let listening: @MainActor () -> Listening?

    init(_ listening: @escaping @MainActor () -> Listening?) { self.listening = listening }

    func start(mac: String, listening id: String, key: String, hints: [String]) -> String? {
        let listening = listening
        return DispatchQueue.main.sync { MainActor.assumeIsolated { listening()?.wanted(by: mac, for: id, key: key) ?? (listening() == nil ? "Codealong isn't open there." : nil) } }
    }

    func stop(listening id: String, done: Bool) {
        let listening = listening
        let over = DispatchSemaphore(value: 0)
        Task { @MainActor in
            await listening()?.unwanted(id, done: done)
            over.signal()
        }
        over.wait()
    }
}
