import SwiftUI
import WatchKit

/// One session or bot: what it says now, read out if you like, and your answer to it. Kept up to
/// date while it's shown, so what comes back shows here.
struct TurnView: View {
    /// As the list has it, until it's read.
    let row: WristRow
    let go: (WristRow) -> Void
    let done: () -> Void
    @Environment(Wrist.self) private var wrist
    @State private var turn: WristTurn?
    @State private var problem: String?
    /// What's picked for each question, or said.
    @State private var picks: [Int: [String]] = [:]
    @State private var said: Said?
    @State private var sending = false
    @State private var aloud = ReadsOut()

    private var now: WristRow { turn?.row ?? row }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 7) {
                    Face(row: now, size: 26)
                    Text(now.title).font(.headline).lineLimit(3)
                }
                if let turn {
                    if now.state == .working { Label("Working", systemImage: "circle.dotted").symbolEffect(.rotate).font(.footnote).foregroundStyle(.green) }
                    if now.state == .error { Label("It stopped on an error", systemImage: "exclamationmark.triangle").font(.footnote).foregroundStyle(.red) }
                    ForEach(Array(turn.says.enumerated()), id: \.offset) { _, piece in
                        Text(piece).foregroundStyle(now.state == .working ? .secondary : .primary).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if turn.look {
                        Label("Answer this one on your iPhone.", systemImage: "iphone").font(.footnote).foregroundStyle(.orange)
                    }
                    ForEach(Array(turn.asks.enumerated()), id: \.offset) { i, question in
                        QuestionView(question: question, picked: picks[i] ?? [], sending: sending) { pick(i, question, $0) }
                    }
                    if turn.asks.count > 1 || turn.asks.first?.many == true {
                        Button { Task { await answer() } } label: { sending ? AnyView(ProgressView()) : AnyView(Text("Answer")) }
                            .buttonStyle(.borderedProminent)
                            .disabled(sending || turn.asks.indices.contains { picks[$0]?.isEmpty != false })
                    }
                    if let cannot = turn.cannot { Text(cannot).font(.footnote).foregroundStyle(.orange) }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
                if let problem { Text(problem).font(.footnote).foregroundStyle(.orange) }
            }
            .padding(.horizontal, 4)
        }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button(aloud.on ? "Stop reading" : "Read it out", systemImage: aloud.on ? "stop.fill" : "speaker.wave.2") {
                    aloud.on ? aloud.stop() : aloud.say(aloudWords)
                }
                .disabled(aloudWords.isEmpty)
            }
            ToolbarItemGroup(placement: .bottomBar) {
                // Its questions take their own answers, and what needs the iPhone takes none here.
                if let turn, turn.asks.isEmpty, !turn.look, turn.cannot == nil {
                    Button("Reply", systemImage: "mic.fill") { Task { await reply() } }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.glassProminent)
                        .buttonBorderShape(.circle)
                        .tint(.accentColor)
                }
                if let next = wrist.next(after: row.key) {
                    Button("Next", systemImage: "arrow.forward") {
                        wrist.goneOn(from: now)
                        go(next)
                    }
                    .accessibilityLabel("Next, \(next.title)")
                }
            }
        }
        .task {
            await read()
            if Check.press.contains("reply") { await reply() }
            if let n = Check.press.compactMap({ $0.hasPrefix("pick:") ? Int($0.dropFirst(5)) : nil }).first, let ask = turn?.asks.first, ask.choices.indices.contains(n - 1) { pick(0, ask, ask.choices[n - 1].label) }
            while !Task.isCancelled {
                await read()
                try? await Task.sleep(for: .seconds(now.state == .working ? 3 : 10))
            }
        }
        .onDisappear { aloud.stop() }
        .sheet(item: $said) { words in
            SayView(said: words) { _ in
                said = nil
                // It has it, whatever was read of it a moment ago.
                turn?.row.state = .working
                turn?.says = ["It has your message."]
                Task { await read() }
            }
        }
    }

    /// What's read out: what it says, then what it asks and its choices.
    private var aloudWords: [String] {
        guard let turn, now.state != .working else { return [] }
        return turn.says + turn.asks.flatMap { [$0.question] + $0.choices.map(\.label) }
    }

    private func read() async {
        // Left as it was while you pick or speak.
        guard !sending, said == nil else { return }
        switch await wrist.ask(.read(key: row.key)) {
        case .turn(let read):
            let was = turn
            if read.mark != was?.mark || read.asks != was?.asks { picks = [:] }
            // It answered while you looked: a tap on the wrist says so.
            if was?.row.state == .working, read.row.state != .working { WKInterfaceDevice.current().play(.notification) }
            (turn, problem) = (read, nil)
        case .no(let why): problem = why
        default: break
        }
    }

    private func reply() async {
        guard let turn, let words = await Dictate.words() else { return }
        said = Said(to: .row(now, mark: turn.mark), text: words)
    }

    private func pick(_ i: Int, _ question: WristQuestion, _ words: String) {
        if question.many, question.choices.contains(where: { $0.label == words }) {
            var now = picks[i] ?? []
            if let at = now.firstIndex(of: words) { now.remove(at: at) } else { now.append(words) }
            picks[i] = now
        } else {
            picks[i] = [words]
        }
        // One question with one answer goes as it's picked, as on the iPhone.
        if turn?.asks.count == 1, !question.many { Task { await answer() } }
    }

    private func answer() async {
        guard let turn, !sending else { return }
        sending = true
        problem = nil
        let went = await wrist.ask(.answer(key: row.key, mark: turn.mark, picks: turn.asks.indices.map { picks[$0] ?? [] }))
        sending = false
        switch went {
        case .went(.not(let why)), .no(let why):
            WKInterfaceDevice.current().play(.failure)
            picks = [:]
            await read()
            problem = why
        default:
            WKInterfaceDevice.current().play(.success)
            await read()
            await wrist.refresh()
        }
    }
}

/// A question, with its choices to press, and your own words where it takes them.
private struct QuestionView: View {
    let question: WristQuestion
    let picked: [String]
    let sending: Bool
    let pick: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(question.question).font(.body.weight(.medium))
            ForEach(question.choices, id: \.self) { choice in
                Button { pick(choice.label) } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(choice.label)
                            if let about = choice.about, !about.isEmpty { Text(about).font(.caption2).foregroundStyle(.secondary).lineLimit(3) }
                        }
                        .multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                        if picked.contains(choice.label) { Image(systemName: "checkmark") }
                    }
                }
            }
            if !question.onlyChoices {
                Button { Task { if let words = await Dictate.words() { pick(words) } } } label: {
                    Label(own ?? "Say your answer", systemImage: "mic.fill").lineLimit(3)
                }
            }
        }
        .buttonStyle(.bordered)
        .buttonBorderShape(.roundedRectangle(radius: 16))
        .disabled(sending)
    }

    /// Words of your own, once said.
    private var own: String? { picked.first { said in !question.choices.contains { $0.label == said } } }
}
