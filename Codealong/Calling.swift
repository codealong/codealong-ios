import ActivityKit
import AVFoundation
import Observation
import SwiftUI

/// A call, which people read as “Talk” everywhere: you talk with a session, a bot, or all that waits
/// on you, out loud, both ways at once, hands free. The phone has the line to the voice (the core's
/// line.rs) and its sound (`CallSound.swift`), and its Mac does the rest (calls.rs). One at a time. It
/// goes on behind a locked screen, where a Live Activity says so, ends it, and stops what a talk with
/// the queue is about to do.
@MainActor @Observable
final class Calling {
    /// The one going on, as it's shown.
    struct On: Equatable {
        /// What it was asked with: a session's key, a bot's address (`botAddress`), or the queue's
        /// (`talkWithQueue`).
        let key: String
        let name: String
        /// It's with all that waits on you (`TalkView`).
        var queue: Bool { isQueueTalk(key: key) }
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
    /// When `call` was read, by which what's left of an act's time is known.
    private(set) var callAt = Date.now
    /// Its page over the app, for a talk with the queue.
    var showing = false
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

        var queue: Bool { isQueueTalk(key: key) }

        init(key: String, sound: any CallSounds) { (self.key, self.sound) = (key, sound) }
    }

    @ObservationIgnored private unowned let store: Store
    @ObservationIgnored private var one: One?
    @ObservationIgnored private var toldActivity = Date.distantPast
    @ObservationIgnored private var toldActs: [ListeningAttributes.Act] = []
    /// How many of your askings to see the one it's on have been answered with its page.
    @ObservationIgnored private var opened: UInt32 = 0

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
        await start(looking: key) { core in QueueWith(key: key, with: try core.callPlan(key: key)) }
    }

    /// Talks with all that waits on you in `projects` (none: everywhere), on the first of your Macs that
    /// can. Asked from outside the app, they may still be connecting.
    func startWithQueue(_ projects: [String]) async {
        if let on {
            if on.queue { showing = true } else { store.notice = "You're talking with \(on.name). End that first." }
            return
        }
        guard one == nil, looking == nil else { return }
        looking = Self.queueKey
        for _ in 0..<40 where !store.devices.isEmpty && !store.devices.contains(where: \.online) { try? await Task.sleep(for: .milliseconds(250)) }
        looking = nil
        await start(looking: Self.queueKey) { core in try core.talkWithQueue(projects: projects) }
    }

    /// `looking`, while it's the queue that's looked for: which Mac's isn't known yet.
    static let queueKey = "queue"

    private func start(looking key: String, _ plan: @escaping @Sendable (Core) throws -> QueueWith) async {
        guard one == nil, looking == nil, let core = store.listeningCore else { return }
        looking = key
        let found = await Task.detached { Result { try plan(core) } }.value
        looking = nil
        // One that began to hear while its Mac was asked keeps the microphone: a session you ask to talk
        // with takes it over, being the one you're on.
        if key == Self.queueKey, store.listening.on != nil { return store.notice = "A session is listening through this phone. Stop that first." }
        do {
            let (key, with) = (try found.get().key, try found.get().with)
            if told(key, with) { await dial(key, with) } else { ask = Ask(key: key, with: with, title: "Talk with \(isQueueTalk(key: key) ? "your queue" : with.name)?") }
        } catch {
            store.notice = words(error)
        }
    }

    /// Talk, pressed for a test (`PRESS=call`) once its Mac takes one. With a recording to say
    /// (`CALL_SAYS`), what's said before the first is taken as read.
    func startForTest(_ key: String) async {
        for _ in 0..<30 where !store.canCall(key) { try? await Task.sleep(for: .milliseconds(500)) }
        await start(key)
        await goOnForTest()
    }

    /// And with the queue (`OPEN=talk`).
    func startWithQueueForTest() async {
        await startWithQueue([])
        await goOnForTest()
    }

    /// A talk with the queue as it looks partway, on the first of what waits, for a look at its page, the
    /// list's pill (`OPEN=talk:shown`, `talk:aside` with the page put away) and the lock screen's card:
    /// nobody is on the line.
    func showForTest(_ first: Waiting?, page: Bool) {
        #if DEBUG
        guard one == nil, let first else { return }
        let act = TalkAct(id: "a1", label: "Merge #409, Retry webhooks once", forMs: 60_000, leftMs: 45_000, held: false)
        let said = [CallCaption(mine: false, text: "\(first.title). It's ready to merge: its checks pass.", saying: false), CallCaption(mine: true, text: "Merge it", saying: false), CallCaption(mine: false, text: "Merging it. Say cancel to stop it.", saying: true)]
        on = On(key: "@test:queue", name: "Your queue", since: .now.addingTimeInterval(-94))
        (line, callAt) = (.up, .now)
        call = CallRow(id: "", name: "Your queue", phase: .listening, waitsFor: nil, captions: said, queue: TalkQueue(at: first.key, title: first.title, left: 6, dealt: 3, acts: [act], asked: [], opened: 0, open: nil), change: 1)
        showing = page
        let one = One(key: "@test:queue", sound: PhoneSound())
        self.one = one
        Task {
            await showCard(CallWith(name: "Your queue", account: "codex", audioGoesTo: "OpenAI"), one)
            showCardNow(one)
        }
        #endif
    }

    private func goOnForTest() async {
        guard ScriptedSound.scripted() != nil, let asked = ask else { return }
        ask = nil
        await goOn(asked)
    }

    /// You've read it, and go on.
    func goOn(_ asked: Ask) async {
        UserDefaults.standard.set(true, forKey: Self.toldKey(asked.key, asked.with))
        await dial(asked.key, asked.with)
    }

    /// By where it goes, so another provider's is told too; and by itself for the queue, which more goes
    /// of.
    private static func toldKey(_ key: String, _ with: CallWith) -> String { "\(isQueueTalk(key: key) ? "callToldQueue" : "callTold").\(with.audioGoesTo)" }
    private func told(_ key: String, _ with: CallWith) -> Bool { UserDefaults.standard.bool(forKey: Self.toldKey(key, with)) }

    private func dial(_ key: String, _ with: CallWith) async {
        guard one == nil, let core = store.listeningCore else { return }
        let sound: any CallSounds = ScriptedSound.scripted().map { ScriptedSound($0) } ?? PhoneSound()
        let one = One(key: key, sound: sound)
        // From here the microphone is this call's: nothing else begins to hear while it's being made
        // (`Listening.start` and the rest look at `on`), nor does another call.
        self.one = one
        (on, call, line, muted, lost) = (On(key: key, name: with.name), nil, .connecting, false, nil)
        (showing, opened) = (isQueueTalk(key: key), 0)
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
            (call, callAt) = (answered.call, .now)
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

    /// End, pressed. What was still on its way isn't done, which its Mac says as it ends.
    func hangUp() {
        guard let one else { return }
        let waits = call?.queue.map { !$0.acts.isEmpty || call?.phase == .working } ?? false
        end(one, why: nil, told: waits)
        guard waits, !one.id.isEmpty, let core = store.listeningCore else { return }
        let (key, id) = (one.key, one.id)
        Task {
            let why = await Task.detached { core.endTalk(key: key, call: id) }.value
            if let why { store.notice = callOverSays(why: why) }
        }
    }

    func mute() {
        muted.toggle()
        one?.sound.muted = muted
        // You're there: a microphone that waits for that has it.
        if lost != nil { one?.sound.resume(byYou: true) }
    }

    /// End on a card outside the app, of the call begun at `since`: whether that's the one on.
    func hangUpOutside(_ since: Date?) -> Bool {
        guard isOn(since) else { return false }
        hangUp()
        return true
    }

    /// Cancel on one, of an act of the talk begun at `since`: an older card's has nothing to stop.
    func stopOutside(_ act: String, of since: Date) {
        if isOn(since) { ask(.cancel(act: act)) }
    }

    private func isOn(_ since: Date?) -> Bool {
        guard one != nil, let on else { return false }
        return since.map { began in on.since.map { abs(began.timeIntervalSince($0)) < 0.01 } ?? false } ?? true
    }

    /// The app is open again, where iOS gives the microphone back.
    func cameToFront() {
        if lost != nil { one?.sound.resume(byYou: false) }
    }

    /// It's over: the microphone is off at once, whatever its Mac says.
    private func end(_ one: One, why: String?, told: Bool = false) {
        guard !one.over else { return }
        one.over = true
        one.following?.cancel()
        one.watching?.cancel()
        one.sound.stop()
        one.line?.hangUp()
        // Told already, by what waits for its answer.
        if !told { tellEnd(one) }
        guard self.one === one else { return }
        self.one = nil
        (on, call, lost, showing) = (nil, nil, nil, false)
        if let why { store.notice = callOverSays(why: why) }
        Task { await Self.endCards() }
        store.listeningEnded()
    }

    private func tellEnd(_ one: One) {
        guard !one.id.isEmpty, let core = store.listeningCore else { return }
        let (key, id) = (one.key, one.id)
        Task.detached { core.endCall(key: key, call: id) }
    }

    // MARK: What a talk with the queue is about to do

    /// Stops it, or has it done now. One gone already is neither, and the next answer says so.
    func ask(_ ask: TalkAsk) {
        guard let one, !one.id.isEmpty, let core = store.listeningCore else { return }
        let (key, id) = (one.key, one.id)
        Task {
            do { try await Task.detached { try core.askTalk(key: key, call: id, ask: ask) }.value } catch { store.notice = words(error) }
        }
    }

    /// What's left of an act's time at `date`, in seconds.
    func left(_ act: TalkAct, at date: Date) -> TimeInterval {
        let gone = act.held ? 0 : max(0, date.timeIntervalSince(callAt))
        return max(0, Double(act.leftMs) / 1000 - gone)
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
                    if call != now { (call, callAt) = (now, .now) }
                    // You asked to see it: its page, with the talk going on.
                    if let queue = now.queue, queue.opened > opened, let page = queue.open { (opened, showing) = (queue.opened, false); store.open(page: page) }
                    showCardNow(one)
                // One with the queue ends as you say so, having said what's left.
                case .over(let why): return end(one, why: why ?? (isQueueTalk(key: key) ? nil : "it was ended on its Mac"))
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
        let attributes = ListeningAttributes(title: with.name, emoji: emblem?.emoji, picture: LiveStatus.here(emblem), what: one.queue ? "Going through your queue" : "Talking", since: since, call: true)
        _ = try? Activity.request(attributes: attributes, content: .init(state: .init(), staleDate: nil, relevanceScore: 100))
    }

    /// What it's about to do, at once; and the last thing said, now and then: iOS takes only so many
    /// changes.
    private func showCardNow(_ one: One) {
        guard self.one === one else { return }
        // They're done one after another, in this order: each has its Cancel here before it is.
        let next = (call?.queue?.acts ?? []).prefix(ListeningAttributes.ContentState.mostActs)
        let acts = next.map { act in
            let ends = callAt.addingTimeInterval(Double(act.leftMs) / 1000)
            return ListeningAttributes.Act(id: act.id, label: act.label.fitting(ListeningAttributes.ContentState.actBytes), began: ends.addingTimeInterval(-Double(act.forMs) / 1000), ends: ends, held: act.held ? 1 - Double(act.leftMs) / Double(max(1, act.forMs)) : nil)
        }
        // The same ones count on by themselves, bar a moment's difference in how their time is read.
        let same = acts.count == toldActs.count && zip(acts, toldActs).allSatisfy { $0.id == $1.id && $0.held == $1.held && abs($0.ends.timeIntervalSince($1.ends)) < 0.5 }
        guard !same || Date.now.timeIntervalSince(toldActivity) > 4 else { return }
        guard !acts.isEmpty || !toldActs.isEmpty || call?.captions.last != nil else { return }
        (toldActivity, toldActs) = (.now, acts)
        let state = ListeningAttributes.ContentState(said: String((call?.captions.last?.text ?? "").suffix(160)).fitting(ListeningAttributes.ContentState.saidBytes), problem: lost, acts: acts)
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
