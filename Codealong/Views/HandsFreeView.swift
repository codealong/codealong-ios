import SwiftUI

/// Going through Queue hands-free (`HandsFree`): the session it's on, what it's saying and what it
/// hears, large enough for a glance, and three buttons for when a word won't do.
struct HandsFreeView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var hands: HandsFree

    init(store: Store, project: String) {
        _hands = State(initialValue: HandsFree(store: store, project: project))
    }

    var body: some View {
        VStack(spacing: 0) {
            top
            Spacer(minLength: 16)
            middle
            Spacer(minLength: 16)
            if !ended { buttons }
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground))
        // Its own task: the screen going away ends it, and a locked phone doesn't.
        .task { await hands.run() }
        .onChange(of: hands.phase) { _, phase in
            // Opened a session, or told to stop: this gives way to it.
            if phase == .finished, hands.left > 0 { dismiss() }
        }
        .sensoryFeedback(.impact(weight: .light), trigger: hands.phase == .listening) { _, now in now }
        .sensoryFeedback(.success, trigger: hands.sent)
    }

    private var ended: Bool {
        switch hands.phase {
        case .finished, .problem: true
        default: false
        }
    }

    private var top: some View {
        HStack {
            Text(ended || hands.left == 0 ? "Hands-free" : hands.left == 1 ? "Last one" : "\(hands.left) waiting")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
                .contentTransition(.numericText())
            Spacer()
            Button { dismiss() } label: {
                Image(systemName: "xmark")
                    .font(.body.weight(.medium))
                    .frame(width: 36, height: 32)
            }
            .buttonStyle(.glass)
            .accessibilityLabel("Stop")
        }
        .animation(.snappy, value: hands.left)
    }

    @ViewBuilder
    private var middle: some View {
        switch hands.phase {
        case .problem(let why):
            ContentUnavailableView("Can’t go hands-free", systemImage: "mic.slash", description: Text(why))
        case .finished:
            ContentUnavailableView("Nothing else waits on you", systemImage: "checkmark.circle", description: Text(hands.sent == 0 ? "" : hands.sent == 1 ? "You answered one." : "You answered \(hands.sent)."))
        default:
            VStack(spacing: 18) {
                if let row = hands.row { who(row) }
                Text(hands.confirming || hands.phase == .listening && !hands.heard.isEmpty ? "“\(hands.heard)”" : hands.saying)
                    .font(.title2.weight(.medium))
                    .foregroundStyle(hands.phase == .listening && hands.heard.isEmpty ? .secondary : .primary)
                    .multilineTextAlignment(.center)
                    .lineLimit(10)
                    .minimumScaleFactor(0.7)
                    .frame(maxWidth: .infinity)
                    .contentTransition(.opacity)
                    .animation(.smooth(duration: 0.2), value: hands.saying)
                Doing(phase: hands.phase)
            }
            .contentShape(.rect)
            .onTapGesture { hands.press() }
            .accessibilityAction { hands.press() }
        }
    }

    private func who(_ row: SessionRow) -> some View {
        VStack(spacing: 8) {
            if let emblem = row.emblem {
                EmblemView(emblem: emblem, mac: row.device, size: 52)
            }
            Text(row.title)
                .font(.headline)
                .multilineTextAlignment(.center)
                .lineLimit(2)
            Text(projectTitle(row.project))
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
        .id(row.key)
        .transition(.push(from: .trailing))
        .animation(.snappy, value: row.key)
    }

    private var buttons: some View {
        VStack(spacing: 14) {
            HStack(spacing: 28) {
                button("Repeat", "arrow.counterclockwise") { hands.press(.repeat) }
                Button { hands.press() } label: {
                    Image(systemName: middleSymbol)
                        .font(.system(size: 30, weight: .semibold))
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 64, height: 64)
                }
                .buttonStyle(.glassProminent)
                .clipShape(.circle)
                .accessibilityLabel(middleWords)
                button("Next", "forward.end.fill") { hands.press(.next) }
            }
            Text("Say “next”, “more”, “repeat”, “open it” or “stop”")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
    }

    private var middleSymbol: String {
        switch hands.phase {
        case .listening: "checkmark"
        case .paused: "play.fill"
        default: "mic.fill"
        }
    }

    private var middleWords: String {
        switch hands.phase {
        case .listening: "That’s all I’m saying"
        case .paused: "Go on"
        default: "Speak now"
        }
    }

    private func button(_ title: String, _ symbol: String, act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Image(systemName: symbol)
                .font(.title3.weight(.medium))
                .frame(width: 48, height: 48)
        }
        .buttonStyle(.glass)
        .clipShape(.circle)
        .accessibilityLabel(title)
    }
}

/// What it's doing, in a word: speaking, listening, or waiting for you.
private struct Doing: View {
    let phase: HandsFree.Phase

    var body: some View {
        Label(words, systemImage: symbol)
            .font(.subheadline.weight(.medium))
            .foregroundStyle(phase == .listening ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            .symbolEffect(.variableColor.iterative, isActive: phase == .listening || phase == .speaking)
            .contentTransition(.opacity)
            .animation(.snappy, value: phase)
    }

    private var words: String {
        switch phase {
        case .starting: "Getting ready"
        case .speaking: "Speaking"
        case .listening: "Listening"
        case .sending: "Sending"
        case .paused: "Paused, microphone off"
        case .finished, .problem: ""
        }
    }

    private var symbol: String {
        switch phase {
        case .listening: "mic.fill"
        case .paused: "pause.fill"
        case .sending: "arrow.up"
        default: "waveform"
        }
    }
}
