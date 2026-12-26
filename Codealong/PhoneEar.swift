@preconcurrency import AVFoundation
import Speech

/// Something the ear heard, on its way to who listens.
enum EarEvent: Sendable {
    /// The words being said, as they stand; empty once they're settled.
    case partial(String)
    /// Words that are settled, and when they were said, in milliseconds since 1970.
    case final(String, at: Int64, until: Int64)
    /// How loud it is, 0 to 1, about ten times a second.
    case level(Double)
    /// The model that makes words of it is loaded.
    case ready
    /// Something holds it up for a while and passes: the speech model is being fetched.
    case waiting(String)
    /// The microphone went to something else, a phone call say, and that it's back.
    case lost(String)
    case back
    /// It can't turn speech into words here, and won't: it's to be stopped.
    case broken(String)
}

/// The phone's ear: the microphone, turned into words on the phone by the speech model Codealong's
/// Mac app uses (the main repo's src-tauri/ear/main.swift, whose `Pipeline` this follows). It hears
/// from the moment it's started, keeping what's said until the model has loaded, and goes on behind
/// a locked screen. No sound is kept or leaves the phone.
@MainActor
protocol Hears: AnyObject {
    /// Turns the microphone on and hears, `hints` being words likely to be said.
    func start(hints: [String], on: @escaping @MainActor (EarEvent) -> Void) async throws
    /// Hears again, the app being open again, where something else had taken the microphone.
    func resume()
    /// Turns it off, once the last words are out.
    func stop() async
}

struct EarProblem: LocalizedError {
    let errorDescription: String?
}

@MainActor
final class PhoneEar: Hears {
    private var microphone: EarMicrophone?
    private var words: SpeechWords?
    private var preparing: Task<Void, Never>?
    /// What's heard goes to who listens in the order heard: each waits for the one before.
    private var out: AsyncStream<EarEvent>.Continuation?
    private var telling: Task<Void, Never>?
    private var interruptions: (any NSObjectProtocol)?
    private var stopping: Task<Void, Never>?
    /// The last ear, on its way out: it lets go of the app's audio as it ends, which would take it
    /// from one begun meanwhile.
    private static var leaving: Task<Void, Never>?

    /// Once the last ear has let go of the app's audio, for something else to have it.
    static func gone() async { await leaving?.value }

    func start(hints: [String], on: @escaping @MainActor (EarEvent) -> Void) async throws {
        guard await AVAudioApplication.requestRecordPermission() else {
            throw EarProblem(errorDescription: "Codealong can't use the microphone. Turn it on in Settings › Apps › Codealong.")
        }
        guard SpeechTranscriber.isAvailable else {
            throw EarProblem(errorDescription: "This phone can't turn speech into words by itself.")
        }
        await Self.gone()
        // Stopped before it began.
        guard stopping == nil else { throw CancellationError() }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .default, options: [.mixWithOthers, .defaultToSpeaker, .allowBluetoothHFP])
        try session.setActive(true)
        let (events, out) = AsyncStream<EarEvent>.makeStream()
        telling = Task { @MainActor in for await event in events { on(event) } }
        let words = SpeechWords { out.yield($0) }
        let microphone = EarMicrophone { words.feed($0) } gone: { out.yield(.lost("The microphone went away. Open Codealong to have it hear again.")) } back: { out.yield(.back) }
        do { try microphone.start() } catch {
            out.finish()
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
            throw error
        }
        (self.words, self.microphone, self.out) = (words, microphone, out)
        preparing = Task.detached(priority: .userInitiated) {
            do {
                try await words.prepare(hints: hints)
                out.yield(.ready)
            } catch {
                if !Task.isCancelled { out.yield(.broken(error.localizedDescription)) }
            }
        }
        interruptions = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { note in
            let began = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init(rawValue:)) == .began
            if began { return void(out.yield(.lost("Something else has the microphone, a call say."))) }
            // Behind another app iOS may not give it back: it's said until the app is open again.
            do {
                try AVAudioSession.sharedInstance().setActive(true)
                try microphone.again()
                out.yield(.back)
            } catch {
                out.yield(.lost("Open Codealong to have it hear again."))
            }
        }
    }

    func resume() {
        guard let microphone, !microphone.running else { return }
        do {
            try AVAudioSession.sharedInstance().setActive(true)
            try microphone.again()
            out?.yield(.back)
        } catch {
            // Whatever has it still does, and says when it's done.
        }
    }

    /// Asked twice, both wait for the one end.
    func stop() async {
        if let stopping { return await stopping.value }
        let task = Task { await end() }
        (stopping, Self.leaving) = (task, task)
        await task.value
    }

    private func end() async {
        if let interruptions { NotificationCenter.default.removeObserver(interruptions) }
        interruptions = nil
        guard microphone != nil else { return }
        microphone?.stop()
        let words = self.words
        (self.words, microphone) = (nil, nil)
        // A model still loading is given what was said, then a moment to make words of it.
        await words?.finish()
        preparing?.cancel()
        preparing = nil
        out?.finish()
        await telling?.value
        (out, telling) = (nil, nil)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}

private func void<T>(_: T) {}

/// The microphone, handed on buffer by buffer: in a new format when headphones go in or out. Used on
/// the main thread.
private final class EarMicrophone: @unchecked Sendable {
    private var engine = AVAudioEngine()
    private let sink: @Sendable (AVAudioPCMBuffer) -> Void
    /// It couldn't be had again after headphones went in or out, and that it could after all.
    private let gone: @Sendable () -> Void
    private let back: @Sendable () -> Void
    private var moved: (any NSObjectProtocol)?
    private var over = false

    init(sink: @escaping @Sendable (AVAudioPCMBuffer) -> Void, gone: @escaping @Sendable () -> Void, back: @escaping @Sendable () -> Void) {
        (self.sink, self.gone, self.back) = (sink, gone, back)
    }

    var running: Bool { engine.isRunning }

    func start() throws { try again() }

    /// A new engine each time: one that stopped under a changed route keeps its old format.
    func again() throws {
        halt()
        engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw EarProblem(errorDescription: "No microphone answers.") }
        let sink = sink
        input.installTap(onBus: 0, bufferSize: 2048, format: format) { buffer, _ in sink(buffer) }
        engine.prepare()
        try engine.start()
        moved = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self] _ in
            self?.follow()
        }
    }

    /// Goes on with whatever microphone there is now. One that's still changing over has none for a
    /// moment, so it's tried for a few seconds.
    private func follow(tries: Int = 0) {
        guard !over else { return }
        do {
            try again()
            if tries > Self.quiet { back() }
        } catch {
            if tries == Self.quiet { gone() }
            guard tries < 20 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                // Had again meanwhile, by the app coming back to the front.
                if self?.running == false { self?.follow(tries: tries + 1) }
            }
        }
    }
    /// The tries nobody is told of.
    private static let quiet = 3

    func stop() {
        over = true
        halt()
    }

    private func halt() {
        if let moved { NotificationCenter.default.removeObserver(moved) }
        moved = nil
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}

/// Sound into words, as it's heard. Takes it from the start, before the model has loaded.
private final class SpeechWords: @unchecked Sendable {
    private let on: @Sendable (EarEvent) -> Void
    private let lock = NSLock()
    /// Heard before the model was ready, with when: two minutes of it at most, far more than a
    /// model takes to load.
    private var waiting: [(buffer: AVAudioPCMBuffer, at: Double)] = []
    private var waitingSeconds = 0.0
    private static let kept = 120.0
    private var analyzer: SpeechAnalyzer?
    private var format: AVAudioFormat?
    private var input: AsyncStream<AnalyzerInput>.Continuation?
    private var results: Task<Void, Never>?
    private var converter: AVAudioConverter?
    private var convertsFrom: AVAudioFormat?
    /// Frames given to the analyzer so far, where its results' times count from, and when some of
    /// them were heard, one a second: a microphone that stops and starts doesn't drift.
    private var fed: Int64 = 0
    private var anchors: [(frame: Int64, at: Double)] = []
    private var lastLevel = 0.0
    private var loudest = 0.0
    private var finished = false
    private let loaded = AsyncStream<Void>.makeStream()

    init(on: @escaping @Sendable (EarEvent) -> Void) { self.on = on }

    func prepare(hints: [String]) async throws {
        defer { loaded.continuation.finish() }
        guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: .current) else {
            throw EarProblem(errorDescription: "iOS has no speech model for this phone's language.")
        }
        let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: [])
        if await AssetInventory.status(forModules: [transcriber]) != .installed, let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
            // One that's here already still answers with a request, done in an instant.
            let slow = Task { [on] in
                try await Task.sleep(for: .seconds(1.5))
                on(.waiting("Getting your language's speech model from Apple, once…"))
            }
            defer { slow.cancel() }
            try await request.downloadAndInstall()
        }
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else {
            throw EarProblem(errorDescription: "This phone has no speech model for its language.")
        }
        let context = AnalysisContext()
        if !hints.isEmpty { context.contextualStrings[.general] = hints }
        let (stream, input) = AsyncStream<AnalyzerInput>.makeStream()
        let analyzer = SpeechAnalyzer(inputSequence: stream, modules: [transcriber], options: .init(priority: .userInitiated, modelRetention: .lingering), analysisContext: context)
        try await analyzer.prepareToAnalyze(in: format)
        let results = Task { [weak self, on] in
            do {
                for try await result in transcriber.results {
                    let text = String(result.text.characters).trimmingCharacters(in: .whitespacesAndNewlines)
                    guard result.isFinal else {
                        on(.partial(text))
                        continue
                    }
                    on(.partial(""))
                    guard let self, !text.isEmpty else { continue }
                    let from = clock(result.range.start.seconds)
                    on(.final(text, at: Int64(from * 1000), until: Int64(max(from, clock(result.range.end.seconds)) * 1000)))
                }
            } catch {
                if self?.lock.withLock({ self?.finished }) == false { on(.broken(error.localizedDescription)) }
            }
        }
        lock.withLock {
            (self.format, self.analyzer, self.input, self.results) = (format, analyzer, input, results)
            for (buffer, at) in waiting { give(buffer, heardAt: at) }
            waiting = []
        }
    }

    /// The time of day a moment in the sound was heard at, in seconds since 1970.
    private func clock(_ seconds: Double) -> Double {
        lock.withLock {
            guard let rate = format?.sampleRate, let first = anchors.first else { return Date.now.timeIntervalSince1970 }
            let frame = Int64((seconds.isFinite ? seconds : 0) * rate)
            let anchor = anchors.last { $0.frame <= frame } ?? first
            return anchor.at + Double(frame - anchor.frame) / rate
        }
    }

    /// Takes a buffer from the microphone, on its thread.
    func feed(_ buffer: AVAudioPCMBuffer) {
        // Always a copy: the tap's buffer is the system's, gone when this returns.
        guard buffer.frameLength > 0, let single = Self.mono(buffer) else { return }
        let seconds = Double(buffer.frameLength) / buffer.format.sampleRate
        let heardAt = Date.now.timeIntervalSince1970 - seconds
        lock.withLock {
            if finished { return }
            loudest = max(loudest, Self.level(single))
            if heardAt - lastLevel >= 0.1 {
                on(.level(loudest))
                (lastLevel, loudest) = (heardAt, 0)
            }
            guard input == nil else { return give(single, heardAt: heardAt) }
            waiting.append((single, heardAt))
            waitingSeconds += seconds
            while waitingSeconds > Self.kept, let first = waiting.first {
                waitingSeconds -= Double(first.buffer.frameLength) / first.buffer.format.sampleRate
                waiting.removeFirst()
            }
        }
    }

    /// One buffer to the analyzer, with the lock held.
    private func give(_ buffer: AVAudioPCMBuffer, heardAt: Double) {
        guard let converted = convert(buffer) else { return }
        if anchors.last.map({ heardAt - $0.at >= 1 }) ?? true {
            anchors.append((fed, heardAt))
            if anchors.count > 600 { anchors.removeFirst(anchors.count - 600) }
        }
        fed += Int64(converted.frameLength)
        input?.yield(AnalyzerInput(buffer: converted))
    }

    /// In the analyzer's format. One converter for as long as the microphone's stays the same, since
    /// changing the rate carries a little from each buffer to the next.
    private func convert(_ buffer: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
        guard let format else { return nil }
        if buffer.format == format { return buffer }
        if convertsFrom != buffer.format {
            converter = AVAudioConverter(from: buffer.format, to: format)
            converter?.primeMethod = .none
            convertsFrom = buffer.format
        }
        let capacity = AVAudioFrameCount((Double(buffer.frameLength) * format.sampleRate / buffer.format.sampleRate).rounded(.up)) + 32
        guard let converter, let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: capacity) else { return nil }
        nonisolated(unsafe) var given = false
        nonisolated(unsafe) let from = buffer
        var error: NSError?
        let status = converter.convert(to: out, error: &error) { _, state in
            guard !given else {
                state.pointee = .noDataNow
                return nil
            }
            given = true
            state.pointee = .haveData
            return from
        }
        return status != .error && out.frameLength > 0 ? out : nil
    }

    /// Ends the sound and waits for the last words, a few seconds at most for each of a model still
    /// loading and one that's stuck.
    func finish() async {
        if lock.withLock({ input == nil }) {
            let giveUp = Task { [loaded] in
                try await Task.sleep(for: .seconds(8))
                loaded.continuation.finish()
            }
            for await _ in loaded.stream {}
            giveUp.cancel()
        }
        let (analyzer, input, results) = lock.withLock {
            finished = true
            return (self.analyzer, self.input, self.results)
        }
        guard let analyzer else { return }
        input?.finish()
        let limit = Task {
            try await Task.sleep(for: .seconds(6))
            await analyzer.cancelAndFinishNow()
            results?.cancel()
        }
        try? await analyzer.finalizeAndFinishThroughEndOfInput()
        await results?.value
        limit.cancel()
    }

    /// One channel of what the microphone gives, its first two averaged.
    private static func mono(_ buffer: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
        let (frames, channels) = (Int(buffer.frameLength), Int(buffer.format.channelCount))
        guard buffer.format.commonFormat == .pcmFormatFloat32, !buffer.format.isInterleaved, let from = buffer.floatChannelData,
              let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: buffer.format.sampleRate, channels: 1, interleaved: false),
              let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: buffer.frameLength), let to = out.floatChannelData?[0] else { return nil }
        out.frameLength = buffer.frameLength
        for i in 0..<frames { to[i] = channels == 2 ? (from[0][i] + from[1][i]) * 0.5 : from[0][i] }
        return out
    }

    private static func level(_ buffer: AVAudioPCMBuffer) -> Double {
        guard let data = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
        var sum = 0.0
        for i in 0..<Int(buffer.frameLength) { sum += Double(data[i]) * Double(data[i]) }
        return min(1, (sum / Double(buffer.frameLength)).squareRoot())
    }
}

/// Hears each line of a script in turn, in silence: how a check listens in a simulator, which has no
/// speech model (`HEARD="Add tests|Open the PR" scripts/run.sh`).
@MainActor
final class ScriptedEar: Hears {
    private let lines: [String]
    private var saying: Task<Void, Never>?

    init(_ lines: [String]) { self.lines = lines }

    static func scripted() -> [String]? {
        ProcessInfo.processInfo.environment["CODEALONG_HEARD"].flatMap { $0.isEmpty ? nil : $0.split(separator: "|").map(String.init) }
    }

    func start(hints: [String], on: @escaping @MainActor (EarEvent) -> Void) async throws {
        saying = Task {
            on(.ready)
            for line in lines {
                let from = Int64(Date.now.timeIntervalSince1970 * 1000)
                var said = ""
                for word in line.split(separator: " ") {
                    guard (try? await Task.sleep(for: .milliseconds(260))) != nil else { return }
                    said += (said.isEmpty ? "" : " ") + word
                    on(.partial(said))
                    on(.level(Double.random(in: 0.05...0.4)))
                }
                on(.partial(""))
                on(.final(line, at: from, until: Int64(Date.now.timeIntervalSince1970 * 1000)))
                guard (try? await Task.sleep(for: .seconds(2.5))) != nil else { return }
            }
            on(.level(0))
        }
    }

    func resume() {}

    func stop() async { saying?.cancel() }
}
