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
    /// The one going on, as it's shown.
    struct On: Equatable {
        /// The session's key, which can change under it: one resumed as a copy goes on as that.
        var key: String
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

    /// Words that settled, as they're kept for a Mac that's away.
    private struct Words: Codable {
        var text: String
        var at: Int64
        var until: Int64
        var heard: EarHeard { .final(text: text, at: at, until: until) }
    }

    /// One listening, from its start to its end, whatever is begun after it.
    private final class One {
        /// Its session's Mac (`DeviceRow.key`), and its key here.
        let mac: String
        var key: String
        let role: ListenRole
        let since: Date
        var ear: (any Hears)?
        /// Its Mac's name for it, once that has asked for the ear.
        var id = ""
        /// Its Mac waits for what's heard. Not before it has asked, nor from when it's lost until it
        /// asks again.
        var asked = false
        /// That Mac is here and hasn't asked, since when: it does moments after it's back.
        var unasked: Date?
        /// Settled words that Mac hasn't got: hours of them, for a meeting with it asleep.
        var words: [Words] = []
        /// Some of them are in the file, for the next run of the app.
        var filed = false
        /// Why the microphone isn't heard now.
        var lost: String?
        /// It's ending, and has: nothing more is heard for it.
        var finish: Task<Void, Never>?
        var over = false

        init(mac: String, key: String, role: ListenRole, since: Date) { (self.mac, self.key, self.role, self.since) = (mac, key, role, since) }
    }

    /// One that's over here and not on its Mac yet: it goes on there with nothing to hear.
    private struct Owed: Codable {
        var mac: String
        var key: String
        /// Its Mac's name for it.
        var id: String
        var words: [Words]
    }

    @ObservationIgnored private unowned let store: Store
    @ObservationIgnored private var one: One?
    @ObservationIgnored private var owed: [Owed] = []
    /// `owed` has what was kept: not before the phone is first unlocked, when it can't be read.
    @ObservationIgnored private var loaded = false
    /// Each being told of now, by its Mac's name for it, and since when that Mac has been back
    /// without asking for its last words.
    @ObservationIgnored private var settling: [String: Task<Bool, Never>] = [:]
    @ObservationIgnored private var back: [String: Date] = [:]
    /// The sessions whose Macs have been asked to begin one and haven't answered.
    @ObservationIgnored private var asking: Set<String> = []

    /// How long a listening goes on at the most, as its Mac has it (listen.rs).
    private static let longest: TimeInterval = 8 * 60 * 60
    /// How long a Mac that's back is waited for to ask again.
    private static let asksWithin: TimeInterval = 45
    @ObservationIgnored private var sentPartial = Date.distantPast
    @ObservationIgnored private var sentLevel = Date.distantPast
    @ObservationIgnored private var toldActivity = Date.distantPast

    init(store: Store) { self.store = store }

    // MARK: Starting and stopping

    /// Has session `key` listen. The microphone comes on first, so nothing said meanwhile is missed.
    func start(_ key: String, as role: ListenRole, prompt: String = "") async {
        guard !store.goingHandsFree else { return store.notice = "You're going through Queue hands-free, which has the microphone. Stop that first." }
        guard store.calling.on == nil else { return store.notice = "You're on a call, which has the microphone. Hang up first." }
        if let before = one {
            await finish(before)
            Task { await tell(before) }
        }
        load()
        // Its Mac has one listening for a session at a time: the last one's to be over there first.
        for last in owed where last.key == key { _ = await settle(last.id) }
        guard !asking.contains(key), !owed.contains(where: { $0.key == key }) else {
            return store.notice = "The last thing it heard is still on its way to its Mac. Try again in a moment."
        }
        guard one == nil, !store.goingHandsFree, store.calling.on == nil, let core = store.listeningCore, let row = store.rows([key]).first else { return }
        let one = One(mac: row.device, key: key, role: role, since: .now)
        self.one = one
        (on, starting, finishing, saying, said, level, note, cue) = (On(key: key, role: role, since: one.since), true, false, "", "", 0, nil, nil)
        let ear: any Hears = ScriptedEar.scripted().map { ScriptedEar($0) } ?? PhoneEar()
        one.ear = ear
        do {
            try await ear.start(hints: store.listeningHints(key)) { [weak self, weak one] event in
                if let self, let one, !one.over { heard(event, for: one) }
            }
            // Stopped as it came on: there's nothing its Mac was asked.
            guard one.finish == nil else { return await ear.stop() }
            await showCard(row, one)
            guard one.finish == nil else { return }
            asking.insert(key)
            let begun = await Task.detached { Result { try core.listen(key: key, role: role, prompt: prompt) } }.value
            asking.remove(key)
            let now = try begun.get()
            (one.id, one.key) = (now.listening, now.key)
            // Stopped before its Mac said it had begun.
            if one.finish != nil {
                await finish(one)
                owe(one)
                return await tell(one)
            }
            on?.key = now.key
            starting = false
            save()
        } catch {
            guard one.finish == nil else { return }
            await finish(one)
            store.notice = words(error)
            // It may have begun there all the same, where its Mac took too long to say so.
            await tell(one)
        }
    }

    /// Turns the microphone off at once, whatever the session's Mac says, and has that Mac end the
    /// listening once it has the last words.
    func stop(saying why: String? = nil) async {
        guard let one else { return }
        await finish(one)
        await tell(one)
        let away = owed.contains { $0.id == one.id } && !store.isHere(one.mac) ? "This phone stopped listening. Its Mac is told once it's back." : nil
        if let said = why ?? away { store.notice = said }
    }

    /// Nothing more is heard for `one`, once its last words are in. Asked twice, both wait for that.
    private func finish(_ one: One) async {
        if let finish = one.finish { return await finish.value }
        let finish = Task {
            if self.one === one { finishing = true }
            await one.ear?.stop()
            (one.ear, one.over) = (nil, true)
            // At once, so the session isn't begun again before its Mac has this one over.
            owe(one)
            guard self.one === one else { return }
            self.one = nil
            (on, starting, finishing, saying, level, note) = (nil, false, false, "", 0, nil)
            await Self.endCards()
            store.listeningEnded()
        }
        one.finish = finish
        await finish.value
    }

    /// Has the Mac of `one`, finished here, end it.
    private func tell(_ one: One) async {
        if !one.id.isEmpty { _ = await settle(one.id) }
    }

    /// `one` is over here, and its Mac is to be told. One it never named never began there, or its
    /// name comes with that Mac's answer (`start`).
    private func owe(_ one: One) {
        guard !one.id.isEmpty, !owed.contains(where: { $0.id == one.id }) else { return }
        owed.append(Owed(mac: one.mac, key: one.key, id: one.id, words: one.words))
        // Its Mac asks for the ear to be handed them, which a start that failed took back.
        if !one.words.isEmpty { store.listeningCore?.lendAgain(key: one.key, listening: one.id) }
        one.words = []
        save()
    }

    /// Stop on a card outside the app: of `since`'s listening, not one begun after. iOS may have run
    /// the app for nothing else, with the Mac of one its last run left still to be told.
    func stopOutside(_ since: Date?) async {
        if let one, since.map({ abs($0.timeIntervalSince(one.since)) < 0.01 }) ?? true { await stop() } else if one == nil { await Self.endCards() }
        guard !owed.isEmpty, await store.reachBehind() else { return }
        for last in owed { _ = await settle(last.id) }
    }

    /// A card from a run of the app that iOS ended says it listens still.
    func tidy() {
        if one == nil { Task { await Self.endCards() } }
    }

    // MARK: What its Mac isn't told yet

    /// Tells the Macs that are here of the listenings over since they last were.
    func settleOwed() {
        load()
        for last in owed where settling[last.id] == nil {
            // Unlinked, it isn't to be told anything.
            guard store.devices.contains(where: { $0.key == last.mac }) else {
                forget(last.id)
                continue
            }
            // Away again, it has as long to ask once it's back.
            if store.takesOrders(last.mac) { Task { await settle(last.id) } } else { back[last.id] = nil }
        }
    }

    /// Hands over the last words of one that's over and has its Mac end it: whether that Mac knows.
    private func settle(_ id: String) async -> Bool {
        if let going = settling[id] { return await going.value }
        let task = Task { await settleNow(id) }
        settling[id] = task
        let knows = await task.value
        settling[id] = nil
        return knows
    }

    private func settleNow(_ id: String) async -> Bool {
        guard let core = store.listeningCore, let last = owed.first(where: { $0.id == id }) else { return true }
        // One that doesn't let this phone act is told once it does.
        guard store.takesOrders(last.mac) else { return false }
        if !last.words.isEmpty {
            let left = Self.hand(last.words, to: last.mac, id, core)
            if let i = owed.firstIndex(where: { $0.id == id }) { owed[i].words = left }
            save()
            // They go once that Mac, back a moment ago, asks for the ear again (`wanted`), if it does.
            if !left.isEmpty {
                let since = back[id] ?? .now
                if back[id] == nil {
                    back[id] = since
                    Task {
                        try? await Task.sleep(for: .seconds(Self.asksWithin + 1))
                        settleOwed()
                    }
                }
                guard Date.now.timeIntervalSince(since) > Self.asksWithin else { return false }
            }
        }
        guard await Task.detached(operation: { core.endListening(key: last.key, listening: id) }).value else { return false }
        forget(id)
        return true
    }

    private func forget(_ id: String) {
        owed.removeAll { $0.id == id }
        back[id] = nil
        save()
    }

    /// What's owed, and the one going on, which iOS can end the app in the middle of: with the words
    /// its Mac hasn't got.
    private func save() {
        guard loaded else { return }
        var all = owed
        if let one, !one.id.isEmpty, !all.contains(where: { $0.id == one.id }) {
            all.append(Owed(mac: one.mac, key: one.key, id: one.id, words: one.words))
            one.filed = !one.words.isEmpty
        }
        guard !all.isEmpty else { return void(try? FileManager.default.removeItem(at: Self.file)) }
        try? PropertyListEncoder().encode(all).write(to: Self.file, options: AppGroup.writing)
    }

    /// Takes up what a run of the app before this one left.
    private func load() {
        guard !loaded, let core = store.listeningCore else { return }
        if FileManager.default.fileExists(atPath: Self.file.path) {
            guard let data = try? Data(contentsOf: Self.file) else { return }
            let kept = (try? PropertyListDecoder().decode([Owed].self, from: data)) ?? []
            owed = kept.filter { last in !owed.contains { $0.id == last.id } } + owed
            // Its Mac asks for the ear once it's back, and is handed the words then.
            for last in kept where !last.words.isEmpty { core.lendAgain(key: last.key, listening: last.id) }
        }
        loaded = true
    }

    private static let file = URL.applicationSupportDirectory.appending(path: "listening.plist", directoryHint: .notDirectory)

    // MARK: What the Mac asks

    /// A Mac asks for the ear, for one asked for here or to go on with it once it's back.
    func wanted(by mac: String, for id: String, key: String) -> String? {
        // One that ended here with words it hasn't got: they're handed over, and it's told.
        if let last = owed.first(where: { $0.id == id }) {
            guard !last.words.isEmpty else { return "This phone isn't listening for that session any more." }
            Task { await settle(id) }
            return nil
        }
        // The one going on, or the one being begun there, which it names now: not another begun on
        // that Mac a moment before and stopped.
        guard let one, one.finish == nil, one.mac == mac, one.id == id || (one.id.isEmpty && one.key == key) else { return "This phone isn't listening for that session." }
        (one.id, one.key, one.asked, one.unasked) = (id, key, true, nil)
        on?.key = key
        save()
        // Sent once it has heard that this hears: how the microphone is, then what was said meanwhile.
        Task {
            hand(one.lost.map { .lost(message: $0) } ?? .ready, for: one)
            flush(one)
        }
        return nil
    }

    /// A Mac has it stop, for good or until it asks again.
    func unwanted(_ id: String, done: Bool) async {
        guard let one, one.id == id else {
            if done { forget(id) }
            return
        }
        guard done else { return one.asked = false }
        // Ended there: its last words are heard out, and there's nothing to tell.
        await finish(one)
        forget(id)
    }

    /// Where its Mac says it stands, and what its session last said that was something.
    func stands(_ rows: [ListeningRow]) {
        guard let one, one.finish == nil else { return }
        // Unlinked, it's no Mac of yours any more, and nothing more is heard for it.
        guard store.devices.contains(where: { $0.key == one.mac }) else {
            return void(Task {
                await finish(one)
                forget(one.id)
            })
        }
        beat(one)
        guard let row = rows.first(where: { $0.listening == one.id }) else { return }
        if one.key != row.key {
            one.key = row.key
            on?.key = row.key
            save()
        }
        if note != row.problem, one.lost == nil { note = row.problem }
        if cue != row.cue { cue = row.cue }
    }

    /// Looks whether it should go on, as often as there's anything to hear.
    private func beat(_ one: One) {
        guard !starting, one.finish == nil else { return }
        if Date.now.timeIntervalSince(one.since) > Self.longest { return void(Task { await stop(saying: "This phone stopped listening after eight hours.") }) }
        guard !one.asked, store.isHere(one.mac) else { return one.unasked = nil }
        let since = one.unasked ?? .now
        one.unasked = since
        // It ended there while the two were apart, by itself or from its window.
        if Date.now.timeIntervalSince(since) > Self.asksWithin { Task { await stop(saying: "The listening ended on its Mac while it was away, so this phone stopped too.") } }
    }

    // MARK: What's heard

    /// The app is open again, where iOS gives the microphone back.
    func cameToFront() {
        if one?.lost != nil { one?.ear?.resume() }
    }

    private func heard(_ event: EarEvent, for one: One) {
        switch event {
        case .partial(let text):
            if saying != text { saying = text }
            guard text.isEmpty || Date.now.timeIntervalSince(sentPartial) > 0.15 else { return }
            sentPartial = .now
            hand(.partial(text: text), for: one)
        case .final(let text, let at, let until):
            said = text
            one.words.append(Words(text: text, at: at, until: until))
            flush(one)
            showSaid(one)
        case .level(let level):
            self.level = level
            guard Date.now.timeIntervalSince(sentLevel) > 0.25 else { return }
            sentLevel = .now
            hand(.level(level: level), for: one)
            beat(one)
        case .ready:
            // The words' model is loaded, which says nothing of the microphone.
            guard one.lost == nil else { return }
            note = nil
            hand(.ready, for: one)
        case .back:
            (one.lost, note) = (nil, nil)
            hand(.ready, for: one)
            showSaid(one, now: true)
        case .waiting(let why): if one.lost == nil { note = why }
        case .lost(let why):
            (one.lost, note, saying, level) = (why, why, "", 0)
            hand(.lost(message: why), for: one)
            showSaid(one, now: true)
        case .broken(let why): Task { await stop(saying: "This phone stopped listening. \(why)") }
        }
    }

    /// Hands over what only matters now.
    private func hand(_ event: EarHeard, for one: One) {
        guard one.asked, let core = store.listeningCore else { return }
        if !core.heard(mac: one.mac, listening: one.id, events: [event]) { one.asked = false }
    }

    /// Hands over settled words, in order, and keeps the ones that don't go until its Mac has asked
    /// for the ear again: on a connection made since it did, it would drop them.
    private func flush(_ one: One) {
        guard !one.words.isEmpty else { return }
        if one.asked, let core = store.listeningCore {
            one.words = Self.hand(one.words, to: one.mac, one.id, core)
            if !one.words.isEmpty { one.asked = false }
            // There's nothing of it in the file to take out.
            if one.words.isEmpty, !one.filed { return }
        }
        save()
    }

    /// A few hundred at a time, since a message holds only so much: the ones that didn't go.
    private static func hand(_ words: [Words], to mac: String, _ id: String, _ core: Core) -> [Words] {
        var left = words[...]
        while !left.isEmpty, core.heard(mac: mac, listening: id, events: left.prefix(200).map(\.heard)) { left = left.dropFirst(200) }
        return Array(left)
    }

    // MARK: On the lock screen

    private func showCard(_ row: SessionRow, _ one: One) async {
        // Only ever one, whatever a run of the app that iOS ended left.
        await Self.endCards()
        guard ActivityAuthorizationInfo().areActivitiesEnabled, one.finish == nil else { return }
        let attributes = ListeningAttributes(title: row.title, emoji: row.emblem?.emoji, picture: LiveStatus.here(row.emblem), what: one.role.doing, since: one.since)
        _ = try? Activity.request(attributes: attributes, content: Self.content(.init()))
    }

    /// Over Queue's own on the lock screen, and the one in the Dynamic Island: it's what goes on now,
    /// with the Stop you'd look for.
    nonisolated private static func content(_ state: ListeningAttributes.ContentState) -> ActivityContent<ListeningAttributes.ContentState> {
        .init(state: state, staleDate: nil, relevanceScore: 100)
    }

    nonisolated private static func update(_ state: ListeningAttributes.ContentState) async {
        for card in Activity<ListeningAttributes>.activities where card.attributes.call != true { await card.update(content(state)) }
    }

    nonisolated private static func endCards() async {
        for card in Activity<ListeningAttributes>.activities where card.attributes.call != true { await card.end(nil, dismissalPolicy: .immediate) }
    }

    /// The last words said, now and then: iOS takes only so many changes. What it can't hear, and
    /// that it does again, at once.
    private func showSaid(_ one: One, now: Bool = false) {
        guard self.one === one, now || Date.now.timeIntervalSince(toldActivity) > 4 else { return }
        toldActivity = .now
        let state = ListeningAttributes.ContentState(said: String(said.suffix(160)), problem: one.lost)
        Task { await Self.update(state) }
    }
}

private func void<T>(_: T) {}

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
