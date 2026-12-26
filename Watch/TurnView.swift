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
    @State private var picks: [Int: WristPick] = [:]
    /// You're speaking: what's shown stays as it is meanwhile.
    @State private var speaking = false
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
                        QuestionView(question: question, picked: picks[i] ?? WristPick(), sending: sending) { pick(i, question, $0) } say: { Task { await say(i, question) } }
                    }
                    if turn.asks.count > 1 || turn.asks.first?.many == true {
                        Button { Task { await answer() } } label: { sending ? AnyView(ProgressView()) : AnyView(Text("Answer")) }
                            .buttonStyle(.borderedProminent)
                            .disabled(sending || !answered(turn.asks))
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
                        if let turn { wrist.goneOn(from: turn) }
                        go(next)
                    }
                    .accessibilityLabel("Next, \(next.title)")
                }
            }
        }
        .task {
            await read()
            if Check.press.contains("reply") { await reply() }
            if let n = Check.press.compactMap({ $0.hasPrefix("pick:") ? Int($0.dropFirst(5)) : nil }).first, let ask = turn?.asks.first, ask.choices.indices.contains(n - 1) { pick(0, ask, n - 1) }
            while !Task.isCancelled {
                await read()
                try? await Task.sleep(for: .seconds(now.state == .working ? 3 : 10))
            }
        }
        .onDisappear { aloud.stop() }
        .sheet(item: $said) { words in
            SayView(said: words) { key in
                said = nil
                // It has it, whatever was read of it a moment ago.
                if key != nil {
                    turn?.row.state = .working
                    turn?.says = ["It has your message."]
                }
                Task { await read() }
            }
        }
    }

    /// Enough of what it asks is answered for the answers to go.
    private func answered(_ asks: [WristQuestion]) -> Bool {
        let empty = asks.indices.filter { picks[$0]?.isEmpty != false }
        return empty.count < asks.count && !empty.contains { asks[$0].needed }
    }

    /// What's read out: what it says, then what it asks and its choices.
    private var aloudWords: [String] {
        guard let turn, now.state != .working else { return [] }
        return turn.says + turn.asks.flatMap { [$0.question] + $0.choices.map(\.label) }
    }

    private func read() async {
        // Left as it was while you pick or speak.
        guard !sending, !speaking, said == nil else { return }
        let answer = await wrist.ask(.read(key: row.key))
        guard !sending, !speaking, said == nil else { return }
        switch answer {
        case .turn(let read):
            let was = turn
            if read.asking != was?.asking || read.asks != was?.asks { picks = [:] }
            // It answered while you looked: a tap on the wrist says so.
            if was?.row.state == .working, read.row.state != .working { WKInterfaceDevice.current().play(.notification) }
            (turn, problem) = (read, nil)
        case .no(let why): problem = why
        default: break
        }
    }

    private func dictated() async -> String? {
        speaking = true
        defer { speaking = false }
        return await Dictate.words()
    }

    private func reply() async {
        guard let turn, let words = await dictated() else { return }
        said = Said(to: .row(now, mark: turn.mark), text: words)
    }

    /// Words of your own for a question, beside what's picked where it takes several.
    private func say(_ i: Int, _ question: WristQuestion) async {
        guard let asking = turn?.asking, let words = await dictated() else { return }
        guard turn?.asking == asking else { return problem = "It’s asking something else now." }
        picks[i] = WristPick(choices: question.many ? picks[i]?.choices ?? [] : [], own: words)
        await answerWhenOne(question)
    }

    private func pick(_ i: Int, _ question: WristQuestion, _ choice: Int) {
        if question.many {
            var now = picks[i] ?? WristPick()
            if let at = now.choices.firstIndex(of: choice) { now.choices.remove(at: at) } else { now.choices.append(choice) }
            picks[i] = now
        } else {
            picks[i] = WristPick(choices: [choice])
        }
        Task { await answerWhenOne(question) }
    }

    /// One question with one answer goes as it's picked, as on the iPhone.
    private func answerWhenOne(_ question: WristQuestion) async {
        if turn?.asks.count == 1, !question.many { await answer() }
    }

    private func answer() async {
        guard let turn, !sending else { return }
        sending = true
        problem = nil
        let id = UUID().uuidString
        var went = await wrist.ask(.answer(id: id, key: row.key, asking: turn.asking, picks: turn.asks.indices.map { picks[$0] ?? WristPick() }))
        // Asked again what came of it, never answered twice.
        for _ in 0..<5 {
            guard case .went(.going) = went else { break }
            went = await wrist.ask(.came(id: id))
        }
        sending = false
        switch went {
        case .went(.sent):
            WKInterfaceDevice.current().play(.success)
            await read()
            await wrist.refresh()
        case .went(.moved(let turn)):
            WKInterfaceDevice.current().play(.failure)
            (self.turn, picks, problem) = (turn, [:], "That hasn’t gone: it has moved on to this.")
        case .went(.not(let why)), .went(.unsure(let why)), .no(let why):
            WKInterfaceDevice.current().play(.failure)
            await read()
            (picks, problem) = ([:], why)
        default: await read()
        }
    }
}

/// A question, with its choices to press, and your own words where it takes them.
private struct QuestionView: View {
    let question: WristQuestion
    let picked: WristPick
    let sending: Bool
    let pick: (Int) -> Void
    let say: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(question.question).font(.body.weight(.medium))
            ForEach(Array(question.choices.enumerated()), id: \.offset) { i, choice in
                Button { pick(i) } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(choice.label)
                            if let about = choice.about, !about.isEmpty { Text(about).font(.caption2).foregroundStyle(.secondary).lineLimit(3) }
                        }
                        .multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                        if picked.choices.contains(i) { Image(systemName: "checkmark") }
                    }
                }
            }
            if !question.onlyChoices {
                Button(action: say) { Label(picked.own ?? "Say your answer", systemImage: "mic.fill").lineLimit(3) }
            }
        }
        .buttonStyle(.bordered)
        .buttonBorderShape(.roundedRectangle(radius: 16))
        .disabled(sending)
    }
}
