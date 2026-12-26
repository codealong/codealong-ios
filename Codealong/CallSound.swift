@preconcurrency import AVFoundation
import os

/// What a call's sound is made of: the microphone, 20 ms at a time as Opus, onto the line, and the
/// voice's packets off it, played.
@MainActor
protocol CallSounds: AnyObject {
    /// Turns the microphone and the speaker on for `line`. `lost` is told why it can't hear or be heard
    /// for now, a phone call having them, say, and none once it can again.
    func start(_ line: VoiceLine, lost: @escaping @MainActor (String?) -> Void) throws
    /// Hears again, the app being open again, where something else had the microphone; or `byYou`,
    /// having asked for it, which one that waits for you goes on by.
    func resume(byYou: Bool)
    var muted: Bool { get set }
    func stop()
    /// The voice's next packet, from the line, on its thread.
    nonisolated func voice(_ packet: Data, missed: UInt32)
}

/// The phone's own microphone and speaker, or the headphones it's on, with iOS taking what the voice
/// says out of what the microphone hears, so it doesn't hear itself. It goes on behind a locked screen.
@MainActor
final class PhoneSound: CallSounds {
    private var engine: AVAudioEngine?
    private nonisolated let queue = VoiceQueue()
    private nonisolated let unpacker = OSAllocatedUnfairLock(uncheckedState: Opus.Unpacker())
    private var pipe: MicPipe?
    private let mute = MuteSwitch()
    private var say: (@Sendable (Data) -> Void)?
    private var lost: ((String?) -> Void)?
    private var notes: [any NSObjectProtocol] = []
    private var over = false
    /// iOS's audio started again under it, which is gone on with once you're there to.
    private var reset = false

    var muted: Bool {
        get { mute.muted }
        set { mute.muted = newValue }
    }

    func start(_ line: VoiceLine, lost: @escaping @MainActor (String?) -> Void) throws {
        self.lost = lost
        say = { line.say(packet: $0) }
        do { try again() } catch {
            stop()
            throw error
        }
        let center = NotificationCenter.default
        notes.append(center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
            let began = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init(rawValue:)) == .began
            MainActor.assumeIsolated {
                if began { self?.lost?("Something else has the microphone, a phone call say.") } else { self?.goOn() }
            }
        })
        // Headphones in or out: an engine that's still running took it in its stride.
        notes.append(center.addObserver(forName: .AVAudioEngineConfigurationChange, object: nil, queue: .main) { [weak self] note in
            let changed = (note.object as? AVAudioEngine).map(ObjectIdentifier.init)
            MainActor.assumeIsolated {
                if let self, let engine = self.engine, changed == ObjectIdentifier(engine), !engine.isRunning { self.follow() }
            }
        })
        // Everything made before is no use, and Apple has the microphone wait for you then.
        notes.append(center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.over else { return }
                self.halt()
                self.unpacker.withLockUnchecked { $0 = Opus.Unpacker() }
                self.reset = true
                self.lost?("iOS's audio started again. Mute and unmute to go on.")
            }
        })
    }

    /// The app's audio as a call has it, and a new engine each time: one that stopped under a changed
    /// route keeps its old format.
    private func again() throws {
        halt()
        guard let say else { return }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .voiceChat, options: [.defaultToSpeaker, .allowBluetoothHFP])
        try session.setPreferredIOBufferDuration(0.02)
        try session.setActive(true)
        let engine = AVAudioEngine()
        let input = engine.inputNode
        try input.setVoiceProcessingEnabled(true)
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw EarProblem(errorDescription: "No microphone answers.") }
        let pipe = MicPipe(rate: format.sampleRate, mute: mute, say: say)
        // What came while there was nothing to play it is old.
        queue.startOver()
        let (hears, speaks) = (MicPipe.node(pipe), VoiceQueue.node(queue))
        engine.attach(hears)
        engine.attach(speaks)
        engine.connect(input, to: hears, format: format)
        engine.connect(speaks, to: engine.mainMixerNode, format: Opus.pcm)
        engine.prepare()
        do { try engine.start() } catch {
            pipe.stop()
            throw error
        }
        (self.engine, self.pipe) = (engine, pipe)
    }

    private func halt() {
        engine?.stop()
        pipe?.stop()
        (engine, pipe) = (nil, nil)
    }

    /// Goes on with whatever microphone and speaker there are now. Ones still changing over aren't
    /// there for a moment, so they're tried for a few seconds.
    private func follow(tries: Int = 0) {
        guard !over, !reset else { return }
        do {
            try again()
            lost?(nil)
        } catch {
            if tries == 3 { lost?("The microphone went away. Open Codealong to have it hear again.") }
            guard tries < 20 else { return }
            Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(500))
                if self?.engine?.isRunning != true { self?.follow(tries: tries + 1) }
            }
        }
    }

    private func goOn() {
        if !over, engine?.isRunning != true { follow() }
    }

    func resume(byYou: Bool) {
        if byYou { reset = false }
        goOn()
    }

    func stop() {
        guard !over else { return }
        over = true
        notes.forEach(NotificationCenter.default.removeObserver)
        notes = []
        halt()
        (say, lost) = (nil, nil)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    nonisolated func voice(_ packet: Data, missed: UInt32) {
        let sound = unpacker.withLockUnchecked { $0.unpack(packet) }
        // What never came is as long a silence, a few packets of it at the most.
        if missed > 0 { queue.addSilence(Int(min(missed, 5)) * Int(Opus.frames)) }
        queue.add(sound)
    }
}

/// Says a recording in place of the microphone, over and over with a rest between, and plays nothing:
/// how a check calls from a simulator (`CALL_SAYS=<wav> scripts/run.sh`).
@MainActor
final class ScriptedSound: CallSounds {
    private let file: URL
    private var saying: Task<Void, Never>?
    var muted = false
    nonisolated let heard = OSAllocatedUnfairLock(initialState: 0)

    init(_ file: URL) { self.file = file }

    static func scripted() -> URL? {
        ProcessInfo.processInfo.environment["CODEALONG_CALL_SAYS"].flatMap { $0.isEmpty ? nil : URL(filePath: $0) }
    }

    func start(_ line: VoiceLine, lost: @escaping @MainActor (String?) -> Void) throws {
        let from = try AVAudioFile(forReading: file)
        guard let sound = AVAudioPCMBuffer(pcmFormat: from.processingFormat, frameCapacity: AVAudioFrameCount(from.length)) else { return }
        try from.read(into: sound)
        let packer = Opus.Packer()
        let frames = Int(Opus.frames)
        saying = Task {
            // It's said once, a second in, as you would: then it listens.
            var at = -48_000
            var next = ContinuousClock.now
            while !Task.isCancelled {
                if let one = AVAudioPCMBuffer(pcmFormat: Opus.pcm, frameCapacity: Opus.frames), let to = one.floatChannelData?[0], let data = sound.floatChannelData?[0] {
                    one.frameLength = Opus.frames
                    for i in 0..<frames { to[i] = !muted && at + i >= 0 && at + i < Int(sound.frameLength) ? data[at + i] : 0 }
                    if let packet = packer.pack(one) { line.say(packet: packet) }
                }
                at += frames
                next += .milliseconds(20)
                try? await Task.sleep(until: next)
            }
        }
    }

    func resume(byYou: Bool) {}
    func stop() { saying?.cancel() }
    nonisolated func voice(_ packet: Data, missed: UInt32) { heard.withLock { $0 += 1 } }
}
