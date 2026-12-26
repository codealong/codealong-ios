import AVFoundation
import Observation
import SwiftUI
import WatchConnectivity
import WatchKit

/// What the Watch knows, all of it asked of the app on the iPhone (`WristDesk` there), which iOS
/// runs behind for it: this one never reaches a Mac itself.
@MainActor @Observable
final class Wrist: NSObject {
    /// As it last was, from the start: what's new comes in a moment.
    private(set) var list = Wrist.kept
    /// The iPhone is being asked.
    private(set) var asking = false
    /// Why there's nothing newer.
    private(set) var problem: String?
    private(set) var pictures: [String: UIImage] = [:]
    @ObservationIgnored private var wanted: Set<String> = []
    /// Those waiting for watchOS to say whether it can be asked, while it's working that out.
    @ObservationIgnored private var activating: [CheckedContinuation<Void, Never>] = []

    override init() {
        super.init()
        WCSession.default.delegate = self
    }

    /// Whether the iPhone can be asked at all. Asked of watchOS again each time it couldn't.
    private func ready() async -> Bool {
        if WCSession.default.activationState != .activated {
            await withCheckedContinuation {
                activating.append($0)
                if activating.count == 1 { WCSession.default.activate() }
            }
        }
        return WCSession.default.activationState == .activated
    }

    func refresh() async {
        guard !asking else { return }
        asking = true
        defer { asking = false }
        switch await ask(.list) {
        case .list(let now):
            list = now
            problem = now.old ? "No Mac answered. This is as it last was." : now.problem
            if !now.old, let data = try? PropertyListEncoder().encode(now) { UserDefaults.standard.set(data, forKey: Self.key) }
        case .no(let why): problem = why
        default: break
        }
    }

    private static let key = "list"
    private static var kept: WristList? {
        UserDefaults.standard.data(forKey: key).flatMap { try? PropertyListDecoder().decode(WristList.self, from: $0) }
    }

    /// Asks the iPhone, saying why in a sentence where it can't be.
    func ask(_ ask: WristAsk) async -> WristAnswer {
        guard await ready() else { return .no("Your Watch couldn’t reach your iPhone. Try again.") }
        guard WCSession.default.isCompanionAppInstalled else { return .no("Install Codealong on your iPhone first.") }
        switch await Self.send(WristWire.write(ask)) {
        case .success(let data): return WristWire.read(WristAnswer.self, data) ?? .no("Update Codealong on your iPhone.")
        case .failure(let error):
            return switch (error as? WCError)?.code {
            case .messageReplyTimedOut, .transferTimedOut: .no("Your iPhone took too long to answer.")
            case .notReachable, .sessionNotActivated, .sessionInactive: .no("Your iPhone isn’t in reach.")
            // One from before the Watch app hears none of this.
            default: .no("Your iPhone didn’t take that. Open Codealong there, and update it if it’s an older one.")
            }
        }
    }

    /// watchOS answers on a thread of its own, so this belongs to no actor.
    nonisolated private static func send(_ data: Data) async -> Result<Data, any Error> {
        await withCheckedContinuation { done in
            WCSession.default.sendMessageData(data, replyHandler: { done.resume(returning: .success($0)) }, errorHandler: { done.resume(returning: .failure($0)) })
        }
    }

    /// The one after `key` of what waits on you, or from its end, the first of the rest.
    func next(after key: String) -> WristRow? {
        let waiting = list?.waiting ?? []
        let after = waiting.firstIndex { $0.key == key }.flatMap { waiting.dropFirst($0 + 1).first }
        return after ?? waiting.first { $0.key != key }
    }

    /// Gone on from, once it has been read: it leaves the list, a turn that ended being seen, as a
    /// swipe has it on the iPhone.
    func goneOn(from turn: WristTurn) {
        guard turn.row.state == .turn else { return }
        list?.waiting.removeAll { $0.key == turn.row.key }
        Task { await ask(.seen(key: turn.row.key, mark: turn.mark)) }
    }

    /// Has a picture asked for, the first time it's shown.
    func want(_ name: String) async {
        guard pictures[name] == nil, wanted.insert(name).inserted else { return }
        // Named for its bytes, one kept from before is still it.
        let kept = URL.cachesDirectory.appending(path: "emblem-\(name)", directoryHint: .notDirectory)
        if let image = (try? Data(contentsOf: kept)).flatMap(UIImage.init(data:)) { return pictures[name] = image }
        guard case .picture(let data) = await ask(.picture(name: name)), let image = UIImage(data: data) else {
            wanted.remove(name)
            return
        }
        pictures[name] = image
        try? data.write(to: kept)
    }
}

extension Wrist: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: (any Error)?) {
        Task { @MainActor in
            activating.forEach { $0.resume() }
            activating = []
        }
    }
}

/// What a check has the app do, as `scripts/run.sh` has it on the iPhone, since the simulated Watch
/// takes neither taps from outside nor dictation: `CODEALONG_HEARD` is what's heard,
/// `CODEALONG_OPEN` opens the session with that key, and `CODEALONG_PRESS` presses `new` or `reply`,
/// `send` after either (`reply,send`), or `pick:<n>`, the nth choice of what it asks. None outside a
/// debug build.
enum Check {
    static let heard = value("CODEALONG_HEARD")
    static let open = value("CODEALONG_OPEN")
    static let press = Set((value("CODEALONG_PRESS") ?? "").split(separator: ",").map(String.init))

    private static func value(_ name: String) -> String? {
        #if DEBUG
        ProcessInfo.processInfo.environment[name].flatMap { $0.isEmpty ? nil : $0 }
        #else
        nil
        #endif
    }
}

/// Your words, by the Watch's own dictation, which shows them as you speak.
@MainActor
enum Dictate {
    static func words() async -> String? {
        if let heard = Check.heard { return heard }
        guard let shown = WKApplication.shared().visibleInterfaceController else { return nil }
        return await withCheckedContinuation { done in
            // No suggestions: it goes straight to listening.
            shown.presentTextInputController(withSuggestions: nil, allowedInputMode: .plain) { results in
                let said = (results?.first as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
                done.resume(returning: said?.isEmpty == false ? said : nil)
            }
        }
    }
}

/// Reads out what a session says, through the Watch or what's in your ears.
@MainActor @Observable
final class ReadsOut: NSObject, AVSpeechSynthesizerDelegate {
    private(set) var on = false
    @ObservationIgnored private let voice = AVSpeechSynthesizer()

    override init() {
        super.init()
        voice.delegate = self
    }

    func say(_ pieces: [String]) {
        stop()
        guard !pieces.isEmpty else { return }
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .spokenAudio, options: .duckOthers)
        try? session.setActive(true)
        on = true
        for piece in pieces { voice.speak(AVSpeechUtterance(string: piece)) }
    }

    func stop() {
        voice.stopSpeaking(at: .immediate)
        ended()
    }

    private func ended() {
        guard on else { return }
        on = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        Task { @MainActor in if !voice.isSpeaking { ended() } }
    }
}
