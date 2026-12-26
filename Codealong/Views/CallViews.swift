import SwiftUI

/// Hangs up: a call's red mark, as `MicMark` is the microphone's.
private struct HangUpMark: View {
    let size: CGFloat

    var body: some View {
        Image(systemName: "phone.down.fill")
            .font(.system(size: size * 0.44, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(.red, in: .circle)
    }
}

/// Calls a session, or a bot, from its menu: the phone's half of the Mac's Call.
struct CallButton: View {
    let key: String
    @Environment(Store.self) private var store

    var body: some View {
        if store.calling.on?.key == key {
            Button("Hang up", systemImage: "phone.down") { store.calling.hangUp() }
        } else if store.canCall(key) {
            Button { Task { await store.calling.start(key) } } label: {
                Label("Call", systemImage: "phone")
                Text("Talk with it out loud, hands free")
            }
            .disabled(store.calling.on != nil || store.calling.looking != nil)
        }
    }
}

/// Over the box of who you're on a call with: what they're doing, for how long, what's said as
/// captions, Mute and Hang up.
struct CallStrip: View {
    let key: String
    @Environment(Store.self) private var store

    var body: some View {
        let calling = store.calling
        if let on = calling.on, on.key == key {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 9) {
                    Image(systemName: "phone.fill").font(.footnote).foregroundStyle(.green).accessibilityHidden(true)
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
                    Button { calling.hangUp() } label: { HangUpMark(size: 32).contentShape(.circle.inset(by: -6)) }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Hang up")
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
private struct CallClock: View {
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
private struct CallCaptions: View {
    let captions: [CallCaption]

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if captions.isEmpty {
                Text("Say what you want done, or ask how it’s going.").foregroundStyle(.tertiary)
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

/// On the list, while you're on a call: with whom, for how long, and Hang up. A tap opens them.
struct CallPill: View {
    let open: (String) -> Void
    @Environment(Store.self) private var store

    var body: some View {
        if let on = store.calling.on {
            HStack(spacing: 9) {
                Button { open(store.page(of: on.key)) } label: {
                    HStack(spacing: 9) {
                        Image(systemName: "phone.fill").font(.footnote).foregroundStyle(.green)
                        Text(on.name).font(.subheadline.weight(.medium)).lineLimit(1)
                        Spacer(minLength: 4)
                        CallClock(since: on.since).frame(width: 48, alignment: .trailing)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("On a call with \(on.name)")
                Button { store.calling.hangUp() } label: { HangUpMark(size: 30) }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Hang up")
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
        let shows = Binding { calling.ask?.key == key } set: { if !$0 { calling.ask = nil } }
        content.alert(calling.ask?.title ?? "", isPresented: shows, presenting: calling.ask) { ask in
            Button("Not now", role: .cancel) {}
            Button("Call") { Task { await calling.goOn(ask) } }
        } message: { ask in
            Text("What you say on a call goes to \(ask.with.audioGoesTo)’s voice, as do recent messages here and the replies it reads out. It uses \(ask.with.account)’s plan while you’re connected, quiet or not. Codealong keeps no audio.")
        }
    }
}

extension View {
    /// Says where what you say goes before the first call to `key`, and calls once you say so.
    func asksToCall(_ key: String) -> some View { modifier(AsksToCall(key: key)) }
}
