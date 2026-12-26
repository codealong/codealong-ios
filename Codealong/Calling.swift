import ActivityKit
import AVFoundation
import Observation
import SwiftUI

/// A call with a session or a bot: you talk with it out loud, both ways at once, hands free. The
/// phone has the line to the voice (the core's line.rs) and its sound (`CallSound.swift`), and its Mac
/// does the rest (calls.rs). One at a time. It goes on behind a locked screen, where a Live Activity
/// says so and hangs up.
@MainActor @Observable
final class Calling {
    /// The one going on, as it's shown.
    struct On: Equatable {
        /// What it was asked with: a session's key, or a bot's address (`botAddress`).
        let key: String
        let name: String
        /// When it was answered; none while it's being made.
        var since: Date?
    }

    /// What's said before the first, for you to go on or not.
    struct Ask: Identifiable {
        let id = UUID()
        let key: String
        let with: CallWith
        let title: String
    }

    private(set) var on: On?
    private(set) var call: CallRow?
    private(set) var line = LineState.connecting
    private(set) var muted = false
    /// Why the microphone can't be had for now.
    private(set) var lost: String?
    /// Its Mac is being asked who it would be with: which session's or bot's.
    private(set) var looking: String?
    var ask: Ask?

    /// One call, from its start to its end, whatever is begun after it.
    private final class One {
        let key: String
        let sound: any CallSounds
        var line: VoiceLine?
        /// Its Mac's name for it, once it's answered.
        var id = ""
        var following: Task<Void, Never>?
        var watching: Task<Void, Never>?
        /// When the line was lost, and when its Mac last said how the call stands.
        var down: Date?
        var heard = Date.now
        var over = false

        init(key: String, sound: any CallSounds) { (self.key, self.sound) = (key, sound) }
    }

    @ObservationIgnored private unowned let store: Store
    @ObservationIgnored private var one: One?
    @ObservationIgnored private var toldActivity = Date.distantPast

    /// How long nothing may get through before it's over. A Mac gives up on a phone it hasn't heard
    /// from after a minute (its call.rs).
    private static let downFor: TimeInterval = 30
    private static let awayFor: TimeInterval = 60

    init(store: Store) { self.store = store }

    /// What it's doing, in a few words.
    var says: String {
        if let lost { return lost }
        return callSays(phase: call?.phase ?? .connecting, waitsFor: call?.waitsFor, line: line, muted: muted)
    }

    // MARK: Starting and stopping

    /// Calls `key`, once you've been told where what you say goes: the first time, by `ask`.
    func start(_ key: String) async {
        guard one == nil, looking == nil else { return }
        guard !store.goingHandsFree else { return store.notice = "You're going through Queue hands-free, which has the microphone. Stop that first." }
        guard let core = store.listeningCore else { return }
        looking = key
        let plan = await Task.detached { Result { try core.callPlan(key: key) } }.value
        looking = nil
        do {
            let with = try plan.get()
            if told(with.audioGoesTo) { await dial(key, with) } else { ask = Ask(key: key, with: with, title: "Call \(with.name)?") }
        } catch {
            store.notice = words(error)
        }
    }

    /// Call, pressed for a test (`PRESS=call`) once its Mac takes one. With a recording to say
    /// (`CALL_SAYS`), what's said before the first is taken as read.
    func startForTest(_ key: String) async {
        for _ in 0..<30 where !store.canCall(key) { try? await Task.sleep(for: .milliseconds(500)) }
        await start(key)
        if ScriptedSound.scripted() != nil, let asked = ask {
            ask = nil
            await goOn(asked)
        }
    }

    /// You've read it, and go on.
    func goOn(_ asked: Ask) async {
        UserDefaults.standard.set(true, forKey: Self.toldKey(asked.with.audioGoesTo))
        await dial(asked.key, asked.with)
    }

    /// By where it goes, so another provider's is told too.
    private static func toldKey(_ goesTo: String) -> String { "callTold.\(goesTo)" }
    private func told(_ goesTo: String) -> Bool { UserDefaults.standard.bool(forKey: Self.toldKey(goesTo)) }

    private func dial(_ key: String, _ with: CallWith) async {
        guard one == nil, !store.goingHandsFree, let core = store.listeningCore else { return }
        let sound: any CallSounds = ScriptedSound.scripted().map { ScriptedSound($0) } ?? PhoneSound()
        let one = One(key: key, sound: sound)
        // From here the microphone is this call's: nothing else begins to hear while it's being made
        // (`Listening.start` and the rest look at `on`), nor does another call.
        self.one = one
        (on, call, line, muted, lost) = (On(key: key, name: with.name), nil, .connecting, false, nil)
        do {
            // One that's hearing is ended, since you've asked for this.
            while store.listening.on != nil, !one.over { await store.listening.stop() }
            if !one.over { await Dictation.stopAll() }
            await PhoneEar.gone()
            guard !one.over else { return }
            if ScriptedSound.scripted() == nil, !(await AVAudioApplication.requestRecordPermission()) {
                throw EarProblem(errorDescription: "Codealong can't use the microphone. Turn it on in Settings › Apps › Codealong.")
            }
            let relay = LineRelay(sound: sound) { [weak self, weak one] state in if let self, let one { stands(state, one) } }
            let line = try await Task.detached { try VoiceLine(on: relay) }.value
            guard !one.over else { return line.hangUp() }
            one.line = line
            let answered = try await Task.detached { try core.call(key: key, offer: line.offer()) }.value
            one.id = answered.call.id
            // Hung up while it was being answered: its Mac has it on.
            guard !one.over else { return tellEnd(one) }
            call = answered.call
            on?.since = .now
            try line.answered(answer: answered.sdp)
            // On before the line is up, so what you say first is heard.
            try sound.start(line) { [weak self, weak one] why in if let self, let one, one === self.one { lost = why } }
            sound.muted = muted
            // Before the card, which iOS takes its time over.
            follow(one, core)
            await showCard(with, one)
        } catch {
            guard !one.over else { return }
            end(one, why: nil)
            store.notice = words(error)
        }
    }

    func hangUp() {
        if let one { end(one, why: nil) }
    }

    func mute() {
        muted.toggle()
        one?.sound.muted = muted
        // You're there: a microphone that waits for that has it.
        if lost != nil { one?.sound.resume(byYou: true) }
    }

    /// Hang up on a card outside the app, of the call begun at `since`: whether that's the one on.
    func hangUpOutside(_ since: Date?) -> Bool {
        guard one != nil, let on, since.map({ began in on.since.map { abs(began.timeIntervalSince($0)) < 0.01 } ?? false }) ?? true else { return false }
        hangUp()
        return true
    }

    /// The app is open again, where iOS gives the microphone back.
    func cameToFront() {
        if lost != nil { one?.sound.resume(byYou: false) }
    }

    /// It's over: the microphone is off at once, whatever its Mac says.
    private func end(_ one: One, why: String?) {
        guard !one.over else { return }
        one.over = true
        one.following?.cancel()
        one.watching?.cancel()
        one.sound.stop()
        one.line?.hangUp()
        tellEnd(one)
        guard self.one === one else { return }
        self.one = nil
        (on, call, lost) = (nil, nil, nil)
        if let why { store.notice = callOverSays(why: why) }
        Task { await Self.endCards() }
        store.listeningEnded()
    }

    private func tellEnd(_ one: One) {
        guard !one.id.isEmpty, let core = store.listeningCore else { return }
        let (key, id) = (one.key, one.id)
        Task.detached { core.endCall(key: key, call: id) }
    }

    // MARK: How it stands

    /// Asks its Mac how it stands, all along: each answer comes once something has changed.
    private func follow(_ one: One, _ core: Core) {
        guard !one.over else { return }
        let (key, id) = (one.key, one.id)
        // By the clock, not by its answers: one that's asked for in vain takes its time to fail.
        one.heard = .now
        one.watching = Task { [weak self, weak one] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                guard let self, let one, !one.over else { return }
                if Date.now.timeIntervalSince(one.heard) > Self.awayFor { return end(one, why: "its Mac can't be reached") }
            }
        }
        one.following = Task { [weak self, weak one] in
            var seen: UInt64 = 0
            while !Task.isCancelled, one?.over == false {
                let from = seen
                let asked = await Task.detached { core.callNow(key: key, call: id, seen: from) }.value
                guard let self, let one, !one.over else { return }
                switch asked {
                case .stands(let now):
                    (seen, one.heard) = (now.change, .now)
                    if call != now { call = now }
                    showSaid(one)
                case .over(let why): return end(one, why: why ?? "it was hung up on its Mac")
                // The line to the voice is up all the same: it's asked again for a while.
                case .away: try? await Task.sleep(for: .seconds(1))
                }
                // Words come many times a second, and a screen needs only so many of them.
                try? await Task.sleep(for: .milliseconds(120))
            }
        }
    }

    private func stands(_ state: LineState, _ one: One) {
        guard !one.over else { return }
        line = state
        one.down = nil
        guard state == .lost || state == .over else { return }
        // There's nobody to hear you any more.
        if state == .over { one.sound.stop() }
        let since = Date.now
        one.down = since
        Task { [weak self, weak one] in
            // One the voice closed is over: its Mac has a moment to say why.
            try? await Task.sleep(for: .seconds(state == .over ? 2 : Self.downFor))
            if let self, let one, one.down == since { end(one, why: state == .over ? "the voice left" : "the connection was lost") }
        }
    }

    // MARK: On the lock screen

    private func showCard(_ with: CallWith, _ one: One) async {
        await Self.endCards()
        guard ActivityAuthorizationInfo().areActivitiesEnabled, !one.over, let since = on?.since else { return }
        let emblem = store.rows([one.key]).first?.emblem ?? store.bot(at: one.key)?.face
        let attributes = ListeningAttributes(title: with.name, emoji: emblem?.emoji, picture: LiveStatus.here(emblem), what: "On a call", since: since, call: true)
        _ = try? Activity.request(attributes: attributes, content: .init(state: .init(), staleDate: nil, relevanceScore: 100))
    }

    /// The last thing said, now and then: iOS takes only so many changes.
    private func showSaid(_ one: One) {
        guard self.one === one, Date.now.timeIntervalSince(toldActivity) > 4, let said = call?.captions.last?.text else { return }
        toldActivity = .now
        let state = ListeningAttributes.ContentState(said: String(said.suffix(160)), problem: lost)
        Task { await Self.update(state) }
    }

    nonisolated private static func update(_ state: ListeningAttributes.ContentState) async {
        for card in Activity<ListeningAttributes>.activities where card.attributes.call == true { await card.update(.init(state: state, staleDate: nil, relevanceScore: 100)) }
    }

    nonisolated private static func endCards() async {
        for card in Activity<ListeningAttributes>.activities where card.attributes.call == true { await card.end(nil, dismissalPolicy: .immediate) }
    }

    /// A card from a run of the app that iOS ended says it's on a call still.
    func tidy() {
        if one == nil { Task { await Self.endCards() } }
    }
}

/// What a line tells, handed on: the voice straight to the speaker, the rest to the app.
private final class LineRelay: Hearer, @unchecked Sendable {
    private let sound: any CallSounds
    private let on: @MainActor (LineState) -> Void

    init(sound: any CallSounds, on: @escaping @MainActor (LineState) -> Void) { (self.sound, self.on) = (sound, on) }

    func voice(packet: Data, missed: UInt32) { sound.voice(packet, missed: missed) }

    func stands(state: LineState) {
        let on = on
        // In the order they came, which tasks of their own needn't keep.
        DispatchQueue.main.async { MainActor.assumeIsolated { on(state) } }
    }
}
