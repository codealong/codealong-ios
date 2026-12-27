import SwiftUI

/// Talking with everything that waits on you (`Calling.startWithQueue`): the one it's on, large enough
/// for a glance, what's said, and what it's about to do as you, with the time you have to stop it.
/// Put away, it goes on, and the pill on the list comes back to it (`CallPill`).
struct TalkView: View {
    @Environment(Store.self) private var store

    var body: some View {
        let calling = store.calling
        let queue = calling.call?.queue
        VStack(spacing: 0) {
            top(queue)
            Spacer(minLength: 16)
            VStack(spacing: 20) {
                if let queue, let at = queue.at { Who(at: at, title: queue.title) { calling.showing = false; store.open(page: at) } }
                Label(calling.says, systemImage: symbol(calling))
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(calling.lost == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.orange))
                    .symbolEffect(.variableColor.iterative, isActive: calling.line == .up && !calling.muted)
                    .contentTransition(.opacity)
                    .multilineTextAlignment(.center)
            }
            Spacer(minLength: 16)
            CallCaptions(captions: calling.call?.captions ?? [], hint: "It says what waits, and does what you say: “next”, “tell it to…”, “merge it”, “snooze it until tomorrow”.")
                .font(.body)
            if let asked = queue?.asked, !asked.isEmpty {
                Label("Asked \(asked.joined(separator: ", "))", systemImage: "clock")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 12)
            }
            Spacer(minLength: 16)
            if let acts = queue?.acts, !acts.isEmpty {
                TalkActs(acts: acts).padding(.bottom, 20).transition(.move(edge: .bottom).combined(with: .opacity))
            }
            buttons(calling)
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground))
        .animation(.snappy, value: queue?.at)
        .animation(.snappy, value: queue?.acts.map(\.id))
        .sensoryFeedback(.start, trigger: calling.line) { was, now in was == .connecting && now == .up }
        // Something is about to be done, which a glance can stop.
        .sensoryFeedback(.warning, trigger: queue?.acts.count ?? 0) { was, now in now > was }
    }

    private func top(_ queue: TalkQueue?) -> some View {
        HStack {
            Text(queue.map { $0.left == 0 ? "Nothing left" : $0.left == 1 ? "Last one" : "\($0.left) left" } ?? "Talk")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
                .contentTransition(.numericText())
            CallClock(since: store.calling.on?.since)
            Spacer()
            Button { store.calling.showing = false } label: {
                Image(systemName: "chevron.down")
                    .font(.body.weight(.medium))
                    .frame(width: 36, height: 32)
            }
            .buttonStyle(.glass)
            .accessibilityLabel("Put away, and go on talking")
        }
        .animation(.snappy, value: queue?.left)
    }

    private func symbol(_ calling: Calling) -> String {
        if calling.lost != nil { return "exclamationmark.triangle.fill" }
        return calling.muted ? "mic.slash.fill" : "waveform"
    }

    private func buttons(_ calling: Calling) -> some View {
        HStack(spacing: 36) {
            Button { calling.mute() } label: {
                Image(systemName: calling.muted ? "mic.slash.fill" : "mic.fill")
                    .font(.system(size: 24, weight: .semibold))
                    .foregroundStyle(calling.muted ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                    .frame(width: 64, height: 64)
                    .background(calling.muted ? AnyShapeStyle(.orange) : AnyShapeStyle(.quaternary), in: .circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(calling.muted ? "Unmute" : "Mute")
            Button { calling.hangUp() } label: { EndTalkMark(size: 64) }
                .buttonStyle(.plain)
                .accessibilityLabel("End talk")
        }
    }
}

/// The one it's on, as Queue lists it here; a tap opens its page. One this phone doesn't list yet
/// shows by what its Mac calls it.
private struct Who: View {
    let at: String
    let title: String
    let open: () -> Void
    @Environment(Store.self) private var store

    var body: some View {
        let row = store.rows([at]).first
        let pr = at.hasPrefix(PrView.prefix) ? store.pr(String(at.dropFirst(PrView.prefix.count))) : nil
        let project = row?.project ?? pr?.project ?? store.dueTodo(at)?.project
        Button(action: open) {
            VStack(spacing: 8) {
                if let row, let emblem = row.emblem {
                    EmblemView(emblem: emblem, mac: row.device, size: 52)
                } else {
                    Image(systemName: at.hasPrefix(PrView.prefix) ? "arrow.triangle.pull" : at.hasPrefix(DueTodoSheet.prefix) ? "checklist" : "bubble.left.and.text.bubble.right")
                        .font(.system(size: 34, weight: .medium))
                        .foregroundStyle(.secondary)
                        .frame(height: 52)
                }
                Text(title)
                    .font(.title3.weight(.semibold))
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                if let project {
                    Text(projectTitle(project)).font(.subheadline).foregroundStyle(.secondary)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Opens it")
        .id(at)
        .transition(.push(from: .trailing))
    }
}

/// What a talk with the queue is about to do as you, each with Cancel, which fills as the time you
/// have to press it runs out, and stands still while you speak; and Now, which has it done at once.
struct TalkActs: View {
    let acts: [TalkAct]
    @Environment(Store.self) private var store

    var body: some View {
        VStack(spacing: 10) {
            ForEach(acts, id: \.id) { act in
                HStack(spacing: 10) {
                    Text(act.label)
                        .font(.subheadline.weight(.medium))
                        .lineLimit(3)
                        // Over the list, whose bar would give it a line.
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Now") { store.calling.ask(.now(act: act.id)) }
                        .font(.subheadline)
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 8)
                        .contentShape(.rect)
                        .accessibilityLabel("Do it now: \(act.label)")
                    Button { store.calling.ask(.cancel(act: act.id)) } label: {
                        Text("Cancel")
                            .font(.subheadline.weight(.semibold))
                            .frame(width: 96, height: 40)
                            .background { Filling(act: act) }
                            .clipShape(.capsule)
                            .overlay { Capsule().strokeBorder(.orange, lineWidth: 1.5) }
                            .contentShape(.capsule)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Cancel: \(act.label)")
                }
            }
        }
    }
}

/// How much of an act's time has gone, over its button.
private struct Filling: View {
    let act: TalkAct
    @Environment(Store.self) private var store

    var body: some View {
        TimelineView(.animation(paused: act.held)) { now in
            let gone = 1 - store.calling.left(act, at: now.date) / max(0.001, Double(act.forMs) / 1000)
            GeometryReader { room in
                Rectangle().fill(.orange.opacity(0.3)).frame(width: room.size.width * min(1, max(0, gone)))
            }
        }
    }
}
