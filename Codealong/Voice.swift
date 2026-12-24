import AVFoundation
import Speech

/// Going hands-free's voice and ears: says what it's given through the phone's own voice, and turns
/// what you say into words on the phone itself, so your voice goes nowhere. It takes turns: it
/// hears nothing while it speaks.
@MainActor
final class Voice {
    struct Problem: LocalizedError {
        let errorDescription: String?
    }

    private let synthesizer = AVSpeechSynthesizer()
    private let ends = SpeechEnds()
    private let microphone = Microphone()
    private let recognizer = SFSpeechRecognizer(locale: .current) ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US"))
    private let voice = Voice.best()
    /// What it's saying, and who waits for it to end.
    private var speaking: (utterance: AVSpeechUtterance, done: CheckedContinuation<Bool, Never>)?
    /// Ends what's being heard now, as a pause does.
    private var enough = false
    private var hearing = false
    private var tone: AVAudioPlayer?

    /// How long a pause ends what you say: a longer one once you're dictating, when you stop to
    /// think.
    private static let pause: TimeInterval = 1.6
    private static let longPause: TimeInterval = 2.4
    /// How long it waits for you to begin.
    private static let patience: TimeInterval = 12

    init() {
        synthesizer.delegate = ends
        ends.ended = { [weak self] utterance, finished in
            Task { @MainActor in self?.spoke(utterance, finished) }
        }
    }

    /// Asks for what it needs and turns the microphone on, for as long as it goes on: iOS lets no
    /// app start listening from behind a locked screen, but one that is goes on.
    func start() async throws {
        guard await AVAudioApplication.requestRecordPermission() else {
            throw Problem(errorDescription: "Codealong can't use the microphone. Turn it on in Settings › Apps › Codealong.")
        }
        guard await Self.allowed() == .authorized else {
            throw Problem(errorDescription: "Codealong can't turn speech into words. Turn on Speech Recognition in Settings › Apps › Codealong.")
        }
        // Heard here or not at all: without this, iOS sends what you say to Apple.
        guard let recognizer, recognizer.supportsOnDeviceRecognition else {
            throw Problem(errorDescription: "This phone can't turn speech into words by itself yet. Turn on Dictation in Settings › General › Keyboard, and try again once it has downloaded your language.")
        }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .default, options: [.duckOthers, .defaultToSpeaker, .allowBluetoothHFP, .allowBluetoothA2DP])
        try session.setActive(true)
        try microphone.start()
    }

    func stop() {
        cut()
        microphone.stop()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    /// Says `text`; false where it was cut short.
    func say(_ text: String) async -> Bool {
        guard !Task.isCancelled else { return false }
        let utterance = AVSpeechUtterance(string: text)
        utterance.voice = voice
        utterance.postUtteranceDelay = 0.12
        return await withTaskCancellationHandler {
            await withCheckedContinuation { done in
                speaking = (utterance, done)
                synthesizer.speak(utterance)
            }
        } onCancel: {
            Task { @MainActor in self.cut() }
        }
    }

    /// Stops what it's saying, or takes what it has heard so far as all of it.
    func cut() {
        enough = hearing
        guard let speaking else { return }
        synthesizer.stopSpeaking(at: .immediate)
        // One stopped before it began may never be said to have ended. Held till then, so no other
        // can come to have its identity.
        Task {
            try? await Task.sleep(for: .milliseconds(400))
            spoke(ObjectIdentifier(speaking.utterance), false)
        }
    }

    private func spoke(_ utterance: ObjectIdentifier, _ finished: Bool) {
        guard let speaking, ObjectIdentifier(speaking.utterance) == utterance else { return }
        self.speaking = nil
        speaking.done.resume(returning: finished)
    }

    /// What you say next, until you pause; nil when you say nothing. `names` are words to listen
    /// out for, and `partly` is told what it has so far.
    func listen(for names: [String], partly: (String) -> Void) async -> Said? {
        guard let recognizer, !Task.isCancelled else { return nil }
        (hearing, enough) = (true, false)
        defer { hearing = false }
        ding()
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.addsPunctuation = true
        request.taskHint = .dictation
        request.contextualStrings = Array(names.prefix(100))
        let heard = Heard()
        let task = Self.recognize(request, with: recognizer, into: heard)
        microphone.feed(request)
        var ended = false
        let end = {
            guard !ended else { return }
            ended = true
            self.microphone.feed(nil)
            request.endAudio()
        }
        defer {
            end()
            task.cancel()
        }
        var words = ""
        var changed = Date.now
        var (over, sure) = (false, false)
        while !Task.isCancelled, !enough {
            try? await Task.sleep(for: .milliseconds(120))
            let now: String
            (now, over, sure) = heard.now
            if now != words {
                words = now
                changed = .now
                partly(words)
            }
            let quiet = Date.now.timeIntervalSince(changed)
            if words.isEmpty {
                if over || quiet > Self.patience { return nil }
            } else if over || quiet > (words.split(separator: " ").count > 10 ? Self.longPause : Self.pause) {
                break
            }
        }
        guard !words.isEmpty, !Task.isCancelled else { return nil }
        // What it has so far is a guess until it says it's done, which it does once told there's
        // no more to come.
        end()
        for _ in 0..<25 where !over && !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(120))
            (words, over, sure) = heard.now
        }
        guard !Task.isCancelled else { return nil }
        partly(words)
        return words.isEmpty ? nil : Said(words: words, sure: sure)
    }

    /// A tink as it begins to listen, so you know when to speak without looking.
    private func ding() {
        guard let url = Sounds.url(.yourTurn) else { return }
        tone = try? AVAudioPlayer(contentsOf: url)
        tone?.volume = 0.5
        tone?.play()
    }

    /// The best of the phone's voices for its language: one you downloaded (Premium, then
    /// Enhanced) before the plain ones, and none of the joke ones.
    private static func best() -> AVSpeechSynthesisVoice? {
        let language = AVSpeechSynthesisVoice.currentLanguageCode()
        let plain = AVSpeechSynthesisVoice(language: language)
        let better = AVSpeechSynthesisVoice.speechVoices().filter { $0.language == language && !$0.voiceTraits.contains(.isNoveltyVoice) && !$0.voiceTraits.contains(.isPersonalVoice) }.max { $0.quality.rawValue < $1.quality.rawValue }
        guard let better, better.quality.rawValue > (plain?.quality.rawValue ?? 0) else { return plain }
        return better
    }

    // iOS answers these on threads of its own, so their closures belong to no actor.

    nonisolated private static func allowed() async -> SFSpeechRecognizerAuthorizationStatus {
        await withCheckedContinuation { done in SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0) } }
    }

    nonisolated private static func recognize(_ request: SFSpeechAudioBufferRecognitionRequest, with recognizer: SFSpeechRecognizer, into heard: Heard) -> SFSpeechRecognitionTask {
        recognizer.recognitionTask(with: request) { result, error in
            if let result { heard.take(result.bestTranscription.formattedString, final: result.isFinal) }
            if error != nil { heard.fail() }
        }
    }
}

/// What you said, and whether that's what iOS settled on: a guess cut short can be read back to you,
/// but never taken for a yes.
struct Said: Equatable {
    let words: String
    let sure: Bool
}

/// What's been recognized so far, written as iOS has it and read by `Voice.listen`.
private final class Heard: @unchecked Sendable {
    private let lock = NSLock()
    /// What came before iOS began again: after a pause it can go on from nothing.
    private var before = ""
    private var latest = ""
    private var over = false
    private var final = false

    /// What it has, whether no more is to come, and whether that's all of it as iOS settled on it,
    /// not what it had when it gave up: read together, or words it had since changed its mind
    /// about could pass for settled.
    var now: (words: String, over: Bool, sure: Bool) { lock.withLock { (Self.join(before, latest), over, final) } }

    func take(_ words: String, final: Bool) {
        lock.withLock {
            // One that ends on nothing settles nothing: what it had stands, unsure.
            if final, words.isEmpty { return over = true }
            // It changes its mind about the last word or two; far shorter, it began again.
            if words.count < latest.count / 2, !latest.lowercased().hasPrefix(words.lowercased()) { before = Self.join(before, latest) }
            latest = words
            // What came before it began again was never settled, so all of it isn't.
            if final { (over, self.final) = (true, before.isEmpty) }
        }
    }

    func fail() { lock.withLock { over = true } }

    private static func join(_ a: String, _ b: String) -> String { a.isEmpty ? b : b.isEmpty ? a : a + " " + b }
}

/// Says when the synthesizer has said something, or was stopped.
private final class SpeechEnds: NSObject, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    var ended: @Sendable (ObjectIdentifier, Bool) -> Void = { _, _ in }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) { ended(ObjectIdentifier(utterance), true) }
    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) { ended(ObjectIdentifier(utterance), false) }
}

/// The microphone, on for as long as it goes on, and handed to what's listening now. What it hears
/// while nothing listens is dropped.
private final class Microphone: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let lock = NSLock()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var moved: (any NSObjectProtocol)?

    func start() throws {
        try listen()
        // Headphones put in or taken out stop it: it goes on with the new ones.
        moved = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self] _ in
            try? self?.listen()
        }
    }

    private func listen() throws {
        let input = engine.inputNode
        input.removeTap(onBus: 0)
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Voice.Problem(errorDescription: "No microphone answers.") }
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { [weak self] buffer, _ in
            guard let self else { return }
            lock.withLock { self.request?.append(buffer) }
        }
        engine.prepare()
        try engine.start()
    }

    func feed(_ request: SFSpeechAudioBufferRecognitionRequest?) {
        lock.withLock { self.request = request }
    }

    func stop() {
        feed(nil)
        if let moved { NotificationCenter.default.removeObserver(moved) }
        moved = nil
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}
