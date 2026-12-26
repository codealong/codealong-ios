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
        /// Its Mac (`DeviceRow.key`).
        let mac: String
        let role: ListenRole
        let since: Date
    }

    private(set) var on: On?
    /// It's being set up: hearing already, with its Mac still to say yes.
    private(set) var starting = false
    /// The microphone is off, and the last words are on their way.
    private(set) var finishing = false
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
    /// Its Mac's name for the listening, from when it first asked.
    @ObservationIgnored private var listening = ""
    /// Its Mac is here and hasn't asked for the ear, since when: it does moments after it's back.
    @ObservationIgnored private var unasked: Date?
    /// Settled words not handed over yet, kept for when there's somewhere for them to go: hours of
    /// them, for a meeting with the Mac asleep.
    @ObservationIgnored private var held: [EarHeard] = []
    private static let heldMost = 20_000
    /// How long a listening goes on at the most, as its Mac has it (listen.rs).
    private static let longest: TimeInterval = 8 * 60 * 60
    /// How long a Mac that's back is waited for to ask again.
    private static let asksWithin: TimeInterval = 45
    @ObservationIgnored private var sentPartial = Date.distantPast
    @ObservationIgnored private var sentLevel = Date.distantPast
    @ObservationIgnored private var toldActivity = Date.distantPast

    init(store: Store) { self.store = store }

    /// Has session `key` listen. The microphone comes on first, so nothing said meanwhile is missed.
    func start(_ key: String, as role: ListenRole, prompt: String = "") async {
        guard !store.goingHandsFree else { return store.notice = "You're going through Queue hands-free, which has the microphone. Stop that first." }
        if on != nil { await stop() }
        // One its Mac still counts on would have it say the session is listening already.
        for one in owed where one.key == key { await settle(one) }
        guard let core = store.listeningCore, let row = store.rows([key]).first, on == nil else { return }
        let mine = On(key: key, mac: row.device, role: role, since: .now)
        (on, starting, saying, said, note, lost, held) = (mine, true, "", "", nil, nil, [])
        (cue, listening, unasked) = (nil, "", nil)
        let ear: any Hears = ScriptedEar.scripted().map { ScriptedEar($0) } ?? PhoneEar()
        self.ear = ear
        // Whether it's this one still: it can be stopped while it starts, and another begun.
        let current = { [weak self] in self?.on?.since == mine.since && self?.finishing == false }
        do {
            try await ear.start(hints: store.listeningHints(key)) { [weak self] event in
                guard self?.on?.since == mine.since else { return }
                self?.heard(event)
            }
            guard current() else { return await ear.stop() }
            await begin()
            let result = await Task.detached { Result { try core.listen(key: key, role: role, prompt: prompt) } }.value
            guard current() else { return }
            on?.key = try result.get()
            starting = false
        } catch {
            guard current() else { return }
            self.ear = nil
            await ear.stop()
            guard on?.since == mine.since else { return }
            // It may have begun there all the same, where its Mac took too long to say so.
            if !listening.isEmpty { owe(Owed(mac: mine.mac, key: key, listening: listening)) }
            end()
            store.notice = words(error)
        }
    }

    @ObservationIgnored private var stopping: Task<Void, Never>?

    /// Turns the microphone off at once, whatever the session's Mac says, and has it end the
    /// listening once the last words are there.
    func stop() async {
        if let stopping { return await stopping.value }
        let task = Task { await stopNow() }
        stopping = task
        await task.value
        stopping = nil
    }

    private func stopNow() async {
        guard let was = on else { return end() }
        finishing = true
        let ear = ear
        self.ear = nil
        await ear?.stop()
        guard on?.since == was.since else { return }
        let one = Owed(mac: was.mac, key: on?.key ?? was.key, listening: listening)
        // What its Mac hasn't got yet goes before it's told: kept, where it's away.
        if !held.isEmpty { unheard[one.listening] = held }
        owe(one)
        end()
        if let why = await settle(one) { store.notice = "This phone stopped listening. \(why)" }
    }

    /// Nothing here listens any more.
    private func end() {
        (on, starting, finishing, to, held, saying, level, note, unasked) = (nil, false, false, nil, [], "", 0, nil, nil)
        Task { await Self.endActivities() }
        store.listeningEnded()
    }

    // MARK: What its Mac still counts on

    /// A listening over here that its Mac hasn't been told of: it goes on there with nothing to hear.
    private struct Owed: Codable, Hashable {
        /// The session's Mac (`DeviceRow.key`) and its key here.
        var mac: String
        var key: String
        /// The Mac's name for it; empty where it never gave one.
        var listening: String
    }

    /// Kept past the app, which iOS can end while it listens.
    @ObservationIgnored private var owed: [Owed] = {
        UserDefaults.standard.data(forKey: "listening.owed").flatMap { try? JSONDecoder().decode([Owed].self, from: $0) } ?? []
    }() {
        didSet { UserDefaults.standard.set(try? JSONEncoder().encode(owed), forKey: "listening.owed") }
    }
    /// The last words of each that its Mac hasn't got, by its name for it, and since when that Mac
    /// has been back without asking for them.
    @ObservationIgnored private var unheard: [String: [EarHeard]] = [:]
    @ObservationIgnored private var back: [String: Date] = [:]
    @ObservationIgnored private var settling: Set<Owed> = []

    private func owe(_ one: Owed) {
        if !owed.contains(one) { owed.append(one) }
    }

    private func settled(_ one: Owed) {
        owed.removeAll { $0 == one }
        unheard[one.listening] = nil
        back[one.listening] = nil
    }

    /// Tells the Macs that are here of the listenings over since they last were.
    func settleOwed() {
        for one in owed where one.listening != listening || on == nil {
            // Unlinked, it isn't to be told anything.
            guard store.devices.contains(where: { $0.key == one.mac }) else {
                settled(one)
                continue
            }
            guard !settling.contains(one), store.reaches(one.key) else { continue }
            Task { await settle(one) }
        }
    }

    /// Hands over what's left of a listening that's over, and has its Mac end it: why it hasn't, in
    /// a sentence, where that Mac is to be told later.
    @discardableResult
    private func settle(_ one: Owed) async -> String? {
        guard let core = store.listeningCore, !settling.contains(one) else { return nil }
        guard store.reaches(one.key) else { return "Its Mac is told once it's here." }
        if let left = unheard[one.listening], !left.isEmpty {
            if Self.hand(left, to: one.mac, one.listening, core) {
                unheard[one.listening] = nil
            } else {
                // They go once that Mac, back a moment ago, asks for the ear again (`wanted`), if it does.
                let since = back[one.listening] ?? .now
                if back[one.listening] == nil {
                    Task {
                        try? await Task.sleep(for: .seconds(Self.asksWithin + 1))
                        settleOwed()
                    }
                }
                back[one.listening] = since
                guard Date.now.timeIntervalSince(since) > Self.asksWithin else { return nil }
            }
        }
        settling.insert(one)
        defer { settling.remove(one) }
        let result = await Task.detached { Result { try core.endListening(key: one.key, listening: one.listening) } }.value
        // Ended there by itself since, it says so, and that's as good. Away again, it's told later.
        if case .failure = result, !store.reaches(one.key) { return "Its Mac is told once it's back." }
        settled(one)
        return nil
    }

    /// Stop was pressed outside the app, which iOS may have run for nothing else: the Mac of one the
    /// last run of it left is told.
    func stopOutside() async {
        await stop()
        guard !owed.isEmpty, await store.reachBehind() else { return }
        for one in owed { await settle(one) }
    }

    /// A card on the lock screen from a run of the app that iOS ended says it listens still.
    func tidy() {
        if on == nil { Task { await Self.endActivities() } }
    }

    // MARK: What the Mac asks

    /// A Mac asks for the ear, for one asked for here or to go on with it once it's back.
    func wanted(by mac: String, for id: String, key: String) -> String? {
        if var now = on, !finishing, ear != nil, now.key == key || starting || listening == id {
            now.key = key
            (on, to, listening, unasked) = (now, (mac, id), id, nil)
            // From here on that Mac counts on it.
            owe(Owed(mac: now.mac, key: key, listening: id))
            owed.removeAll { $0.listening == id && $0.key != key }
            // Sent once it has heard that this does.
            Task { send([]) }
            return nil
        }
        // One that ended here with words it hasn't got: they're handed over, and it's told.
        if let one = owed.first(where: { $0.listening == id }), unheard[id]?.isEmpty == false {
            Task { await settle(one) }
            return nil
        }
        return "This phone isn't listening for that session."
    }

    /// A Mac has it stop, for good or until it asks again.
    func unwanted(_ id: String, done: Bool) async {
        if done { owed.removeAll { $0.listening == id && ($0.listening != listening || on == nil) } }
        guard on != nil, listening == id else { return }
        guard done else { return to = nil }
        owed.removeAll { $0.listening == id }
        // Asked by `stop`, it has let go of the ear already and ends the rest itself.
        guard !finishing, let ear else { return }
        self.ear = nil
        finishing = true
        await ear.stop()
        end()
    }

    /// Where its Mac says it stands, and what its session last said that was something.
    func stands(_ rows: [ListeningRow]) {
        guard let now = on else { return }
        // Unlinked, it's no Mac of yours any more, and nothing more is heard for it.
        guard store.devices.contains(where: { $0.key == now.mac }) else {
            owed.removeAll { $0.listening == listening }
            let ear = ear
            self.ear = nil
            Task { await ear?.stop() }
            return end()
        }
        beat()
        guard let to, let row = rows.first(where: { $0.listening == to.listening }) else { return }
        if now.key != row.key {
            on?.key = row.key
            owed.removeAll { $0.listening == to.listening }
            owe(Owed(mac: now.mac, key: row.key, listening: to.listening))
        }
        if note != row.problem, lost == nil { note = row.problem }
        if cue != row.cue { cue = row.cue }
    }

    /// Looks whether it should go on, as often as there's anything to hear.
    private func beat() {
        guard let now = on, !starting, !finishing else { return }
        if Date.now.timeIntervalSince(now.since) > Self.longest {
            Task {
                await stop()
                store.notice = "This phone stopped listening after eight hours."
            }
        } else if to == nil, store.reaches(now.key) {
            let since = unasked ?? .now
            unasked = since
            // It ended there while the two were apart, by itself or from its window.
            guard Date.now.timeIntervalSince(since) > Self.asksWithin else { return }
            Task {
                await stop()
                store.notice = "The listening ended on its Mac while it was away, so this phone stopped too."
            }
        } else {
            unasked = nil
        }
    }

    // MARK: What's heard

    /// Why the microphone isn't heard now, which says more than the Mac can.
    @ObservationIgnored private var lost: String?

    /// The app is open again, where iOS gives the microphone back.
    func cameToFront() {
        if lost != nil { ear?.resume() }
    }

    private func heard(_ event: EarEvent) {
        guard on != nil else { return }
        switch event {
        case .partial(let text):
            if saying != text { saying = text }
            guard text.isEmpty || Date.now.timeIntervalSince(sentPartial) > 0.15 else { return }
            sentPartial = .now
            hand(.partial(text: text))
        case .final(let text, let at, let until):
            said = text
            send([.final(text: text, at: at, until: until)])
            showActivity()
        case .level(let level):
            self.level = level
            guard Date.now.timeIntervalSince(sentLevel) > 0.25 else { return }
            sentLevel = .now
            hand(.level(level: level))
            beat()
        case .ready:
            let was = lost != nil
            (lost, note) = (nil, nil)
            hand(.ready)
            showActivity(now: was)
        case .waiting(let why): note = why
        case .lost(let why):
            (lost, note, saying, level) = (why, why, "", 0)
            hand(.lost(message: why))
            showActivity(now: true)
        case .broken(let why):
            Task {
                await stop()
                store.notice = "This phone stopped listening. \(why)"
            }
        }
    }

    /// Hands over what only matters now.
    private func hand(_ event: EarHeard) {
        guard let to, let core = store.listeningCore else { return }
        if !core.heard(mac: to.mac, listening: to.listening, events: [event]) { self.to = nil }
    }

    /// Hands over settled words, in order, keeping them until its Mac has asked for the ear: on a
    /// connection made since it did, it would drop them.
    private func send(_ events: [EarHeard]) {
        held = Array((held + events).suffix(Self.heldMost))
        guard !held.isEmpty, let to, let core = store.listeningCore else { return }
        if Self.hand(held, to: to.mac, to.listening, core) { held = [] } else { self.to = nil }
    }

    /// A few hundred at a time: a message holds only so much.
    private static func hand(_ events: [EarHeard], to mac: String, _ listening: String, _ core: Core) -> Bool {
        stride(from: 0, to: events.count, by: 200).allSatisfy { core.heard(mac: mac, listening: listening, events: Array(events[$0..<min($0 + 200, events.count)])) }
    }

    // MARK: On the lock screen

    private func begin() async {
        // Only ever one, whatever a run of the app that iOS ended left.
        await Self.endActivities()
        guard ActivityAuthorizationInfo().areActivitiesEnabled, let on else { return }
        let row = store.rows([on.key]).first
        let attributes = ListeningAttributes(title: row?.title ?? "A session", emoji: row?.emblem?.emoji, picture: LiveStatus.here(row?.emblem), what: on.role.doing, since: on.since)
        _ = try? Activity.request(attributes: attributes, content: Self.content(.init()))
    }

    /// Over Queue's own on the lock screen, and the one in the Dynamic Island: it's what goes on now,
    /// with the Stop you'd look for.
    nonisolated private static func content(_ state: ListeningAttributes.ContentState) -> ActivityContent<ListeningAttributes.ContentState> {
        .init(state: state, staleDate: nil, relevanceScore: 100)
    }

    nonisolated private static func update(_ state: ListeningAttributes.ContentState) async {
        for one in Activity<ListeningAttributes>.activities { await one.update(content(state)) }
    }

    nonisolated private static func endActivities() async {
        for one in Activity<ListeningAttributes>.activities { await one.end(nil, dismissalPolicy: .immediate) }
    }

    /// The last words said, now and then: iOS takes only so many changes. What it can't hear, and
    /// that it does again, at once.
    private func showActivity(now: Bool = false) {
        guard now || Date.now.timeIntervalSince(toldActivity) > 4 else { return }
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
