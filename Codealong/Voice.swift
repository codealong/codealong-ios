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
    private var speaking: CheckedContinuation<Bool, Never>?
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
        ends.ended = { [weak self] finished in
            Task { @MainActor in self?.spoke(finished) }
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
                speaking = done
                synthesizer.speak(utterance)
            }
        } onCancel: {
            Task { @MainActor in self.cut() }
        }
    }

    /// Stops what it's saying, or takes what it has heard so far as all of it.
    func cut() {
        enough = hearing
        if speaking != nil { synthesizer.stopSpeaking(at: .immediate) }
    }

    private func spoke(_ finished: Bool) {
        speaking?.resume(returning: finished)
        speaking = nil
    }

    /// What you say next, until you pause; nil when you say nothing. `names` are words to listen
    /// out for, and `partly` is told what it has so far.
    func listen(for names: [String], partly: (String) -> Void) async -> String? {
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
        defer {
            microphone.feed(nil)
            request.endAudio()
            task.cancel()
        }
        var words = ""
        var changed = Date.now
        while !Task.isCancelled, !enough {
            try? await Task.sleep(for: .milliseconds(120))
            let (now, over) = heard.now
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
        return words.isEmpty || Task.isCancelled ? nil : words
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
            if let result { heard.take(result.bestTranscription.formattedString, over: result.isFinal) }
            if error != nil { heard.end() }
        }
    }
}

/// What's been recognized so far, written as iOS has it and read by `Voice.listen`.
private final class Heard: @unchecked Sendable {
    private let lock = NSLock()
    /// What came before iOS began again: after a pause it can go on from nothing.
    private var before = ""
    private var latest = ""
    private var over = false

    var now: (String, Bool) { lock.withLock { (Self.join(before, latest), over) } }

    func take(_ words: String, over: Bool) {
        lock.withLock {
            // It changes its mind about the last word or two; far shorter, it began again.
            if words.count < latest.count / 2, !latest.lowercased().hasPrefix(words.lowercased()) { before = Self.join(before, latest) }
            latest = words
            if over { self.over = true }
        }
    }

    func end() { lock.withLock { over = true } }

    private static func join(_ a: String, _ b: String) -> String { a.isEmpty ? b : b.isEmpty ? a : a + " " + b }
}

/// Says when the synthesizer has said something, or was stopped.
private final class SpeechEnds: NSObject, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    var ended: @Sendable (Bool) -> Void = { _ in }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) { ended(true) }
    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) { ended(false) }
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
