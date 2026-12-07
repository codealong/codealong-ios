import SwiftUI

/// A session's side conversations, from its menu or `/side` in its box: something asked about it
/// and answered by a throwaway copy of its conversation on its Mac, while the session carries on
/// and never hears of it, as `/side` asks on the Mac (its side.rs). The open one shows as it's
/// answered, and the box asks it; with none open, the box starts one, over the earlier ones its
/// Mac keeps, each to read and go on with, or delete. Done puts the sheet away and leaves the open
/// one open on its Mac, whose windows show it above the session's box as they do one asked there;
/// Close closes it, a copy that's answering answering first, and keeps it to read with the earlier
/// ones.
struct SideSheet: View {
    let key: String
    /// A question to ask as it opens: `/side` and a question in the session's box.
    var question: String?
    /// The one that answered and wasn't seen, to show as it opens (`Session::side_answer`): the
    /// open one, or one closed since, as its Mac says then. Or the one a message it sent names, by
    /// a tap on the message's head.
    var reading: String?
    /// When a message from one of them came, which didn't say which (a Mac before 2026-11-20): the
    /// one it came from shows as it opens, as the core finds it (`side_for_message`), else the list.
    var sentAt: Int64?
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var conversation: Conversation?
    /// What it shows; the open one shows the earlier ones while there's none open.
    @State private var shown = Shown.open
    @State private var open: SideConversation?
    @State private var earlier: [SideKept] = []
    /// The latest read of the earlier ones asked for: one that answers after a later one is dropped.
    @State private var earlierRead = 0
    /// The ones closed while their copies answered, by id, as their Mac last said.
    @State private var closing: [String: SideConversation] = [:]
    /// Closing the open one is on its way: a question waits for it, or it could go to the one
    /// being closed rather than a new one.
    @State private var closingOpen = false
    /// Scrolled to the newest: an answer as it's written keeps it there. Scrolled up to read, it
    /// stays put.
    @State private var atBottom = true
    @State private var text = ""
    @State private var typing = false
    @State private var asking = false
    @State private var problem: String?
    /// The one a tap or an answer named isn't kept any more: deleted since.
    @State private var gone: String?
    /// One was named (`reading`, `sentAt`) and its Mac hasn't yet said enough to show it: nothing
    /// shows or takes a question meanwhile, since the one this phone kept as open may be another,
    /// which a question would go to. Settled by the first read that answers (`settle`), on
    /// reconnecting too.
    @State private var settling = false
    /// What's kept was read as it settled on the list: showing it needn't read it again.
    @State private var earlierFresh = false
    @State private var loading = true
    @ScaledMetric(relativeTo: .body) private var sendSize: CGFloat = 32

    enum Shown: Equatable {
        case open
        case list
        case past(String)
    }

    private var row: SessionRow? { store.row(key) }
    private var mac: String { row?.deviceName ?? "its Mac" }
    private var whyNot: String? { store.cannotReach(row) }
    private var online: Bool { row?.deviceOnline == true }

    /// The earlier ones show in the open one's place while there's none.
    private var showing: Shown { shown == .open && open == nil ? .list : shown }

    /// What changes the open one's height as its copy answers, in every turn: the one it's on can
    /// be above a question asked after it, which its answer pushes down. Each turn's answer, the
    /// tool it runs, what it ran, and whether it's done, which takes the working line away.
    private var endKey: String {
        guard let open else { return "" }
        let turns = open.turns.map { "\($0.answer.count):\($0.tool ?? ""):\($0.tools.count):\($0.done)" }
        return turns.joined(separator: "|") + ":\(open.running)"
    }

    /// The one read, from what its Mac keeps, or as it answers when it was closed answering.
    private var past: (kept: SideKept, turns: [SideTurn], running: Bool)? {
        guard case .past(let id) = shown, let kept = earlier.first(where: { $0.id == id }) else { return nil }
        if let c = closing[id], c.turns.count >= kept.turns.count { return (kept, c.turns, c.running) }
        return (kept, kept.turns, kept.answering)
    }

    var body: some View {
        NavigationStack {
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        content
                        if let problem {
                            Text(problem).font(.footnote).foregroundStyle(.red)
                        }
                        Color.clear.frame(height: 1).id("end")
                    }
                    .padding(.horizontal)
                    .padding(.vertical, 12)
                }
                // A long one opens at its newest; what's short sits at the top.
                .defaultScrollAnchor(.bottom, for: .initialOffset)
                .scrollDismissesKeyboard(.immediately)
                .onScrollGeometryChange(for: Bool.self) { $0.atEnd } action: { _, now in atBottom = now }
                // A question asked comes into view with the line under it, and what follows it as it
                // comes while you're at the end: the answer, the tool it runs, the line going.
                .onChange(of: open?.turns.count) { _, _ in
                    if showing == .open { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: endKey) { _, _ in
                    if showing == .open && atBottom { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: showing) { _, now in
                    if now != .list { proxy.scrollTo("end", anchor: .bottom) }
                }
                .scrollEdgeEffectStyle(.hard, for: .bottom)
                .safeAreaBar(edge: .bottom) { box }
            }
            // A question asked on the Mac with images shows them, read from its Mac.
            .environment(\.imageMac, row?.device)
            .navigationTitle("On the side")
            .navigationSubtitle(row?.title ?? "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        menu
                    } label: {
                        Image(systemName: "ellipsis")
                    }
                    .accessibilityLabel("More")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .task { await start() }
        // Each change its Mac tells of comes as a change the core reports.
        .onChange(of: store.tick) { _, _ in follow() }
        // Back after its Mac went away: it may have answered, or closed, meanwhile.
        .onChange(of: online) { _, now in
            if now { Task { await reread() } }
        }
        .onChange(of: showing) { _, now in
            // While one named settles, it reads them (`settle`): a read here would overtake it.
            if now == .list {
                if earlierFresh {
                    earlierFresh = false
                } else if !settling {
                    Task { await readEarlier() }
                }
            } else {
                gone = nil
                earlierFresh = false
            }
        }
    }

    @ViewBuilder
    private var content: some View {
        if settling {
            // A read that didn't go through (its Mac slow to answer, say) is tried again here, as
            // well as when its Mac comes back.
            if problem != nil {
                Button("Try again", systemImage: "arrow.clockwise") {
                    // The spinner while it reads, so it isn't asked twice.
                    problem = nil
                    Task { await reread() }
                }
                    .frame(maxWidth: .infinity)
                    .padding(.top, 40)
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.top, 40)
            }
        } else {
            shownContent
        }
    }

    @ViewBuilder
    private var shownContent: some View {
        switch showing {
        case .open:
            if let open {
                SideTurns(turns: open.turns, running: open.running)
                if open.ended {
                    Text("Its copy has ended: what you ask next goes to a new one, told what was said.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        case .list:
            if loading {
                ProgressView().frame(maxWidth: .infinity).padding(.top, 40)
            } else {
                if let gone {
                    Text(gone).font(.footnote)
                }
                Text("A copy of the session’s conversation answers on \(mac). The session carries on and never hears of it. The copy may do what the session can without asking, but changes nothing unless you ask for that change in so many words.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                if !earlier.isEmpty {
                    Text("Earlier")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.top, 6)
                    VStack(spacing: 0) {
                        ForEach(earlier, id: \.id) { kept in
                            EarlierRow(kept: kept, isOpen: kept.id == open?.id, answering: closing[kept.id]?.running ?? kept.answering) {
                                shown = kept.id == open?.id ? .open : .past(kept.id)
                            }
                            .contextMenu {
                                if kept.id != open?.id {
                                    Button("Delete", systemImage: "trash", role: .destructive) { Task { await forget(kept.id) } }
                                }
                            }
                            if kept.id != earlier.last?.id { Divider() }
                        }
                    }
                }
            }
        case .past:
            if let past {
                SideTurns(turns: past.turns, running: past.running)
                Text(past.running ? "Closed while it answered: it answers what it was asked, then it’s kept to read." : "What you ask goes on in this one, its copy told what was said.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    @ViewBuilder
    private var menu: some View {
        if settling {
            EmptyView()
        } else if showing == .open {
            Button {
                Task { await close() }
            } label: {
                Label("Close", systemImage: "xmark.circle")
                Text("Kept on \(mac) to read. What you ask next starts another")
            }
            // Not while a question is on its way, which would go on in what's closed, or start
            // another that knows none of it.
            .disabled(!online || asking)
        } else if open != nil {
            Button("Back to the open one", systemImage: "arrow.uturn.backward") { shown = .open }
        }
        if showing != .list {
            Button("Earlier", systemImage: "clock.arrow.circlepath") { shown = .list }
        }
        // Only one read among this session's own: a message a fork copied names its source's.
        if case .past(let id) = showing, past != nil, id != open?.id {
            Button("Delete", systemImage: "trash", role: .destructive) { Task { await forget(id) } }
                .disabled(!online || asking)
        }
    }

    private var box: some View {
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
                // ⌘⏎ on a keyboard asks, as on the Mac.
                WritingField(text: $text, focused: $typing, label: placeholder, editable: whyNot == nil && !asking, session: key, commandReturn: {
                    Task { await send() }
                })
            }
        } tools: {
            EmptyView()
        } action: {
            Button {
                Task { await send() }
            } label: {
                SendMark(ready: canSend || asking, sending: asking, size: sendSize)
                    .contentShape(.circle.inset(by: -replyInset))
            }
            .buttonStyle(.plain)
            .disabled(!canSend)
            .accessibilityLabel("Ask")
        }
        .padding(.horizontal)
        .padding(.bottom, 6)
    }

    private var placeholder: String {
        if let whyNot { return whyNot }
        if case .past = showing { return "Go on with this one" }
        return "Ask on the side"
    }

    private var canSend: Bool {
        whyNot == nil && !asking && !closingOpen && !loading && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func start() async {
        guard conversation == nil, let conv = store.conversation(key) else { return }
        conversation = conv
        // What's known shows at once; its Mac says what it is now.
        open = conv.side()
        settling = reading != nil || sentAt != nil
        if open != nil && !settling { loading = false }
        await reread()
        if !settling { loading = false }
        if let question, !question.isEmpty {
            await ask(question)
        } else if open == nil && reading == nil && sentAt == nil {
            typing = true
        }
    }

    /// Shows the one named, now its Mac has said which is open: that one, or one it keeps, read
    /// where the kept ones are, by its id or by when a message from it came (the core's
    /// `side_for_message`). One that isn't this session's leaves the list, saying so. A read that
    /// fails leaves it settling, for the next to settle. It alone reads the kept ones meanwhile.
    private func settle() async {
        if let reading, open?.id == reading {
            shown = .open
        } else {
            guard await readEarlier() else { return }
            // What its Mac said while they were read: the one named may be open again.
            if let conv = conversation { open = conv.side() }
            if let reading, open?.id == reading {
                shown = .open
            } else if let reading {
                shown = earlier.contains { $0.id == reading } ? .past(reading) : .list
                earlierFresh = shown == .list
                if shown == .list {
                    // Deleted, or another session's: a fork's conversation has its source's messages.
                    gone = "That side conversation isn\u{2019}t among this session\u{2019}s on \(mac): it was deleted, or it\u{2019}s another session\u{2019}s."
                }
            } else if let sentAt {
                switch sideForMessage(open: open, kept: earlier, at: sentAt) {
                case let id? where id == open?.id: shown = .open
                case let id?: shown = .past(id)
                case nil: shown = .list
                }
                earlierFresh = shown == .list
            }
        }
        settling = false
        loading = false
    }

    /// Reads the open one from its Mac, which tells of each change from then on, and the earlier
    /// ones when they show.
    private func reread() async {
        guard let conv = conversation else { return }
        do {
            // As the core has it after the read: a read the Mac's word overtook is dropped there.
            _ = try await Task.detached { try conv.readSide() }.value
            open = conv.side()
            problem = nil
        } catch {
            problem = words(error)
            if settling { return }
        }
        if settling {
            await settle()
        } else if showing != .open {
            await readEarlier()
        }
    }

    /// Reads the ones its Mac keeps; true when the read is the latest asked for and went through.
    @discardableResult
    private func readEarlier() async -> Bool {
        guard let conv = conversation else { return false }
        earlierRead += 1
        let read = earlierRead
        do {
            let kept = try await Task.detached { try conv.earlierSides() }.value
            guard read == earlierRead else { return false }
            earlier = kept
            // Forgotten since it answered, or since a message it sent: there's nothing of it to
            // read.
            if case .past(let id) = shown, !kept.contains(where: { $0.id == id }) {
                shown = .list
                gone = "That side conversation isn\u{2019}t kept on \(mac) any more: it was deleted."
            }
            // What's kept says how far each closed one got; the core let go of the ones done.
            follow()
            return true
        } catch {
            if read == earlierRead { problem = words(error) }
            return false
        }
    }

    /// Takes what its Mac said: the open one as it's answered, and one closed answering as it's
    /// read. A turn that ended, or the open one gone, changes what's kept.
    private func follow() {
        guard let conv = conversation else { return }
        // While it's first read, what's read says.
        let now = conv.side()
        if !loading && now != open {
            let turnEnded = now?.turns.filter(\.done).count != open?.turns.filter(\.done).count
            open = now
            if turnEnded && showing != .open { Task { await readEarlier() } }
        }
        // Each closed one still answering, listed or read: once it has answered, what's kept has
        // its answer.
        var told: [String: SideConversation] = [:]
        for kept in earlier where kept.answering || closing[kept.id] != nil {
            if let c = conv.sideClosing(id: kept.id) { told[kept.id] = c }
        }
        if told != closing {
            let answered = closing.contains { id, was in was.running && told[id]?.running != true }
            closing = told
            if answered { Task { await readEarlier() } }
        }
    }

    private func send() async {
        let question = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard canSend else { return }
        await ask(question)
    }

    /// Asks the open one, or a new one, or the one being read, which is the open one then.
    private func ask(_ question: String) async {
        guard let conv = conversation else { return }
        // `/login` signs its account in on its Mac, as the session's box says: neither the side
        // conversation nor the session is sent it, whether it's typed here or came from the box.
        if let why = loginKept(text: question, account: row?.account ?? "Its account") {
            problem = why
            if text.isEmpty { text = question }
            return
        }
        let from: String? = if case .past(let id) = showing { id } else { nil }
        asking = true
        defer { asking = false }
        problem = nil
        do {
            _ = try await Task.detached { try conv.askSide(text: question, from: from) }.value
            open = conv.side()
            shown = .open
            if text.trimmingCharacters(in: .whitespacesAndNewlines) == question { text = "" }
        } catch {
            problem = words(error)
            // `/side` and a question from the session's box: it's here to ask again.
            if text.isEmpty { text = question }
        }
    }

    /// Closes the open one: it's gone from here at once, and back if its Mac didn't hear it.
    private func close() async {
        guard let conv = conversation, let was = open else { return }
        open = nil
        shown = .list
        closingOpen = true
        defer { closingOpen = false }
        do {
            try await Task.detached { try conv.closeSide() }.value
            open = conv.side()
            await readEarlier()
        } catch {
            open = was
            shown = .open
            problem = words(error)
        }
    }

    /// Deletes one kept on its Mac: it's off the list at once.
    private func forget(_ id: String) async {
        guard let conv = conversation else { return }
        earlier.removeAll { $0.id == id }
        if shown == .past(id) { shown = .list }
        do {
            try await Task.detached { try conv.forgetSide(id: id) }.value
        } catch {
            problem = words(error)
        }
        await readEarlier()
    }
}

/// A side conversation's questions and answers, with what its copy did to answer each.
private struct SideTurns: View {
    let turns: [SideTurn]
    /// Its copy is answering: a turn without its answer is on its way.
    let running: Bool

    var body: some View {
        ForEach(Array(turns.enumerated()), id: \.offset) { i, turn in
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Spacer(minLength: 40)
                    PromptText(text: turn.question)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(Color.accentColor.opacity(0.15), in: .rect(cornerRadius: 16))
                        .textSelection(.enabled)
                }
                if !turn.tools.isEmpty {
                    SideTools(lines: turn.tools)
                }
                if !turn.answer.isEmpty {
                    MarkdownText(text: turn.answer)
                }
                if running && !turn.done {
                    // The tool it runs, still, as the Mac's strip shows it, with the working line
                    // under it.
                    if let tool = turn.tool {
                        Text(Clock.text(tool, now: .now))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                    if let line = sideTurnLine(turn: turn, current: !turns[..<i].contains { !$0.done }) {
                        SideTurnLineView(line: line)
                    }
                }
                if let error = turn.error {
                    Text(error).font(.footnote).foregroundStyle(.red)
                }
            }
        }
    }
}

/// Under a side conversation's turn while its copy answers (the core's `side_turn_line`): the turn
/// it's on breathing, with how long since it was asked, so minutes on a slow command read as work
/// going on, as the Mac's working line has it, and words only while it reads the conversation;
/// one asked after it says it's queued.
private struct SideTurnLineView: View {
    let line: SideTurnLine

    var body: some View {
        if line.waits {
            Text(line.words ?? "")
                .font(.caption)
                .foregroundStyle(.secondary)
        } else {
            // Ticks as the list's clocks do: they say minutes.
            TimelineView(.periodic(from: .now, by: 10)) { context in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    StatusMark(status: .working, stalled: false)
                    if let words = line.words {
                        Text(words)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                    }
                    if let since = line.since {
                        Text(Clock.ago(since, now: context.date))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.tertiary)
                    }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel([line.words ?? "Working", line.since.map { Clock.ago($0, now: context.date) }].compactMap { $0 }.joined(separator: ", "))
            }
        }
    }
}

/// What the copy did to answer: how many tool calls, opening to each, a line apiece.
private struct SideTools: View {
    let lines: [String]
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                withAnimation(.snappy) { open.toggle() }
            } label: {
                Text(open ? "Hide tool calls" : lines.count == 1 ? "1 tool call" : "\(lines.count) tool calls")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            if open {
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    Text(verbatim: line)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                        .textSelection(.enabled)
                }
            }
        }
    }
}

/// One of a session's side conversations kept on its Mac, by what it was first asked.
private struct EarlierRow: View {
    let kept: SideKept
    /// It's the open one, which shows instead of being read.
    let isOpen: Bool
    /// Closed while its copy answered, and answering still, as its Mac last said.
    let answering: Bool
    let show: () -> Void

    var body: some View {
        Button(action: show) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: firstLine)
                        .lineLimit(2)
                        .foregroundStyle(.primary)
                    Text(when)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.tertiary)
            }
            .padding(.vertical, 10)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    private var firstLine: String {
        kept.turns.first?.question.split(separator: "\n", omittingEmptySubsequences: true).first.map(String.init)?.trimmingCharacters(in: .whitespaces) ?? ""
    }

    /// Where it stands since when, as the Mac's card says it (Answering, Answered 2h ago).
    private var when: String {
        let last = Date(timeIntervalSince1970: TimeInterval(kept.lastAt) / 1000)
        let ago = last.formatted(.relative(presentation: .named))
        let asked = kept.turns.count == 1 ? "" : " · \(kept.turns.count) questions"
        if isOpen { return "Open · last asked \(ago)\(asked)" }
        if answering { return "Answering\(asked)" }
        return "Answered \(ago)\(asked)"
    }
}
