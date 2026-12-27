import SwiftUI

/// Ends a talk: its red mark, as `MicMark` is the microphone's.
struct EndTalkMark: View {
    let size: CGFloat

    var body: some View {
        Image(systemName: "xmark")
            .font(.system(size: size * 0.44, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(.red, in: .circle)
    }
}

/// Talks with a session, or a bot, from its menu: the phone's half of the Mac's Talk.
struct CallButton: View {
    let key: String
    @Environment(Store.self) private var store

    var body: some View {
        if store.calling.on?.key == key {
            Button("End talk", systemImage: "xmark") { store.calling.hangUp() }
        } else if store.canCall(key) {
            Button { Task { await store.calling.start(key) } } label: {
                Label("Talk", systemImage: "waveform")
                Text("Out loud, both ways, hands free")
            }
            .disabled(store.calling.on != nil || store.calling.looking != nil)
        }
    }
}

/// Over the box of who you're talking with: what they're doing, for how long, what's said as
/// captions, Mute and End.
struct CallStrip: View {
    let key: String
    @Environment(Store.self) private var store

    var body: some View {
        let calling = store.calling
        if let on = calling.on, on.key == key {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 9) {
                    Image(systemName: "waveform").font(.footnote.weight(.semibold)).foregroundStyle(.green).accessibilityHidden(true)
                    Text(calling.says).font(.subheadline.weight(.semibold)).lineLimit(2)
                    CallClock(since: on.since)
                    Spacer(minLength: 6)
                    Button { calling.mute() } label: {
                        Image(systemName: calling.muted ? "mic.slash.fill" : "mic.fill")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(calling.muted ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                            .frame(width: 32, height: 32)
                            .background(calling.muted ? AnyShapeStyle(.orange) : AnyShapeStyle(.quaternary), in: .circle)
                            .contentShape(.circle.inset(by: -6))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(calling.muted ? "Unmute" : "Mute")
                    Button { calling.hangUp() } label: { EndTalkMark(size: 32).contentShape(.circle.inset(by: -6)) }
                        .buttonStyle(.plain)
                        .accessibilityLabel("End talk")
                }
                CallCaptions(captions: calling.call?.captions ?? [])
            }
            .padding(.leading, 16)
            .padding(.trailing, 11)
            .padding(.vertical, 10)
            .glassEffect(.regular, in: .rect(cornerRadius: 22))
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .sensoryFeedback(.start, trigger: calling.line) { was, now in was == .connecting && now == .up }
        }
    }
}

/// How long it's been, once it's been answered.
struct CallClock: View {
    let since: Date?

    var body: some View {
        if let since {
            Text(timerInterval: since...since.addingTimeInterval(8 * 60 * 60), countsDown: false)
                .font(.footnote.monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }
}

/// The latest of what's said, yours told from the voice's.
struct CallCaptions: View {
    let captions: [CallCaption]
    var hint = "Say what you want done, or ask how it’s going."

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if captions.isEmpty {
                Text(hint).foregroundStyle(.tertiary)
            }
            ForEach(Array(captions.suffix(3).enumerated()), id: \.offset) { _, caption in
                Text(caption.text)
                    .foregroundStyle(caption.mine ? .secondary : .primary)
                    .lineLimit(caption.saying ? 3 : 6)
                    .truncationMode(caption.saying ? .head : .tail)
                    .padding(.leading, caption.mine ? 18 : 0)
                    .frame(maxWidth: .infinity, alignment: caption.mine ? .trailing : .leading)
                    .multilineTextAlignment(caption.mine ? .trailing : .leading)
                    .accessibilityLabel("\(caption.mine ? "You" : "It") said: \(caption.text)")
            }
        }
        .font(.subheadline)
    }
}

/// On the list, while you're talking: with whom, for how long, and End. A tap opens them; with the
/// queue, what it's about to do is over it, to stop.
struct CallPill: View {
    let open: (String) -> Void
    @Environment(Store.self) private var store

    var body: some View {
        if let on = store.calling.on {
            if let acts = store.calling.call?.queue?.acts, !acts.isEmpty {
                TalkActs(acts: acts)
                    .padding(12)
                    .glassEffect(.regular.tint(Color(.systemBackground).opacity(0.7)), in: .rect(cornerRadius: 22))
                    .padding(.horizontal, 16)
            }
            HStack(spacing: 9) {
                Button { if on.queue { store.calling.showing = true } else { open(store.page(of: on.key)) } } label: {
                    HStack(spacing: 9) {
                        Image(systemName: "waveform").font(.footnote.weight(.semibold)).foregroundStyle(.green)
                        Text(on.name).font(.subheadline.weight(.medium)).lineLimit(1)
                        Spacer(minLength: 4)
                        CallClock(since: on.since).frame(width: 48, alignment: .trailing)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Talking with \(on.name)")
                Button { store.calling.hangUp() } label: { EndTalkMark(size: 30) }
                    .buttonStyle(.plain)
                    .accessibilityLabel("End talk")
            }
            .padding(.leading, 16)
            .padding(.trailing, 9)
            .frame(height: 46)
            .glassEffect(.regular.tint(Color(.systemBackground).opacity(0.7)), in: .capsule)
            .padding(.horizontal, 16)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }
}

private struct AsksToCall: ViewModifier {
    let key: String
    @Environment(Store.self) private var store

    func body(content: Content) -> some View {
        let calling = store.calling
        // Which Mac's queue isn't known until it has answered.
        let its = { (asked: String) in key == Calling.queueKey ? isQueueTalk(key: asked) : asked == key }
        let shows = Binding { calling.ask.map { its($0.key) } ?? false } set: { if !$0 { calling.ask = nil } }
        content.alert(calling.ask?.title ?? "", isPresented: shows, presenting: calling.ask) { ask in
            Button("Not now", role: .cancel) {}
            Button("Talk") { Task { await calling.goOn(ask) } }
        } message: { ask in
            Text("What you say goes to \(ask.with.audioGoesTo)’s voice, \(isQueueTalk(key: ask.key) ? "as does what waits on you as you go through it: names, prompts, todos, what your agents said, and what they ask or wait to run. Your words, the names and what the one you’re on asks go to your Mac’s decision model too" : "as do recent messages here and the replies it reads out"). It uses \(ask.with.account)’s plan while you’re connected, quiet or not. Codealong keeps no audio.")
        }
    }
}

extension View {
    /// Says where what you say goes before the first talk with `key`, and begins once you say so.
    func asksToCall(_ key: String) -> some View { modifier(AsksToCall(key: key)) }
}
