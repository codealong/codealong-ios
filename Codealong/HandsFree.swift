import AVFoundation
import MediaPlayer
import Observation

/// Goes through Queue by voice: says which session waits and what it said, takes your reply or your
/// answers, reads them back, and sends them once you say so, then goes on to the next. What needs
/// your eyes (a call to allow, a plan) it names and leaves in Queue. It keeps going behind a locked
/// screen, with the headphones' buttons for next and again.
@MainActor @Observable
final class HandsFree {
    enum Phase: Equatable {
        case starting, speaking, listening, sending
        /// Nothing was said for a while, or a call came in: the microphone is off until you go on.
        case paused
        case finished
        case problem(String)
    }

    private(set) var phase = Phase.starting
    /// The session it's on.
    private(set) var row: SessionRow?
    /// What it's saying, or said last.
    private(set) var saying = ""
    /// What it has heard of what you're saying, or what it read back to you.
    private(set) var heard = ""
    /// It read back what you said, and waits for you to say to send it.
    private(set) var confirming = false
    /// How many wait, the one it's on among them.
    private(set) var left = 0
    /// How many you replied to or answered.
    private(set) var sent = 0

    @ObservationIgnored private let store: Store
    @ObservationIgnored private let project: String
    /// Made as it begins: SwiftUI can make this many times over for the one it keeps.
    @ObservationIgnored private lazy var voice: any Talks = {
        // A check says what you'd say (`HEARD="more|next" scripts/run.sh`), in silence.
        let script = ProcessInfo.processInfo.environment["CODEALONG_HEARD"].flatMap { $0.isEmpty ? nil : $0 }
        return script.map { Rehearsed(lines: $0.split(separator: "|").map(String.init)) } ?? Voice()
    }()
    /// The sessions gone past, by when each began to wait: one that waits anew comes round again.
    @ObservationIgnored private var passed: [String: Int64] = [:]
    /// The replies whose Mac hadn't said yet that it took them, by their session's title.
    @ObservationIgnored private var going: [String: String] = [:]
    /// A button pressed, taken in place of what's being said or heard.
    @ObservationIgnored private var pressed: SpokenCommand?
    @ObservationIgnored private var interruptions: (any NSObjectProtocol)?
    @ObservationIgnored private var explained = false
    /// It can't go on: the microphone didn't come back after a pause.
    @ObservationIgnored private var broken = false

    private var over: Bool { Task.isCancelled || broken }

    init(store: Store, project: String) {
        self.store = store
        self.project = project
    }

    // MARK: The buttons, on the screen and on headphones

    /// Goes on from pausing; cuts short what's said, to speak; or takes what it has heard as all.
    func press() {
        if phase == .paused { go() } else { voice.cut() }
    }

    func press(_ command: SpokenCommand) {
        pressed = command
        press()
    }

    func pause() {
        guard phase == .speaking || phase == .listening else { return }
        phase = .paused
        voice.cut()
    }

    @ObservationIgnored private var waitingToGo: CheckedContinuation<Void, Never>?

    private func go() {
        // Pressed before it has got to waiting, it doesn't wait.
        if phase == .paused { phase = .starting }
        waitingToGo?.resume()
        waitingToGo = nil
    }

    // MARK: Going through them

    /// Until there's no more, or you stop it (or the task it runs in is cancelled).
    func run() async {
        guard store.calling.on == nil else { return phase = .problem("You're on a call, which has the microphone. Hang up first.") }
        store.goingHandsFree = true
        remote(on: true)
        defer {
            voice.stop()
            for id in going.keys { store.forget(id) }
            remote(on: false)
            store.goingHandsFree = false
        }
        do { try await voice.start() } catch { return phase = .problem(words(error)) }
        await connected()
        left = waiting().count
        guard left > 0 else {
            let apart = waitsApart
            _ = await say(apart.isEmpty ? "Nothing waits on you." : "No session waits on you." + apart)
            return phase = .finished
        }
        _ = await say(left == 1 ? "One session waits on you." : "\(left) sessions wait on you.")
        while !over, let next = waiting().first {
            row = next
            left = waiting().count
            nowPlaying()
            guard await take(next) else { break }
            // As it was read out, which can be later than it was listed.
            passed[next.key] = Waiting.session(row ?? next).since
            (heard, confirming) = ("", false)
            await sayWhatWent()
        }
        guard !over, phase != .finished else { return }
        await sayWhatWent(all: true)
        row = nil
        left = waiting().count
        if left == 0 {
            let apart = waitsApart
            _ = await say(apart.isEmpty ? "That's everything." : "That's every session." + apart)
        }
        phase = .finished
    }

    /// What waits in Queue that isn't a session, which it doesn't go through, each a sentence.
    private var waitsApart: String {
        let prs = store.queue(after: "", project: project).compactMap { if case .pr(let pr) = $0 { pr } else { nil } }
        let merges = prs.filter { $0.queued == .merges }.count, reviews = prs.count - merges
        let due = store.dueCount(project: project)
        return [
            reviews == 0 ? "" : reviews == 1 ? " A PR waits on your review." : " \(reviews) PRs wait on your review.",
            merges == 0 ? "" : merges == 1 ? " A PR is ready to merge." : " \(merges) PRs are ready to merge.",
            due == 0 ? "" : due == 1 ? " A todo is due." : " \(due) todos are due.",
        ].joined()
    }

    /// The Macs may still be connecting as it begins from outside the app.
    private func connected() async {
        for _ in 0..<40 where !store.devices.contains(where: \.online) && !Task.isCancelled { try? await Task.sleep(for: .milliseconds(250)) }
    }

    private func waiting() -> [SessionRow] {
        store.queue(after: "", project: project).compactMap { item in
            guard case .session(let row) = item, passed[row.key].map({ item.since > $0 }) ?? true else { return nil }
            return row
        }
    }

    /// One session; false to stop.
    private func take(_ row: SessionRow) async -> Bool {
        let (row, turn, pending, last, stale) = await store.spoken(row)
        self.row = row
        _ = await say(turn.lead)
        if let stale {
            // Not what it says now, so nothing of it is read out, answered or marked seen.
            _ = await say(stale)
            switch pressedNow() {
            case .repeat: return await take(row)
            case .stop: return follow(.stop, row)
            case .open: return follow(.open, row)
            case .next, .more, nil: return true
            }
        }
        switch turn.wants {
        case .look:
            for piece in turn.pieces { guard await say(piece) else { break } }
            if pressed == nil { _ = await say("That one needs your eyes, so I'll leave it in your queue.") }
            let command = pressedNow() ?? .next
            return command == .repeat ? await take(row) : follow(command, row)
        case .answers:
            for piece in turn.pieces { guard await say(piece) else { break } }
            return await questions(row, pending)
        case .reply:
            return await reply(row, turn.pieces, after: last)
        }
    }

    /// What it said, a stretch at a time, and what you say to it.
    private func reply(_ row: SessionRow, _ pieces: [String], after last: String?) async -> Bool {
        let stretches = Self.stretches(pieces)
        var at = 0
        var again = true
        if let why = store.cannotReach(row) {
            _ = await say("\(why), so a reply can't go from here.")
        }
        while !over {
            if again, pressed == nil, stretches.indices.contains(at) {
                for piece in stretches[at] { guard await say(piece) else { break } }
            }
            again = false
            let more = at + 1 < stretches.count
            switch await ask(more ? "There's more. Say more, next, or your reply." : "Say next, or your reply.", briefly: more ? "There's more." : "") {
            case .command(.more):
                if more { (at, again) = (at + 1, true) } else { _ = await say("That's all of it.") }
            case .command(.repeat): again = true
            case .command(let command): return follow(command, row)
            case .nothing: return false
            case .words(let words):
                switch await confirm(words.words, as: { "Your reply: \($0)" }) {
                case .send(let words):
                    phase = .sending
                    let (went, id) = await store.reply(row, words, after: last)
                    switch went {
                    case .sent:
                        sent += 1
                        _ = await say("Sent.")
                    case .going:
                        if let id { going[id] = row.title }
                        _ = await say("It's on its way.")
                    case .unsure(let what):
                        sent += 1
                        _ = await say(what)
                    case .not(let why): _ = await say(why)
                    }
                    return true
                case .dropped: _ = await say("Not sent.")
                case .command(let command): return follow(command, row)
                case .nothing: return false
                }
            }
        }
        return false
    }

    /// Its questions, one after another, and one yes for the lot.
    private func questions(_ row: SessionRow, _ pending: Pending?) async -> Bool {
        guard let pending else { return true }
        while !over {
            var answers: [QuestionAnswer] = []
            var said: [String] = []
            for question in pending.questions {
                var again = true
                let asked = answers.count
                while answers.count == asked, !over {
                    if again { for piece in spokenQuestion(question: question) { guard await say(piece) else { break } } }
                    again = false
                    switch await ask(question.options.isEmpty ? "Say your answer, or next." : "Say a number, or your own answer.", briefly: "") {
                    case .command(.repeat), .command(.more): again = true
                    case .command(let command): return follow(command, row)
                    case .nothing: return false
                    case .words(let words):
                        switch spokenAnswer(said: words.words, question: question) {
                        case .picked(let labels):
                            answers.append(QuestionAnswer(question: question.question, multiSelect: question.multiSelect, picks: labels))
                            said.append(labels.formatted(.list(type: .and)))
                        case .own(let text):
                            answers.append(QuestionAnswer(question: question.question, multiSelect: question.multiSelect, picks: [text]))
                            said.append(text)
                        case .unclear: _ = await say("It takes one of its choices. Say its number.")
                        }
                    }
                }
                guard !over else { return false }
            }
            switch await confirm(said.joined(separator: ". "), as: { "Your answer: \($0)" }, changed: false) {
            case .send:
                phase = .sending
                do {
                    try await store.answer(row, pending, answers)
                    sent += 1
                    _ = await say("Sent.")
                } catch {
                    _ = await say("That didn't go. \(words(error)) It's still in your queue.")
                }
                return true
            case .dropped: _ = await say("Not sent. Let's go again.")
            case .command(let command): return follow(command, row)
            case .nothing: return false
            }
        }
        return false
    }

    /// Does a command that leaves `row`; false to stop.
    private func follow(_ command: SpokenCommand, _ row: SessionRow) -> Bool {
        switch command {
        case .open:
            store.openWhenListed = row.key
            phase = .finished
            return false
        case .stop: return false
        case .next, .repeat, .more:
            // As a swipe goes on: a turn that ended is seen, and what asks you something stays.
            if row.section == .yourTurn, row.seenable { store.markSeen(row.key) }
            return true
        }
    }

    // MARK: Asking and hearing

    private enum Heard {
        case words(Said)
        case command(SpokenCommand)
        /// You said nothing, twice over, and stopped it from there.
        case nothing
    }

    private enum Confirmed {
        case send(String)
        case dropped
        case command(SpokenCommand)
        case nothing
    }

    /// Asks `prompt` the first time, and after that only `briefly`: you know by then.
    private func ask(_ prompt: String, briefly: String) async -> Heard {
        if let pressed = pressedNow() { return .command(pressed) }
        let words = explained ? briefly : prompt
        explained = true
        if !words.isEmpty { _ = await say(words) }
        return await hear(orSay: "I didn't hear anything. \(prompt)")
    }

    private func hear(orSay prompt: String) async -> Heard {
        var missed = false
        while !over {
            if let pressed = pressedNow() { return .command(pressed) }
            phase = .listening
            heard = ""
            let said = await voice.listen(for: names) { [weak self] in self?.heard = $0 }
            guard !over else { break }
            if let pressed = pressedNow() { return .command(pressed) }
            if phase == .paused {
                await paused()
                continue
            }
            guard let said else {
                guard !over else { break }
                if missed {
                    // Nobody's there: the microphone goes off until you're back.
                    _ = await say("I'll wait here.")
                    missed = false
                    guard pressed == nil, !over else { continue }
                    phase = .paused
                    await paused()
                } else {
                    missed = true
                    _ = await say(prompt)
                }
                continue
            }
            heard = said.words
            return spokenCommand(said: said.words).map(Heard.command) ?? .words(said)
        }
        return .nothing
    }

    /// Reads back what you said and sends it only once you say so; other words go in its place,
    /// where it can take them (`changed`).
    private func confirm(_ words: String, as phrase: (String) -> String, changed: Bool = true) async -> Confirmed {
        var words = words
        confirming = true
        defer { confirming = false }
        while !over {
            heard = words
            // All of it, however long: what isn't read back can't be agreed to.
            _ = await say("\(phrase(words)). Send it?")
            let shown = words
            switch await hear(orSay: "Say send, or no.") {
            case .nothing: return .nothing
            case .command(.repeat), .command(.more): continue
            case .command(let command): return .command(command)
            case .words(let said):
                switch spokenYes(said: said.words) {
                case .send:
                    // Only a yes heard for sure sends anything.
                    if said.sure, !over { return .send(shown) }
                    _ = await say("I'm not sure I heard you.")
                case .again: return .dropped
                case .instead:
                    if changed { words = said.words } else { _ = await say("Say send, or no.") }
                }
            }
        }
        return .nothing
    }

    private func pressedNow() -> SpokenCommand? {
        defer { pressed = nil }
        return pressed
    }

    /// Says it; false where it was cut short.
    private func say(_ text: String) async -> Bool {
        while !over, pressed == nil {
            phase = .speaking
            saying = text
            let all = await voice.say(text)
            guard phase == .paused else { return all }
            // Paused as it spoke, it says it again.
            await paused()
        }
        return false
    }

    private func paused() async {
        guard !Task.isCancelled, phase == .paused else { return }
        voice.stop()
        await withTaskCancellationHandler {
            await withCheckedContinuation { waitingToGo = $0 }
        } onCancel: {
            Task { @MainActor in self.go() }
        }
        guard !Task.isCancelled else { return }
        phase = .starting
        do {
            try await voice.start()
        } catch {
            broken = true
            phase = .problem(words(error))
        }
    }

    /// Says what came of the replies that were on their way: between sessions, and at the end, when
    /// it waits for the rest a while (`all`).
    private func sayWhatWent(all: Bool = false) async {
        for (id, title) in going {
            switch await store.went(id, within: all ? .seconds(15) : .zero) {
            case .sent:
                going[id] = nil
                sent += 1
            case .unsure(let what):
                going[id] = nil
                sent += 1
                _ = await say(what)
            case .not(let why):
                going[id] = nil
                _ = await say(why)
            case .going:
                if all { _ = await say("Its Mac hasn't said yet that it took your reply to \(title).") }
            }
        }
    }

    /// Words this queue uses that a voice might not be known to: what its sessions are about.
    private var names: [String] {
        Array(Set(store.queue(after: "", project: project).flatMap { [$0.title] + $0.title.split(separator: " ").map(String.init) } + store.projects))
    }

    /// Pieces in stretches of about half a minute, each at least a piece.
    static func stretches(_ pieces: [String], words most: Int = 90) -> [[String]] {
        var out: [[String]] = []
        var count = 0
        for piece in pieces {
            let words = piece.split(separator: " ").count
            if out.isEmpty || count + words > most { (out, count) = (out + [[]], 0) }
            out[out.count - 1].append(piece)
            count += words
        }
        return out
    }

    // MARK: Headphones and the lock screen

    private func remote(on: Bool) {
        let center = MPRemoteCommandCenter.shared()
        let commands: [(MPRemoteCommand, @MainActor (HandsFree) -> Void)] = [
            (center.togglePlayPauseCommand, { $0.press() }),
            (center.playCommand, { $0.press() }),
            (center.pauseCommand, { $0.pause() }),
            (center.nextTrackCommand, { $0.press(.next) }),
            (center.previousTrackCommand, { $0.press(.repeat) }),
        ]
        for (command, act) in commands {
            command.removeTarget(nil)
            command.isEnabled = on
            if on { Self.hook(command) { [weak self] in if let self { act(self) } } }
        }
        if let interruptions { NotificationCenter.default.removeObserver(interruptions) }
        interruptions = nil
        if on {
            // A call, or Siri: it waits until you go on.
            interruptions = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
                let began = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt) == AVAudioSession.InterruptionType.began.rawValue
                if began { Task { @MainActor in self?.pause() } }
            }
        } else {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        }
    }

    /// iOS presses these from wherever it likes, so what it calls belongs to no actor.
    nonisolated private static func hook(_ command: MPRemoteCommand, _ act: @escaping @MainActor () -> Void) {
        command.addTarget { _ in
            Task { @MainActor in act() }
            return .success
        }
    }

    private func nowPlaying() {
        MPNowPlayingInfoCenter.default().nowPlayingInfo = [
            MPMediaItemPropertyTitle: row?.title ?? "Queue",
            MPMediaItemPropertyArtist: left == 1 ? "The last in your queue" : "\(left) in your queue",
            MPNowPlayingInfoPropertyIsLiveStream: true,
        ]
    }
}

/// What going hands-free talks through: the phone's voice and microphone, or a check's script.
@MainActor
protocol Talks {
    func start() async throws
    func stop()
    func cut()
    func say(_ text: String) async -> Bool
    func listen(for names: [String], partly: (String) -> Void) async -> Said?
}

extension Voice: Talks {}

/// Says nothing aloud, and hears each line of a script in turn, then no more: how a check goes
/// through it, in a simulator with no one to talk to.
@MainActor
private final class Rehearsed: Talks {
    private var lines: [String]

    init(lines: [String]) { self.lines = lines }

    func start() async throws {}
    func stop() {}
    func cut() {}

    func say(_ text: String) async -> Bool {
        print("says: \(text)")
        try? await Task.sleep(for: .milliseconds(900))
        return !Task.isCancelled
    }

    func listen(for names: [String], partly: (String) -> Void) async -> Said? {
        try? await Task.sleep(for: .seconds(1))
        guard !lines.isEmpty else { return nil }
        let line = lines.removeFirst()
        print("hears: \(line)")
        partly(line)
        try? await Task.sleep(for: .seconds(1.5))
        // One led by `?` is heard unsurely, as when recognizing it fails partway.
        return line.hasPrefix("?") ? Said(words: String(line.dropFirst()), sure: false) : Said(words: line, sure: true)
    }
}
