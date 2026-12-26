// Checks what a call's sound goes through (Codealong/CallPipes.swift), on this Mac, off the main thread
// as iOS calls it: scripts/check-sound.sh.
@preconcurrency import AVFoundation
import os

@main
struct CheckSound {
    static func main() {
        ring()
        for rate in [48_000.0, 44_100.0, 24_000.0] {
            microphone(rate, onlyMuted: false)
            microphone(rate, onlyMuted: true)
        }
        voice()
        exit(failed.withLock { $0 } ? 1 : 0)
    }

    private static let failed = OSAllocatedUnfairLock(initialState: false)

    private static func check(_ ok: Bool, _ what: String) {
        print(ok ? "ok   " : "FAIL ", what)
        if !ok { failed.withLock { $0 = true } }
    }

    /// Every sample written on one thread is read on another, in order.
    private static func ring() {
        let ring = SoundRing(room: 1_000)
        let total = 400_000
        Thread.detachNewThread {
            var n = 0
            while n < total {
                let count = min(137, total - n)
                guard 1_000 - ring.waiting >= count else { continue }
                let part = (0..<count).map { Float((n + $0) % 1_021) }
                part.withUnsafeBufferPointer { ring.write($0.baseAddress, count: count) }
                n += count
            }
        }
        var (got, whole, out) = (0, true, [Float](repeating: 0, count: 97))
        while got < total {
            let n = out.withUnsafeMutableBufferPointer { ring.read(into: $0.baseAddress!, count: 97) }
            for i in 0..<n where out[i] != Float((got + i) % 1_021) { whole = false }
            got += n
        }
        check(whole, "sound goes from one thread to another whole and in order")
    }

    /// Three seconds of a tone from a microphone at `rate`, muted for the second of them; or a tone in
    /// that second alone, none of which may come out, then or after.
    private static func microphone(_ rate: Double, onlyMuted: Bool) {
        let mute = MuteSwitch()
        let packets = OSAllocatedUnfairLock(initialState: [Data]())
        let pipe = MicPipe(rate: rate, mute: mute) { packet in packets.withLock { $0.append(packet) } }
        let over = DispatchSemaphore(value: 0)
        Thread.detachNewThread {
            let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1)!
            let one = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 480)!
            one.frameLength = 480
            var phase = 0.0
            for i in 0..<Int(rate * 3 / 480) {
                if i == Int(rate / 480) { mute.muted = true }
                if i == Int(rate * 2 / 480) { mute.muted = false }
                let says = !onlyMuted || mute.muted
                for k in 0..<480 {
                    one.floatChannelData![0][k] = says ? Float(sin(phase)) * 0.5 : 0
                    phase += 2 * .pi * 440 / rate
                }
                pipe.feed(one.audioBufferList, frames: 480)
                Thread.sleep(forTimeInterval: 480 / rate / 4)
            }
            over.signal()
        }
        over.wait()
        Thread.sleep(forTimeInterval: 0.2)
        pipe.stop()
        let unpacker = Opus.Unpacker()
        let sound = packets.withLock { $0 }.flatMap { unpacker.unpack($0) }
        let loud = { (from: Double, to: Double) -> Float in
            let part = sound[min(Int(from * 48_000), sound.count)..<min(Int(to * 48_000), sound.count)]
            return part.isEmpty ? 0 : (part.reduce(0) { $0 + $1 * $1 } / Float(part.count)).squareRoot()
        }
        let at = "a microphone at \(Int(rate)) Hz"
        if onlyMuted { return check(!sound.isEmpty && loud(0, 3) < 0.0005, "\(at) lets out nothing said while you're muted, then or after") }
        check(abs(Double(sound.count) / 48_000 - 3) < 0.15, "\(at) loses nothing")
        check(loud(0.2, 0.9) > 0.2 && loud(2.2, 2.8) > 0.2, "\(at) is heard")
        check(loud(1.15, 1.85) < 0.002, "\(at) isn't while you're muted")
    }

    /// How the voice is played: `take` is 10 ms of it, as the one sample it's all of, or nil.
    private static func voice() {
        let queue = VoiceQueue()
        let say = { (ms: Int, sample: Float) in queue.add([Float](repeating: sample, count: ms * 48)) }
        let take = { () -> Float? in
            var out = [Float](repeating: 9, count: 480)
            out.withUnsafeMutableBufferPointer { queue.take(into: $0.baseAddress!, count: 480) }
            return out.allSatisfy { $0 == out[0] } ? out[0] : nil
        }
        say(20, 1)
        check(take() == 0, "the voice waits for a little to be there")
        say(40, 1)
        check((0..<6).allSatisfy { _ in take() == 1 } && take() == 0, "then plays, and is silent once it runs dry")
        say(900, 1)
        var played = 0
        while take() == 1 { played += 1 }
        check(played <= 10, "what piles up is let go of")
        // A phone call has the speaker for far longer than is kept, then it's back.
        for _ in 0..<500 { say(20, 2) }
        queue.startOver()
        check(take() == 0, "what was said while the speaker was away isn't played after")
        say(60, 3)
        check(take() == 3, "what's said next is")
    }
}
