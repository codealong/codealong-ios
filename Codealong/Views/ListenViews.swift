import SwiftUI

/// The microphone's face, in a box: red and a square while it hears.
struct MicMark: View {
    var on = false
    var busy = false
    let size: CGFloat

    var body: some View {
        ZStack {
            Circle().fill(on ? AnyShapeStyle(.red) : AnyShapeStyle(Color.accentColor))
            if busy {
                ProgressView().controlSize(.small).tint(.white)
            } else {
                Image(systemName: on ? "stop.fill" : "mic.fill")
                    .font(.system(size: size * (on ? 0.38 : 0.46), weight: .semibold))
                    .foregroundStyle(.white)
            }
        }
        .frame(width: size, height: size)
    }
}

/// Has a session listen, from its box: a tap talks with it, and held, it offers what else it can do
/// with what it hears, as the Mac's Listen… does. Once it listens, `ListeningStrip` stops it.
struct ListenButton: View {
    /// The session's key.
    let key: String
    /// Whom Call in its menu calls: a bot by its address, for one's session.
    var calls: String?
    let size: CGFloat
    @Environment(Store.self) private var store
    @State private var asking = false

    var body: some View {
        Menu {
            // The menu opens up from the box: the nearest the finger is the first.
            CallButton(key: calls ?? key)
            Divider()
            ListenKinds(key: key, kinds: [.custom, .requests, .coach, .notes, .talk], asking: $asking)
        } label: {
            MicMark(size: size).contentShape(.circle.inset(by: -replyInset))
        } primaryAction: {
            Task { await store.listening.start(key, as: .talk) }
        }
        .menuOrder(.fixed)
        .buttonStyle(.plain)
        .accessibilityLabel("Talk to it")
        .accessibilityHint("Hold for notes and more")
        .asksWhatToHear(for: key, $asking)
    }
}

/// What a session can do with what it hears, as a menu's rows.
struct ListenKinds: View {
    let key: String
    var kinds: [ListenRole] = [.talk, .notes, .coach, .requests, .custom]
    /// Your own words are asked for first (`asksWhatToHear`).
    @Binding var asking: Bool
    @Environment(Store.self) private var store

    var body: some View {
        ForEach(kinds, id: \.self) { role in
            Button {
                if role == .custom { asking = true } else { Task { await store.listening.start(key, as: role) } }
            } label: {
                Label(role.title, systemImage: role.symbol)
                Text(role.hint)
            }
        }
    }
}

private struct AsksWhatToHear: ViewModifier {
    let key: String
    @Binding var asking: Bool
    @State private var prompt = ""
    @Environment(Store.self) private var store

    func body(content: Content) -> some View {
        content.alert("What should it do with what it hears?", isPresented: $asking) {
            TextField("Write down every number", text: $prompt)
            Button("Cancel", role: .cancel) {}
            Button("Start listening") { Task { await store.listening.start(key, as: .custom, prompt: prompt) } }
                .disabled(prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        } message: {
            Text("It hears through this phone, and is told as people pause.")
        }
    }
}

extension View {
    /// Asks what session `key` should do with what it hears, then has it listen for that.
    func asksWhatToHear(for key: String, _ asking: Binding<Bool>) -> some View { modifier(AsksWhatToHear(key: key, asking: asking)) }
}

/// Over a session's box while it listens through this phone: what it's doing, for how long, how loud
/// it is, the words as they're heard, and what a coach would have you see.
struct ListeningStrip: View {
    @Environment(Store.self) private var store

    var body: some View {
        let listening = store.listening
        if let on = listening.on {
            VStack(alignment: .leading, spacing: 7) {
                HStack(spacing: 8) {
                    Circle().fill(.red).frame(width: 9, height: 9)
                    Text(listening.finishing ? "Finishing…" : listening.starting ? "Starting…" : on.role.doing).font(.subheadline.weight(.semibold))
                    Text(timerInterval: on.since...on.since.addingTimeInterval(8 * 60 * 60), countsDown: false)
                        .font(.footnote.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Spacer(minLength: 6)
                    Loudness(level: listening.level)
                    Button { Task { await listening.stop() } } label: { MicMark(on: true, size: 30).contentShape(.circle.inset(by: -8)) }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Stop listening")
                }
                if let cue = listening.cue, on.role != .talk {
                    Text(cue).font(.callout).lineLimit(4).frame(maxWidth: .infinity, alignment: .leading)
                }
                if let note = listening.note {
                    Label(note, systemImage: "exclamationmark.circle").font(.footnote).foregroundStyle(.orange)
                } else {
                    Text(listening.saying.isEmpty ? (listening.said.isEmpty ? "What’s said shows here as it’s heard." : listening.said) : listening.saying)
                        .font(.subheadline)
                        .foregroundStyle(listening.saying.isEmpty && listening.said.isEmpty ? .tertiary : listening.saying.isEmpty ? .secondary : .primary)
                        .lineLimit(2)
                        .truncationMode(.head)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(.leading, 16)
            .padding(.trailing, 11)
            .padding(.vertical, 10)
            .glassEffect(.regular, in: .rect(cornerRadius: 22))
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .sensoryFeedback(.start, trigger: listening.starting) { was, now in was && !now }
        }
    }
}

/// How loud it is, as bars that rise and fall with it.
private struct Loudness: View {
    let level: Double
    private static let shape: [Double] = [0.45, 0.8, 1, 0.65, 0.9, 0.5, 0.75]

    var body: some View {
        // Speech is quiet as levels go: its root shows it.
        let loud = min(1, level.squareRoot() * 1.9)
        HStack(spacing: 2.5) {
            ForEach(Array(Self.shape.enumerated()), id: \.offset) { _, part in
                Capsule().fill(Color.accentColor).frame(width: 2.8, height: 3 + 17 * loud * part)
            }
        }
        .frame(height: 20)
        .animation(.easeOut(duration: 0.12), value: level)
        .accessibilityHidden(true)
    }
}

/// On the list, while a session listens: which, for how long, and Stop. A tap opens it.
struct ListeningPill: View {
    let open: (String) -> Void
    @Environment(Store.self) private var store

    var body: some View {
        if let on = store.listening.on {
            HStack(spacing: 9) {
                Button { open(on.key) } label: {
                    HStack(spacing: 9) {
                        Circle().fill(.red).frame(width: 9, height: 9)
                        Text("\(on.role.doing) · \(store.row(on.key)?.title ?? "a session")").font(.subheadline.weight(.medium)).lineLimit(1)
                        Spacer(minLength: 4)
                        Text(timerInterval: on.since...on.since.addingTimeInterval(8 * 60 * 60), countsDown: false)
                            .font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
                            .frame(width: 48, alignment: .trailing)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                Button { Task { await store.listening.stop() } } label: { MicMark(on: true, size: 30) }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Stop listening")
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

/// Speaking into a box: the words go in as they're heard, for you to read over and send. Nothing is
/// sent by it.
@MainActor @Observable
final class Dictation {
    private(set) var on = false
    private(set) var note: String?
    @ObservationIgnored private var ear: (any Hears)?
    /// The microphone isn't heard now, whatever the words' model says of itself.
    @ObservationIgnored private var lost = false

    /// The ones hearing, or about to: a window each, on an iPad.
    private static var going: [Dictation] = []

    /// Stops them all, their last words in their boxes: something else has the microphone next.
    static func stopAll() async {
        // The ones there are now: one begun while they stop is somebody else's to stop.
        for one in going { await one.stop() }
    }

    /// Hears until `stop`, putting what's said after what `box` holds (the core's `dictate`).
    func start(into box: Binding<String>, hints: [String], failed: @escaping (String) -> Void) async {
        guard !on else { return }
        (on, note, lost) = (true, nil, false)
        Self.going.append(self)
        defer { if !on { Self.going.removeAll { $0 === self } } }
        let ear: any Hears = ScriptedEar.scripted().map { ScriptedEar($0) } ?? PhoneEar()
        self.ear = ear
        var last = Dictated(text: box.wrappedValue, stands: box.wrappedValue, taken: "", heard: "")
        let write = { (words: String, settled: Bool) in
            last = dictate(last: last, shown: box.wrappedValue, words: words, settled: settled)
            if box.wrappedValue != last.text { box.wrappedValue = last.text }
        }
        do {
            try await ear.start(hints: hints) { [weak self] event in
                // Let go of (`leave`), what it still makes of the last words changes nothing.
                guard let self, self.ear === ear else { return }
                switch event {
                case .partial(let words): if !words.isEmpty { write(words, false) }
                case .final(let words, _, _): write(words, true)
                case .waiting(let why): if !lost { note = why }
                case .lost(let why): (note, lost) = (why, true)
                case .ready: if !lost { note = nil }
                case .back: (note, lost) = (nil, false)
                case .broken(let why):
                    leave()
                    failed(why)
                case .level: break
                }
            }
        } catch {
            guard self.ear === ear else { return }
            (on, self.ear) = (false, nil)
            if !(error is CancellationError) { failed(words(error)) }
        }
    }

    /// Stops once the last words are in the box.
    func stop() async {
        guard let ear else { return }
        await ear.stop()
        // Left meanwhile, and maybe begun again, which is still going.
        guard self.ear === ear else { return }
        (on, note, self.ear) = (false, nil, nil)
        Self.going.removeAll { $0 === self }
    }

    /// Stops at once, the box as it stands: what you press then is for the words you see.
    func leave() {
        guard let ear else { return }
        (on, note, self.ear) = (false, nil, nil)
        Self.going.removeAll { $0 === self }
        Task { await ear.stop() }
    }
}
