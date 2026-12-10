import SwiftUI

/// A bot's page, as the Mac's bot panel shows it (BotConversation.tsx, BotAsk.tsx): its face, name
/// and where it stands, its status line, then your conversation with it (what you wrote, its
/// replies and what it said by itself, the turns something else woke it for folded into a line,
/// and where another of its sessions took over), its questions with their choices as buttons, and
/// a box at the foot that writes to it, as yours. Its session is a step away, in the ⋯ menu and on
/// each turn. Its Mac reads and writes all of it (the core's `BotTalk`), so writing needs remote
/// control on there, as a reply does.
struct BotView: View {
    /// What a bot's place in the list's path starts with, before its key.
    nonisolated static let prefix = "bot:"
    /// Its key here (`BotRow.key`).
    let key: String
    /// Opens another page over this one: a session, a PR or another bot.
    var follow: (String) -> Void = { _ in }
    @Environment(Store.self) private var store
    /// The bot as the core last listed it: read once per change it reports, as every row is
    /// rebuilt to find it.
    @State private var bot: BotRow?
    /// Its Mac, as last listed: links in what's read go by it after the bot is gone from there.
    @State private var mac: String?
    @State private var talk: BotTalk?
    @State private var lines: BotLines?
    /// Why its conversation couldn't be read, the last time.
    @State private var problem: String?
    @State private var sending = false
    /// Its menu's Start afresh or Pause waits on its Mac's answer.
    @State private var acting = false
    /// An answer to one of its questions waits on its Mac's: one thing at a time goes, so what's
    /// said over the box is about the last.
    @State private var answering = false
    /// Where what you wrote went, or why it didn't, until you write again.
    @State private var said: String?
    @State private var saidFailed = false
    @State private var typing = false
    @State private var atBottom = true
    @ScaledMetric(relativeTo: .body) private var sendSize: CGFloat = 32

    private var page: String { Self.prefix + key }
    private var macOnline: Bool { store.devices.first { $0.key == bot?.device }?.online == true }
    /// Why nothing can be written to it from here now, if it can't: what it says in place of the
    /// box's words, as a session's box does.
    private var whyNot: String? {
        guard let bot else { return "Its Mac doesn't list it any more" }
        return Self.whyNot(device: bot.device, store: store)
    }

    /// Why nothing can be written to a bot on the Mac `device` from here now, if it can't.
    static func whyNot(device: String, store: Store) -> String? {
        guard let mac = store.devices.first(where: { $0.key == device }) else { return "Its Mac isn't linked any more" }
        if !mac.online { return "\(Names.short(mac.name)) isn't connected" }
        if !mac.remoteControl { return "Remote control is off on \(Names.short(mac.name))" }
        return nil
    }
    /// What you've written to it and not sent, kept as you go, as a session's draft is.
    private var text: String {
        get { store.drafts[page] ?? "" }
        nonmutating set { store.drafts[page] = newValue.isEmpty ? nil : newValue }
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let bot { BotHeader(bot: bot) }
                    conversation
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(.horizontal)
                .padding(.vertical, 12)
            }
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .scrollDismissesKeyboard(.immediately)
            .onScrollGeometryChange(for: Bool.self) { $0.atEnd } action: { _, now in atBottom = now }
            // What's added comes into view while you're at the end, as the Mac's does.
            .onChange(of: lines?.lines.last?.id) { _, _ in
                if atBottom { withAnimation { proxy.scrollTo("end", anchor: .bottom) } }
            }
            .onChange(of: lines?.working) { _, _ in
                if atBottom { withAnimation { proxy.scrollTo("end", anchor: .bottom) } }
            }
            .scrollEdgeEffectStyle(.hard, for: .bottom)
            .safeAreaBar(edge: .bottom) { box }
        }
        .environment(\.openURL, OpenURLAction { openLink($0) })
        .navigationTitle(bot?.name ?? "Bot")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu { menu } label: { Image(systemName: "ellipsis") }
                    .accessibilityLabel("More")
            }
        }
        // Read again as it's added to (`said`), and once its Mac connects.
        .task(id: "\(key) \(bot?.said ?? 0) \(macOnline)") { await read() }
        // It and its session's turn, as the feed tells of them, without reading again.
        .onChange(of: store.tick, initial: true) { _, _ in
            bot = store.bot(key)
            if let device = bot?.device { mac = device }
            lines = talk?.lines() ?? lines
        }
        .task(id: lines?.loaded == true) { await pressForTest() }
        .onAppear { store.showing = page }
        .onDisappear {
            if store.showing == page { store.showing = nil }
        }
    }

    /// What a test asks to press here once the conversation is read (`PRESS=bot:<acts>
    /// scripts/run.sh`, with `OPEN=bot:<slug>`): acts split by `;`, `send:<words>` writes those to
    /// it as the box does, `answer:<words>` answers its open question with them as a choice's
    /// button does, `earlier` reads the page before, `fresh`, `pause` and `resume` do what its menu
    /// does, and `wait:<seconds>` waits.
    private func pressForTest() async {
        guard lines?.loaded == true, let press = store.pressWhenOpen, press.hasPrefix(Self.prefix) else { return }
        store.pressWhenOpen = nil
        for act in press.dropFirst(Self.prefix.count).split(separator: ";").map(String.init) {
            if act.hasPrefix("wait:"), let secs = Double(act.dropFirst("wait:".count)) {
                try? await Task.sleep(for: .seconds(secs))
            } else if act.hasPrefix("send:") {
                text = String(act.dropFirst("send:".count))
                await send()
            } else if act.hasPrefix("answer:"), let ask = bot?.ask {
                do { try await answer(ask.at, String(act.dropFirst("answer:".count))) } catch {
                    said = words(error)
                    saidFailed = true
                }
            } else if act == "earlier" {
                await readEarlier()
            } else if act == "fresh", bot?.fresh != nil {
                await self.act { try $0.fresh() }
            } else if act == "pause" || act == "resume" {
                let paused = act == "pause"
                await self.act { try $0.pause(paused: paused) }
            }
        }
    }

    @ViewBuilder
    private var conversation: some View {
        if lines?.earlier == true {
            Button("Earlier in the conversation") { Task { await readEarlier() } }
                .font(.subheadline)
                .frame(maxWidth: .infinity)
        }
        if let problem {
            Text("Codealong couldn't read the conversation: \(problem)")
                .font(.footnote)
                .foregroundStyle(.red)
        }
        if let lines {
            if lines.loaded && lines.lines.isEmpty {
                Text("Nothing said yet. What you write below goes to \(bot?.name ?? "it"), and its replies show here; what else wakes it shows only when it has something to tell you.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            let name = bot?.name ?? "It"
            ForEach(lines.lines, id: \.id) { line in
                BotLineView(line: line, name: name, whyNot: whyNot, answer: answer, show: follow)
            }
            // Its open question, further back than what's read.
            if let ask = lines.ask {
                // Its own for each question, so a newer one starts afresh.
                AskCard(name: name, at: ask.at, question: ask.question, choices: ask.choices, answered: nil, superseded: false, whyNot: whyNot, answer: answer)
                    .id(ask.at)
            }
            if let working = lines.working {
                WorkingLine(working: working, show: follow)
            }
        } else if problem == nil {
            ProgressView().frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder
    private var menu: some View {
        if let session = bot?.session ?? bot?.kept {
            Button("Open its session", systemImage: "text.bubble") { follow(session) }
        }
        if let bot {
            // Its Mac's own two (bots.ts `botActions`): a new session from its notes, or with none one
            // that starts; and its schedules skipped or waking it again.
            Section {
                // None while a session starting for it hasn't shown.
                if let fresh = bot.fresh {
                    Button(fresh, systemImage: bot.session != nil ? "arrow.clockwise" : "sunrise") {
                        Task { await act { try $0.fresh() } }
                    }
                }
                Button(bot.paused ? "Resume its schedules" : "Pause its schedules", systemImage: bot.paused ? "play" : "pause") {
                    let paused = !bot.paused
                    Task { await act { try $0.pause(paused: paused) } }
                }
            }
            .disabled(whyNot != nil || busy)
            if !bot.past.isEmpty {
                Menu("Earlier sessions", systemImage: "clock.arrow.circlepath") {
                    ForEach(bot.past, id: \.key) { past in
                        Button { follow(past.key) } label: {
                            Text("Session \(past.n) · ended \(Self.ago(past.to))")
                            Text(past.ended.prefix(1).uppercased() + past.ended.dropFirst())
                        }
                    }
                }
            }
            Button("Copy its handle", systemImage: "doc.on.doc") { UIPasteboard.general.string = "bot:\(bot.slug)" }
        }
    }

    /// How long ago, as a menu says it once.
    private static func ago(_ ms: Int64) -> String {
        let ago = Clock.ago(ms, now: .now)
        return ago == "now" ? "just now" : "\(ago) ago"
    }

    /// Does what its menu asks of its Mac, saying what it did, or why it didn't, over the box.
    private func act(_ ask: @escaping @Sendable (BotTalk) throws -> String) async {
        guard let talk, !busy else { return }
        acting = true
        defer { acting = false }
        do {
            said = try await Task.detached { try ask(talk) }.value
            saidFailed = false
        } catch {
            said = words(error)
            saidFailed = true
        }
    }

    private var box: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let said {
                Text(said)
                    .font(.footnote)
                    .foregroundStyle(saidFailed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                    .padding(.horizontal, 6)
                    .transition(.opacity)
            }
            ReplyBox(open: typing || !text.isEmpty, size: sendSize, attach: nil) {
                EmptyView()
            } field: {
                ZStack(alignment: .leading) {
                    if text.isEmpty {
                        Text(placeholder)
                            .foregroundStyle(.tertiary)
                            .lineLimit(2)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                    // ⌘⏎ on a keyboard sends, as on the Mac.
                    WritingField(text: Binding(get: { text }, set: { text = $0 }), focused: $typing, label: placeholder, editable: whyNot == nil && !sending, commandReturn: {
                        Task { await send() }
                    })
                }
            } tools: {
                EmptyView()
            } action: {
                Button {
                    Task { await send() }
                } label: {
                    SendMark(ready: canSend || sending, sending: sending, size: sendSize)
                        .contentShape(.circle.inset(by: -replyInset))
                }
                .buttonStyle(.plain)
                .disabled(!canSend)
                .accessibilityLabel("Send")
            }
        }
        .padding(.horizontal)
        .padding(.bottom, 6)
        .animation(.snappy, value: said)
    }

    private var placeholder: String {
        if let whyNot { return whyNot }
        return "Talk to \(bot?.name ?? "it")"
    }

    private var canSend: Bool {
        whyNot == nil && !busy && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    /// Something asked of its Mac waits on its answer: a send, an answer or its menu's.
    private var busy: Bool { sending || acting || answering }

    /// A link tapped in the conversation: a session's or a bot's goes by its Mac (a post names
    /// them as that Mac does), a PR this phone lists opens its page, and the web's open as they
    /// would anywhere.
    private func openLink(_ url: URL) -> OpenURLAction.Result {
        if let pr = prKeyOf(url: url.absoluteString).flatMap({ store.pr($0) }), !pr.slug.isEmpty, URL(string: pr.url)?.host()?.lowercased() == url.host()?.lowercased() {
            follow(PrView.prefix + pr.key)
            return .handled
        }
        guard url.scheme?.lowercased() == "codealong" else { return .systemAction }
        // Only its Mac's, which names them as the link does, kept after that Mac is unlinked: the
        // core then names nothing but a link written with its own Mac (`link_mac`).
        guard let mac else {
            store.notice = "Its Mac doesn't list it any more."
            return .handled
        }
        switch url.host()?.lowercased() {
        case "bot":
            if let other = store.bot(url.absoluteString, on: mac) {
                if other.key != key { follow(Self.prefix + other.key) }
            } else if let named = store.sessionNamed(url, on: mac) {
                follow(named)
            } else {
                store.notice = "That link names no bot on \(macName)."
            }
        case "session":
            if let named = store.sessionNamed(url, on: mac) {
                follow(named)
            } else {
                store.notice = "That link names no session on \(macName)."
            }
        default:
            return .systemAction
        }
        return .handled
    }

    private var macName: String {
        store.devices.first { $0.key == mac }.map { Names.short($0.name) } ?? "its Mac"
    }

    private func read() async {
        if talk == nil { talk = store.botTalk(key) }
        guard let talk else { return }
        lines = talk.lines()
        guard macOnline else { return }
        do {
            try await Task.detached { try talk.read() }.value
            problem = nil
        } catch {
            problem = words(error)
        }
        lines = talk.lines()
    }

    private func readEarlier() async {
        guard let talk else { return }
        do {
            try await Task.detached { try talk.readEarlier() }.value
        } catch {
            problem = words(error)
        }
        lines = talk.lines()
    }

    /// Writes what's in the box to it: the box empties as it goes, and what you wrote comes back
    /// before anything you wrote since if it didn't go.
    private func send() async {
        let wrote = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard canSend, let talk else { return }
        sending = true
        text = ""
        defer { sending = false }
        do {
            said = try await Task.detached { try talk.send(text: wrote) }.value
            saidFailed = false
        } catch {
            text = text.isEmpty ? wrote : wrote + "\n\n" + text
            said = words(error)
            saidFailed = true
        }
        lines = talk.lines()
    }

    /// Answers its question asked at `at`: throws why it didn't go, for the question to say.
    private func answer(_ at: Int64, _ words: String) async throws {
        guard let talk else { return }
        guard !sending && !acting && !answering else { throw Busy() }
        answering = true
        defer { answering = false }
        let done = try await Task.detached { try talk.answer(at: at, text: words) }.value
        said = done
        saidFailed = false
        lines = talk.lines()
    }
}

/// What an answer says while something else asked of its Mac waits on its answer.
private struct Busy: LocalizedError {
    var errorDescription: String? { "Wait a moment: what was asked of its Mac before hasn't been answered yet." }
}

/// A bot's face, its name and where it stands, its status line, and what's in its way.
private struct BotHeader: View {
    let bot: BotRow

    var body: some View {
        TimelineView(.everyMinute) { context in
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 12) {
                    BotFace(bot: bot, size: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(bot.name).font(.title3.weight(.semibold))
                        // Another Mac has a bot of this name: this one's Mac tells them apart.
                        if bot.namedTwice {
                            Text("On \(bot.deviceName)")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                        HStack(spacing: 6) {
                            // Idle or with no session, its words say it: no dot's room before them.
                            if bot.standing != .idle && bot.standing != .stopped {
                                StatusMark(status: bot.standing, stalled: false)
                            }
                            Text(stands(now: context.date))
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                if let status = bot.status {
                    Text(status)
                        .font(.subheadline)
                        .accessibilityLabel("Its status: \(status)")
                }
                // With no session, where it stands says so already.
                if bot.paused && bot.session != nil {
                    Label("Its schedules are paused: each run is skipped.", systemImage: "pause.circle")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                if let problem = bot.problem {
                    Label(problem, systemImage: "exclamationmark.triangle")
                        .font(.footnote)
                        .foregroundStyle(.orange)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.bottom, 4)
        }
    }

    /// Where it stands, with when its schedules wake it next while it has no session.
    private func stands(now: Date) -> String {
        guard bot.session == nil, !bot.starting, !bot.paused, bot.waiting == 0, let next = bot.nextAt, Double(next) / 1000 > now.timeIntervalSince1970 else { return bot.stands }
        return "No session · wakes in \(Clock.until(next, now: now))"
    }
}

/// The bots' faces, leading the list's Bots as the Mac's band of faces leads its Sessions: each
/// with its status at the corner and its name under it, a tap opening its page.
struct BotFaces: View {
    let bots: [BotRow]
    let open: (BotRow) -> Void

    var body: some View {
        ScrollView(.horizontal) {
            HStack(alignment: .top, spacing: 14) {
                ForEach(bots, id: \.key) { bot in
                    Button { open(bot) } label: {
                        VStack(spacing: 4) {
                            BotFace(bot: bot, size: 44)
                                .overlay(alignment: .bottomTrailing) {
                                    if bot.standing != .idle && bot.standing != .stopped {
                                        StatusMark(status: bot.standing, stalled: false)
                                            .padding(3)
                                            .background(.background, in: .circle)
                                            .offset(x: 2, y: 2)
                                    }
                                }
                            Text(bot.name)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .frame(width: 64)
                            // Another Mac has a bot of this name: this one's Mac tells them apart.
                            if bot.namedTwice {
                                Text(bot.deviceName)
                                    .font(.caption2)
                                    .foregroundStyle(.tertiary)
                                    .lineLimit(1)
                                    .frame(width: 64)
                            }
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(bot.namedTwice ? "\(bot.name), on \(bot.deviceName)" : bot.name)
                    .accessibilityValue(bot.status.map { "\(bot.stands). \($0)" } ?? bot.stands)
                    .accessibilityAddTraits(.isButton)
                }
            }
            .padding(.horizontal, 20)
        }
        .scrollIndicators(.hidden)
    }
}

/// A bot's face: its picture or emoji, as a session's emblem is drawn, else a robot.
struct BotFace: View {
    let bot: BotRow
    let size: CGFloat

    var body: some View {
        Group {
            if let face = bot.face {
                EmblemView(emblem: face, mac: bot.device, size: size * 0.7)
            } else {
                Image(systemName: "cpu")
                    .font(.system(size: size * 0.42))
                    .foregroundStyle(.secondary)
            }
        }
        .frame(width: size, height: size)
        .background(.fill.tertiary, in: .circle)
        .clipShape(.circle)
        .accessibilityHidden(true)
    }
}

/// A row of a bot's conversation.
private struct BotLineView: View {
    let line: BotLine
    let name: String
    /// Why it can't be answered from here now, if it can't.
    let whyNot: String?
    let answer: (Int64, String) async throws -> Void
    let show: (String) -> Void

    var body: some View {
        switch line.kind {
        case .you(let text, _):
            HStack {
                Spacer(minLength: 40)
                PromptText(text: text)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(Color.accentColor.opacity(0.15), in: .rect(cornerRadius: 16))
                    .textSelection(.enabled)
            }
        case .said(let text, let about, let at, let worked, let cause, let failed, let session):
            VStack(alignment: .leading, spacing: 6) {
                if let failed {
                    Text(failed).font(.footnote.weight(.semibold)).foregroundStyle(.red)
                }
                if !text.isEmpty { MarkdownText(text: text) }
                if !about.isEmpty { MarkdownText(text: about).font(.subheadline) }
                HStack(spacing: 8) {
                    Ago(at: at)
                    if let worked { Text("Worked \(Clock.duration(at - worked, now: Date(timeIntervalSince1970: Double(at) / 1000)))") }
                    if let cause { Text(cause).lineLimit(1) }
                    Spacer(minLength: 0)
                    if let session {
                        Button { show(session) } label: { Image(systemName: "doc.text") }
                            .buttonStyle(.borderless)
                            .accessibilityLabel("Show it in the session")
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        case .quiet(let count, let what, let at, let turns):
            QuietLine(count: count, what: what, at: at, turns: turns, show: show)
        case .ask(let at, let question, let choices, let answered, let superseded):
            AskCard(name: name, at: at, question: question, choices: choices, answered: answered, superseded: superseded, whyNot: whyNot, answer: answer)
        case .tookOver(let text, let at):
            HStack(spacing: 8) {
                VStack { Divider() }
                Text(text).font(.caption).foregroundStyle(.secondary).fixedSize()
                Ago(at: at).font(.caption).foregroundStyle(.secondary).fixedSize()
                VStack { Divider() }
            }
        }
    }
}

/// How long ago, kept up to date.
private struct Ago: View {
    let at: Int64

    var body: some View {
        TimelineView(.everyMinute) { context in
            let ago = Clock.ago(at, now: context.date)
            Text(ago == "now" ? "just now" : "\(ago) ago")
        }
    }
}

/// Turns that said nothing to you, as one line, open to a line each.
private struct QuietLine: View {
    let count: String
    let what: String
    let at: Int64
    let turns: [QuietTurn]
    let show: (String) -> Void
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation(.snappy) { open.toggle() }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    Text(count).fontWeight(.semibold)
                    Text(what).lineLimit(1)
                    Spacer(minLength: 0)
                    Ago(at: at)
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityValue(open ? "Open" : "Folded")
            if open {
                ForEach(Array(turns.enumerated()), id: \.offset) { _, turn in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Ago(at: turn.at).foregroundStyle(.tertiary)
                        Text(note(turn)).lineLimit(3)
                        Spacer(minLength: 0)
                        if let session = turn.session {
                            Button { show(session) } label: { Image(systemName: "doc.text") }
                                .buttonStyle(.borderless)
                                .accessibilityLabel("Show it in the session")
                        }
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.leading, 18)
                }
            }
        }
    }

    private func note(_ turn: QuietTurn) -> AttributedString {
        var out = AttributedString()
        if let cause = turn.cause {
            var b = AttributedString(cause)
            b.font = .caption.weight(.semibold)
            out += b
            if !turn.text.isEmpty { out += AttributedString(": ") }
        }
        out += AttributedString(turn.text)
        return out
    }
}

/// A bot's question to you (BotAsk.tsx): its words, the choices it offers as buttons, and a box for
/// an answer of your own, which goes to the bot as yours. Once answered it says what you answered;
/// asked again before you answered, that the newer question takes your answer. On its page, and
/// over the box of the session it keeps going (`BotAskOver`).
struct AskCard: View {
    let name: String
    let at: Int64
    let question: String
    let choices: [String]
    let answered: String?
    let superseded: Bool
    /// Why it can't be answered from here now, if it can't: said in place of the note, its buttons
    /// off.
    let whyNot: String?
    /// Over a box, out of the page's scroll: its question and choices scroll past a point, so a
    /// long one leaves the page its room.
    var bounded = false
    let answer: (Int64, String) async throws -> Void
    @State private var own = ""
    @State private var busy = false
    /// What you answered here, before its conversation has it.
    @State private var sent: String?
    @State private var failed: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label("\(name) asks you", systemImage: "questionmark.circle")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.orange)
            if bounded {
                UpTo(most: 220) {
                    ScrollView {
                        asked.frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            } else {
                asked
            }
            if let done = answered ?? sent {
                (Text("You answered: ") + Text(done).bold())
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else if superseded {
                Text("It asked again since: the newer question takes your answer.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                HStack(spacing: 8) {
                    TextField(choices.isEmpty ? "Write your answer" : "Or write an answer of your own", text: $own, axis: .vertical)
                        .textFieldStyle(.roundedBorder)
                        .lineLimit(1...4)
                        .submitLabel(.send)
                        .onSubmit { Task { await go(own) } }
                    Button("Answer") { Task { await go(own) } }
                        .buttonStyle(.borderedProminent)
                        .disabled(busy || whyNot != nil || own.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                .disabled(whyNot != nil)
                if let failed {
                    Text(failed).font(.footnote).foregroundStyle(.red)
                }
                Text(whyNot.map { "\($0): it can be answered once it's on." } ?? "It goes on with its other work until you answer; your answer goes to it as a message from you.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(.orange.opacity(answered != nil || sent != nil || superseded ? 0.04 : 0.1), in: .rect(cornerRadius: 14))
        .accessibilityElement(children: .contain)
    }

    /// The question, and while it's open, its choices as buttons.
    private var asked: some View {
        VStack(alignment: .leading, spacing: 10) {
            MarkdownText(text: question)
            if (answered ?? sent) == nil && !superseded && !choices.isEmpty {
                FlowChoices(choices: choices, busy: busy || whyNot != nil) { pick in Task { await go(pick) } }
            }
        }
    }

    private func go(_ text: String) async {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty, !busy, whyNot == nil else { return }
        busy = true
        failed = nil
        defer { busy = false }
        do {
            try await answer(at, t)
            sent = t
            own = ""
        } catch {
            failed = words(error)
        }
    }
}

/// A question's choices as buttons, as many to a line as fit.
private struct FlowChoices: View {
    let choices: [String]
    let busy: Bool
    let pick: (String) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { buttons }
            VStack(alignment: .leading, spacing: 8) { buttons }
        }
    }

    private var buttons: some View {
        ForEach(choices, id: \.self) { choice in
            Button(choice) { pick(choice) }
                .buttonStyle(.bordered)
                .disabled(busy)
        }
    }
}

/// Its session at work, under its conversation: on what you wrote, its reply comes; on anything
/// else, a way to watch it there.
private struct WorkingLine: View {
    let working: BotWorking
    let show: (String) -> Void

    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            TimelineView(.everyMinute) { context in
                Text(working.answering ? "Writing its reply · \(Clock.duration(working.since, now: context.date))" : "At work · \(Clock.duration(working.since, now: context.date))")
            }
            Spacer(minLength: 0)
            Button("Watch it in the session") { show(working.session) }
                .buttonStyle(.borderless)
        }
        .font(.subheadline)
        .foregroundStyle(.secondary)
    }
}
