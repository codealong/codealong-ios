import SwiftUI

/// Who your words are for.
enum TalkTo: Hashable {
    case new(WristStart)
    /// A session or a bot, as it was read.
    case row(WristRow, mark: String?)
}

/// What you said, before it goes.
struct Said: Identifiable {
    var to: TalkTo
    var text: String
    let id = UUID()
    /// Which sending of it this is: sent again with the same one, it goes only once.
    var sending = UUID().uuidString
}

/// What there is to talk to: a new session, what waits on you, your bots, and the last active.
struct TalkList: View {
    @Environment(Wrist.self) private var wrist
    @State private var path: [WristRow] = []
    @State private var said: Said?
    @State private var checked = false

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if let problem = wrist.problem {
                    Label(problem, systemImage: "exclamationmark.circle").font(.footnote).foregroundStyle(.orange).listRowBackground(Color.clear)
                }
                if let list = wrist.list {
                    if let starts = list.starts {
                        Button { talk(to: .new(starts)) } label: { NewRow(starts: starts.words) }
                    }
                    section("Queue", list.waiting)
                    section("Bots", list.bots)
                    section("Recent", list.recent)
                    if list == WristList(), !wrist.asking, wrist.problem == nil {
                        Text("There’s nothing here yet.").foregroundStyle(.secondary).listRowBackground(Color.clear)
                    }
                } else if wrist.asking {
                    ProgressView("Asking your iPhone…").frame(maxWidth: .infinity).listRowBackground(Color.clear)
                }
            }
            .navigationTitle("Talk to")
            .toolbar {
                if wrist.asking, wrist.list != nil {
                    ToolbarItem(placement: .topBarTrailing) { ProgressView().controlSize(.mini) }
                }
            }
            .refreshable { await wrist.refresh() }
            .navigationDestination(for: WristRow.self) { row in
                TurnView(row: row) { path = [$0] } done: { path = [] }.id(row.key)
            }
        }
        .onChange(of: wrist.asking) { _, asking in
            guard !asking, !checked else { return }
            checked = true
            if let key = Check.open, let row = wrist.row(key) { path = [row] }
            if Check.press.contains("new"), let starts = wrist.list?.starts { talk(to: .new(starts)) }
        }
        .sheet(item: $said) { words in
            SayView(said: words) { key in
                said = nil
                guard let key else { return }
                let row = wrist.row(key) ?? WristRow(key: key, title: "New session", state: .working)
                if path.last?.key != key { path = [row] }
            }
        }
    }

    @ViewBuilder private func section(_ title: String, _ rows: [WristRow]) -> some View {
        if !rows.isEmpty {
            Section(title) {
                ForEach(rows) { row in
                    TalkRow(row: row) { path = [row] } talk: { talk(to: .row(row, mark: nil)) }
                }
            }
        }
    }

    private func talk(to: TalkTo) {
        // What it asks is read first, and answered on its page.
        if case .row(let row, _) = to, row.state == .needs { return path = [row] }
        Task { if let words = await Dictate.words() { said = Said(to: to, text: words) } }
    }
}

extension Wrist {
    func row(_ key: String) -> WristRow? {
        guard let list else { return nil }
        return (list.waiting + list.bots + list.recent).first { $0.key == key }
    }
}

private struct NewRow: View {
    let starts: String

    var body: some View {
        HStack(spacing: 9) {
            Image(systemName: "plus").font(.headline).foregroundStyle(.white).frame(width: 30, height: 30).background(Color.accentColor, in: .circle)
            VStack(alignment: .leading, spacing: 1) {
                Text("New session").font(.headline)
                Text(starts).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            Image(systemName: "mic.fill").foregroundStyle(Color.accentColor)
        }
        .accessibilityElement(children: .combine)
        .accessibilityHint("Say what it’s for")
    }
}

private struct TalkRow: View {
    let row: WristRow
    let open: () -> Void
    let talk: () -> Void

    var body: some View {
        HStack(spacing: 2) {
            Button(action: open) {
                HStack(spacing: 8) {
                    Face(row: row, size: 28)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(row.title).font(.subheadline.weight(.semibold)).lineLimit(2)
                        Stands(row: row)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            Button(action: talk) {
                Image(systemName: "mic.fill").foregroundStyle(Color.accentColor).frame(width: 30, height: 38).contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Talk to \(row.title)")
        }
    }
}

/// A session's emblem, or a bot's face.
struct Face: View {
    let row: WristRow
    let size: CGFloat
    @Environment(Wrist.self) private var wrist

    var body: some View {
        Group {
            if let name = row.picture, let image = wrist.pictures[name] {
                Image(uiImage: image).resizable().scaledToFit()
            } else if let emoji = row.emoji {
                Text(emoji).font(.system(size: size * 0.8))
            } else {
                Text(row.title.prefix(1)).font(.system(size: size * 0.5, weight: .semibold)).frame(width: size, height: size).background(.quaternary, in: .circle)
            }
        }
        .frame(width: size, height: size)
        .task(id: row.picture) { if let name = row.picture { await wrist.want(name) } }
        .accessibilityHidden(true)
    }
}

/// Where it stands, and since when.
private struct Stands: View {
    let row: WristRow

    var body: some View {
        Group {
            if let stands = row.stands {
                Text(stands)
            } else if let since = row.since {
                TimelineView(.everyMinute) { now in Text("\(row.state.words) · \(Self.ago(now.date.timeIntervalSince(since)))") }
            } else {
                Text(row.state.words)
            }
        }
        .font(.caption2)
        .lineLimit(1)
        .foregroundStyle(row.state.color ?? .secondary)
    }

    private static func ago(_ seconds: TimeInterval) -> String {
        switch Int(seconds / 60) {
        case ..<1: "now"
        case let m where m < 60: "\(m)m"
        case let m where m < 1440: "\(m / 60)h"
        case let m: "\(m / 1440)d"
        }
    }
}

extension WristRow.State {
    var words: String {
        switch self {
        case .needs: "Needs you"
        case .error: "Stopped"
        case .turn: "Your turn"
        case .working: "Working"
        case .idle: "Idle"
        }
    }

    var color: Color? {
        switch self {
        case .needs: .orange
        case .error: .red
        case .turn: .blue
        case .working: .green
        case .idle: nil
        }
    }
}

/// What you said, to read over: it goes when you press Send.
struct SayView: View {
    @State var said: Said
    /// It went, to the session with this key, or was dropped, or went where its key isn't known.
    let done: (String?) -> Void
    @Environment(Wrist.self) private var wrist
    @State private var sending = false
    @State private var problem: String?
    /// Its Mac hasn't answered for it yet: Send asks again what came of it.
    @State private var going = false
    /// What the session says now, having moved on from what this was an answer to.
    @State private var newer: WristTurn?
    /// It went, or may have, and what's known of that: there's no sending it again from here.
    @State private var went: (key: String?, said: String)?

    private var title: String {
        switch said.to {
        case .new: "New session"
        case .row(let row, _): row.title
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 7) {
                    if case .row(let row, _) = said.to { Face(row: row, size: 24) }
                    VStack(alignment: .leading, spacing: 0) {
                        Text(title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        if case .new(let starts) = said.to { Text(starts.words).font(.caption2).foregroundStyle(.secondary).lineLimit(2) }
                    }
                }
                Text(said.text).font(.title3).frame(maxWidth: .infinity, alignment: .leading)
                if let went { Text(went.said).font(.footnote).foregroundStyle(.secondary) }
                if let problem { Text(problem).font(.footnote).foregroundStyle(.orange) }
                if let newer {
                    ForEach(Array((newer.says + newer.asks.map(\.question)).enumerated()), id: \.offset) { _, piece in
                        Text(piece).font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }
            .padding(.horizontal, 4)
        }
        .toolbar {
            ToolbarItemGroup(placement: .bottomBar) {
                Button("Say it again", systemImage: "mic.fill") { again() }
                    .disabled(sending || going || went != nil)
                Button { if let went { done(went.key) } else { Task { await send() } } } label: {
                    if sending { ProgressView() } else if went != nil { Label("Done", systemImage: "checkmark") } else { Label("Send", systemImage: "arrow.up") }
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.glassProminent)
                .buttonBorderShape(.circle)
                .tint(.accentColor)
                .disabled(sending)
            }
        }
        .interactiveDismissDisabled(sending)
        .task { if Check.press.contains("send") { await send() } }
    }

    private func again() {
        Task {
            guard let words = await Dictate.words() else { return }
            (said.text, said.sending, problem) = (words, UUID().uuidString, nil)
        }
    }

    private func send() async {
        sending = true
        defer { sending = false }
        problem = nil
        // Pressed again after no word came back, it's the same sending: it goes once.
        var answer = going ? await wrist.ask(.came(id: said.sending)) : await start()
        for _ in 0..<4 { if case .went(.going) = answer { answer = await wrist.ask(.came(id: said.sending)) } }
        going = false
        switch answer {
        case .went(.sent(let key, let words)):
            WKInterfaceDevice.current().play(.success)
            // What its Mac says of it is read first.
            if let words, !words.isEmpty { went = (key, words) } else { done(key) }
            await wrist.refresh()
        case .went(.going):
            going = true
            problem = "It’s on its way, but its Mac hasn’t said it has it yet."
        case .went(.moved(let turn)):
            WKInterfaceDevice.current().play(.failure)
            problem = "It hasn’t gone: the session has moved on since you read it. It says this now. Send it to that?"
            newer = turn
            renew(to: .row(turn.row, mark: turn.mark))
        case .went(.unsure(let why)):
            WKInterfaceDevice.current().play(.failure)
            went = (nil, "\(why) Look at it before you say it again.")
        case .went(.not(let why)):
            WKInterfaceDevice.current().play(.failure)
            problem = why
            renew(to: said.to)
        // It may have gone, the answer lost on its way back.
        case .no(let why): problem = why
        default: break
        }
    }

    private func start() async -> WristAnswer {
        switch said.to {
        case .new(let starts): await wrist.ask(.start(id: said.sending, text: said.text, at: starts))
        case .row(let row, let mark): await wrist.ask(.reply(id: said.sending, key: row.key, text: said.text, mark: mark))
        }
    }

    /// Told it hasn't gone, you send it anew.
    private func renew(to: TalkTo) { (said.to, said.sending) = (to, UUID().uuidString) }
}
