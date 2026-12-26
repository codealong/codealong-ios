@preconcurrency import AVFoundation
import os
import Synchronization

/// What a call's sound is made of: the microphone, 20 ms at a time as Opus, onto the line, and the
/// voice's packets off it, played.
@MainActor
protocol CallSounds: AnyObject {
    /// Turns the microphone and the speaker on for `line`. `lost` is told why it can't hear or be heard
    /// for now, a phone call having them, say, and none once it can again.
    func start(_ line: VoiceLine, lost: @escaping @MainActor (String?) -> Void) throws
    /// Hears again, you being there, where something else had the microphone.
    func resume()
    var muted: Bool { get set }
    func stop()
    /// The voice's next packet, from the line, on its thread.
    nonisolated func voice(_ packet: Data, missed: UInt32)
}

/// Opus as a call has it: one channel at 48 kHz, 20 ms to a packet. The codec is iOS's own.
enum Opus {
    static let frames: AVAudioFrameCount = 960
    static let pcm = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false)!
    static let packed: AVAudioFormat = {
        var it = AudioStreamBasicDescription(mSampleRate: 48_000, mFormatID: kAudioFormatOpus, mFormatFlags: 0, mBytesPerPacket: 0, mFramesPerPacket: frames, mBytesPerFrame: 0, mChannelsPerFrame: 1, mBitsPerChannel: 0, mReserved: 0)
        return AVAudioFormat(streamDescription: &it)!
    }()

    /// Runs one buffer through `converter`, which keeps what it needs from each to the next.
    fileprivate static func run(_ converter: AVAudioConverter, _ from: AVAudioBuffer, into out: AVAudioBuffer) -> Bool {
        nonisolated(unsafe) var given = false
        nonisolated(unsafe) let from = from
        var error: NSError?
        let status = converter.convert(to: out, error: &error) { _, state in
            state.pointee = given ? .noDataNow : .haveData
            defer { given = true }
            return given ? nil : from
        }
        return status != .error
    }

    /// Sound into packets. Used on one thread at a time.
    final class Packer {
        private let converter: AVAudioConverter? = {
            let it = AVAudioConverter(from: pcm, to: packed)
            it?.bitRate = 32_000
            return it
        }()

        /// `buffer`, of `frames`, as a packet: none while the codec has nothing whole yet.
        func pack(_ buffer: AVAudioPCMBuffer) -> Data? {
            guard let converter else { return nil }
            let out = AVAudioCompressedBuffer(format: packed, packetCapacity: 1, maximumPacketSize: 1_500)
            guard run(converter, buffer, into: out), out.packetCount > 0, out.byteLength > 0 else { return nil }
            return Data(bytes: out.data, count: Int(out.byteLength))
        }
    }

    /// Packets back into sound. Used on one thread at a time.
    final class Unpacker {
        private let converter = AVAudioConverter(from: packed, to: pcm)

        func unpack(_ packet: Data) -> [Float] {
            guard let converter, !packet.isEmpty else { return [] }
            let from = AVAudioCompressedBuffer(format: packed, packetCapacity: 1, maximumPacketSize: packet.count)
            packet.withUnsafeBytes { from.data.copyMemory(from: $0.baseAddress!, byteCount: packet.count) }
            (from.byteLength, from.packetCount) = (UInt32(packet.count), 1)
            from.packetDescriptions?[0] = .init(mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: UInt32(packet.count))
            // A packet holds 120 ms at the most.
            guard let out = AVAudioPCMBuffer(pcmFormat: pcm, frameCapacity: 5_760), run(converter, from, into: out), let data = out.floatChannelData?[0] else { return [] }
            return Array(UnsafeBufferPointer(start: data, count: Int(out.frameLength)))
        }
    }
}

/// Sound on its way from one thread to one other, neither ever waiting on the other: the system's own
/// threads for the microphone and the speaker stop for nothing. What there's no room for is dropped.
final class SoundRing: @unchecked Sendable {
    private let room: Int
    private let samples: UnsafeMutablePointer<Float>
    /// How many were ever written and read: each changed by its own side alone.
    private let written = Atomic(0)
    private let read = Atomic(0)

    /// With room for `room` samples at least.
    init(room: Int) {
        self.room = max(room, 1)
        samples = .allocate(capacity: self.room)
        samples.initialize(repeating: 0, count: self.room)
    }

    deinit { samples.deallocate() }

    var waiting: Int { written.load(ordering: .acquiring) - read.load(ordering: .acquiring) }

    /// Writes `count` samples: silence without any.
    func write(_ from: UnsafePointer<Float>?, count: Int) {
        let at = written.load(ordering: .relaxed)
        let fits = min(count, room - (at - read.load(ordering: .acquiring)))
        for i in 0..<max(fits, 0) { samples[(at + i) % room] = from?[i] ?? 0 }
        written.store(at + max(fits, 0), ordering: .releasing)
    }

    /// Reads as many as there are, up to `count`: how many.
    func read(into out: UnsafeMutablePointer<Float>, count: Int) -> Int {
        let at = read.load(ordering: .relaxed)
        let there = min(count, written.load(ordering: .acquiring) - at)
        for i in 0..<there { out[i] = samples[(at + i) % room] }
        read.store(at + there, ordering: .releasing)
        return there
    }

    func skip(_ count: Int) { read.store(read.load(ordering: .relaxed) + count, ordering: .releasing) }
}

/// The voice, between its packets coming as the network has them and the speaker taking them on time:
/// it waits for a little to be there before it begins, and again each time it runs dry, and lets go of
/// what piles up, so a stall isn't heard as a voice that's late from then on.
final class VoiceQueue: @unchecked Sendable {
    /// In samples at 48 kHz: 60 ms before it begins, and no more than 400 ms kept, cut to 100.
    static let begins = 2_880, most = 19_200, after = 4_800

    private let ring = SoundRing(room: 96_000)
    /// The speaker's side's alone.
    private var playing = false

    func add(_ sound: [Float]) { sound.withUnsafeBufferPointer { ring.write($0.baseAddress, count: sound.count) } }
    func addSilence(_ count: Int) { ring.write(nil, count: count) }

    /// Fills `out` with what's next, and silence where there's nothing: on the speaker's thread.
    func take(into out: UnsafeMutablePointer<Float>, count: Int) {
        let waiting = ring.waiting
        if waiting > Self.most { ring.skip(waiting - Self.after) }
        if waiting >= Self.begins { playing = true }
        let taken = playing ? ring.read(into: out, count: count) : 0
        for i in taken..<max(count, taken) { out[i] = 0 }
        if taken < count { playing = false }
    }
}

/// Whether you're muted, read on the microphone's thread.
final class MuteSwitch: Sendable {
    private let on = Atomic(false)
    var muted: Bool {
        get { on.load(ordering: .relaxed) }
        set { on.store(newValue, ordering: .relaxed) }
    }
}

/// One microphone's sound, from the system's thread to packets, made on another. Another microphone's,
/// headphones' say, is another of these: each has a rate of its own.
final class MicPipe: @unchecked Sendable {
    private let ring: SoundRing
    private let mute: MuteSwitch
    private let rate: Double
    private let converter: AVAudioConverter?
    private let from: AVAudioFormat?
    private let packer = Opus.Packer()
    private let say: @Sendable (Data) -> Void
    private let timer: any DispatchSourceTimer
    /// What's left of the last packet, on the timer's queue.
    private var whole: [Float] = []

    init(rate: Double, mute: MuteSwitch, say: @escaping @Sendable (Data) -> Void) {
        (self.rate, self.mute, self.say) = (rate, mute, say)
        ring = SoundRing(room: Int(rate))
        from = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false)
        converter = rate == Opus.pcm.sampleRate ? nil : from.flatMap { AVAudioConverter(from: $0, to: Opus.pcm) }
        converter?.primeMethod = .none
        timer = DispatchSource.makeTimerSource(queue: DispatchQueue(label: "dev.codealong.call.microphone", qos: .userInteractive))
        // Looked at as often as it takes to be on time: the microphone's thread can't say there's more.
        timer.schedule(deadline: .now(), repeating: .milliseconds(10), leeway: .milliseconds(2))
        timer.setEventHandler { [weak self] in self?.pack() }
        timer.resume()
    }

    deinit { timer.cancel() }

    /// Takes what the microphone gives, on its own thread. While you're muted that's silence from here
    /// on, so nothing you say then is kept anywhere to go out after.
    func feed(_ list: UnsafePointer<AudioBufferList>, frames: Int) {
        // One channel is enough of a voice: the first has it, cleaned of what the speaker plays.
        ring.write(mute.muted ? nil : list.pointee.mBuffers.mData.map { UnsafePointer($0.assumingMemoryBound(to: Float.self)) }, count: frames)
    }

    func stop() { timer.cancel() }

    private func pack() {
        let waiting = ring.waiting
        guard waiting > 0 else { return }
        let sound = [Float](unsafeUninitializedCapacity: waiting) { buffer, count in count = ring.read(into: buffer.baseAddress!, count: waiting) }
        whole.append(contentsOf: at48(sound))
        let frames = Int(Opus.frames)
        while whole.count >= frames {
            guard let buffer = AVAudioPCMBuffer(pcmFormat: Opus.pcm, frameCapacity: Opus.frames), let to = buffer.floatChannelData?[0] else { return }
            buffer.frameLength = Opus.frames
            for i in 0..<frames { to[i] = whole[i] }
            whole.removeFirst(frames)
            if let packet = packer.pack(buffer) { say(packet) }
        }
    }

    /// `sound` at a call's rate.
    private func at48(_ sound: [Float]) -> [Float] {
        guard let converter, let from else { return sound }
        guard let buffer = AVAudioPCMBuffer(pcmFormat: from, frameCapacity: AVAudioFrameCount(sound.count)), let to = buffer.floatChannelData?[0] else { return [] }
        buffer.frameLength = AVAudioFrameCount(sound.count)
        for (i, sample) in sound.enumerated() { to[i] = sample }
        let room = AVAudioFrameCount((Double(sound.count) * Opus.pcm.sampleRate / rate).rounded(.up)) + 64
        guard let out = AVAudioPCMBuffer(pcmFormat: Opus.pcm, frameCapacity: room), Opus.run(converter, buffer, into: out), let data = out.floatChannelData?[0] else { return [] }
        return Array(UnsafeBufferPointer(start: data, count: Int(out.frameLength)))
    }

    /// Hands the microphone's sound to `pipe`. Made here, on no actor: the system calls it on a thread
    /// of its own, where one made on the main actor would stop the app.
    static func node(_ pipe: MicPipe) -> AVAudioSinkNode {
        AVAudioSinkNode { _, frames, list in
            pipe.feed(list, frames: Int(frames))
            return noErr
        }
    }
}

extension VoiceQueue {
    /// Plays what's in it, called as `MicPipe.node` is.
    static func node(_ queue: VoiceQueue) -> AVAudioSourceNode {
        AVAudioSourceNode(format: Opus.pcm) { _, _, frames, list in
            for buffer in UnsafeMutableAudioBufferListPointer(list) {
                if let data = buffer.mData?.assumingMemoryBound(to: Float.self) { queue.take(into: data, count: Int(frames)) }
            }
            return noErr
        }
    }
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

    func resume() {
        reset = false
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

    func resume() {}
    func stop() { saying?.cancel() }
    nonisolated func voice(_ packet: Data, missed: UInt32) { heard.withLock { $0 += 1 } }
}
