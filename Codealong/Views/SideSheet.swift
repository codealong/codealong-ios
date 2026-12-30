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
    @State private var typing = false
    @State private var asking = false
    /// Stop was pressed and the copy hasn't stopped yet: Stop says so, until it has or a while has
    /// gone by (`stopWait`), when pressing it again ends the copy.
    @State private var stopping = false
    /// Which press of Stop the wait is for: a later one has a wait of its own.
    @State private var stopTry = 0
    /// The queued question being sent now or taken out, by id: the others wait for it.
    @State private var acting: String?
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

    /// What's written in its box, kept with what's written to sessions under the session's key
    /// after `draftPrefix`, as the Mac keeps a side box's draft (drafts.ts `sideDraft`): there again
    /// when the sheet comes back, with what Edit or Stop took back though the sheet was put away
    /// before its Mac answered.
    private var text: String {
        get { store.drafts[Self.draftPrefix + key] ?? "" }
        nonmutating set { store.drafts[Self.draftPrefix + key] = newValue.isEmpty ? nil : newValue }
    }

    static let draftPrefix = "side:"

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

    /// The one read, from what its Mac keeps, or as its Mac told of it when it was closed
    /// answering, whichever is the later (the core's `side_past_shown`).
    private var past: (kept: SideKept, turns: [SideTurn], running: Bool, controls: Bool)? {
        guard case .past(let id) = shown, let kept = earlier.first(where: { $0.id == id }) else { return nil }
        let shown = sidePastShown(kept: kept, closing: closing[id])
        return (kept, shown.turns, shown.running, shown.controls)
    }

    /// The one shown is answering: what's asked waits for the turn it's on.
    private var shownRunning: Bool {
        switch showing {
        case .open: open?.running == true
        case .past: past?.running == true
        case .list: false
        }
    }

    /// The id of the one shown while its copy answers, where its Mac stops it and takes a question
    /// into the turn it's on from here (`SideConversation.controls`, `SideKept.controls` for one
    /// closed answering that its Mac hasn't told of since it was read): Stop names it by that
    /// (`stop_side`'s `from`), so it's the one shown that stops. None while the one named settles,
    /// when what shows may be another.
    private var steerable: String? {
        guard whyNot == nil, !settling, !loading else { return nil }
        switch showing {
        case .open:
            if let open, open.controls { return open.id }
        case .past(let id):
            if let past, past.running, past.controls { return id }
        case .list:
            break
        }
        return nil
    }

    /// With nothing written, the button stops the turn the one shown is on; with something, it asks.
    private var stopsHere: Bool {
        steerable != nil && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    /// What can be done from here to a queued question of the one shown, by its line's `queued` id:
    /// none where its Mac can't be reached or doesn't take them.
    private var queuedActs: QueuedActs? {
        guard whyNot == nil, !settling else { return nil }
        return QueuedActs(busy: acting != nil) { id in
            Task { await steer(id) }
        } edit: { id in
            Task { await unqueue(id, edit: true) }
        } remove: { id in
            Task { await unqueue(id, edit: false) }
        }
    }

    /// How long Stop says Stopping before it says the copy hasn't stopped, as the Mac's does.
    private static let stopWait: Duration = .seconds(8)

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
        // Stopped: Stop goes back to being Ask.
        .onChange(of: shownRunning) { _, now in
            if !now { stopping = false }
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
                SideTurns(turns: open.turns, running: open.running, acts: queuedActs)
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
                            EarlierRow(kept: kept, isOpen: kept.id == open?.id, stands: stands(kept)) {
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
                SideTurns(turns: past.turns, running: past.running, acts: queuedActs)
                Text(past.running ? "Closed while it answered: it answers what it was asked, then it’s kept to read." : "What you ask goes on in this one, its copy told what was said.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    /// Where one its Mac keeps stands, as its bubble draws it: answering, the open one or one closed
    /// as it answered; the one whose answer the session waits on you to see (`SessionRow.sideAnswer`,
    /// which its Mac takes off once you've seen the session); or answered.
    private func stands(_ kept: SideKept) -> SideStands {
        if kept.id == open?.id ? open?.running == true : closing[kept.id]?.running ?? kept.answering { return .answering }
        return row?.sideAnswer?.id == kept.id ? .unseen : .answered
    }

    @ViewBuilder
    private var menu: some View {
        // Whatever's written in the box, as Esc twice or ⌘. stops it on the Mac.
        if !settling && steerable != nil {
            Button("Stop its answer", systemImage: "stop.circle") { Task { await stop() } }
                .disabled(stopping)
        }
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
                WritingField(text: Binding(get: { text }, set: { text = $0 }), focused: $typing, label: placeholder, editable: whyNot == nil && !asking, session: key, commandReturn: {
                    Task { await send() }
                })
            }
        } tools: {
            if steerable != nil {
                // Into the turn its copy is on, at once, as ⌃⏎ in the Mac's side box.
                Button {
                    Task { await send(now: true) }
                } label: {
                    SendNowMark(size: sendSize)
                }
                .buttonStyle(.plain)
                .disabled(!canSend)
                .accessibilityLabel("Send now")
                .accessibilityHint("Into the turn it's taking, rather than after it")
            }
        } action: {
            if stopsHere {
                Button {
                    Task { await stop() }
                } label: {
                    StopMark(stopping: stopping, size: sendSize)
                        .contentShape(.circle.inset(by: -replyInset))
                }
                .buttonStyle(.plain)
                .disabled(stopping)
                .accessibilityLabel(stopping ? "Stopping" : "Stop its answer")
            } else {
                Button {
                    Task { await send() }
                } label: {
                    SendMark(ready: canSend || asking, sending: asking, size: sendSize)
                        .contentShape(.circle.inset(by: -replyInset))
                }
                .buttonStyle(.plain)
                .disabled(!canSend)
                .accessibilityLabel("Ask")
                // Held, as the session's Send is: into the turn its copy is on.
                .contextMenu {
                    if steerable != nil {
                        Button {
                            Task { await send(now: true) }
                        } label: {
                            Label("Send now", systemImage: "bolt")
                            Text("Into the turn it's taking")
                        }
                        .disabled(!canSend)
                    }
                }
            }
        }
        .padding(.horizontal)
        .padding(.bottom, 6)
    }

    private var placeholder: String {
        if let whyNot { return whyNot }
        // What's asked meanwhile is queued, on a Mac of any build (the Mac's `asideHint`).
        if shownRunning { return "Ask on the side: it takes this after its current turn" }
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
        // Pressed for a test (`PRESS=side:… scripts/run.sh`), once it's up: by the sheet `SIDE`
        // asked in, not one an answer brought up before it, which it puts away.
        if question != nil, let press = store.pressWhenOpen, press.hasPrefix("side:") {
            store.pressWhenOpen = nil
            await pressed(String(press.dropFirst("side:".count)))
        }
    }

    /// What a test asked to press here (`PRESS=side:<acts>`), acts split by `;`: `ask:<words>`
    /// asks those, `now:<words>` asks them into the turn the copy is on (Send now), `steer`,
    /// `edit` and `remove` press Send now, Edit or Remove beside the first queued question, `stop`
    /// presses Stop, and `wait:<seconds>` waits.
    private func pressed(_ acts: String) async {
        for act in acts.split(separator: ";").map(String.init) {
            if act.hasPrefix("wait:") {
                try? await Task.sleep(for: .seconds(Double(act.dropFirst("wait:".count)) ?? 1))
            } else if act.hasPrefix("ask:") {
                await ask(String(act.dropFirst("ask:".count)))
            } else if act.hasPrefix("now:") {
                // Only where the bolt is offered: there's nothing to press otherwise.
                if steerable != nil { await ask(String(act.dropFirst("now:".count)), now: true) }
            } else if act == "stop" {
                await stop()
            } else if let id = firstQueued {
                switch act {
                case "steer": await steer(id)
                case "edit": await unqueue(id, edit: true)
                case "remove": await unqueue(id, edit: false)
                default: break
                }
            }
        }
    }

    /// The first queued question of the one shown that its Mac acts on from here, by id.
    private var firstQueued: String? {
        let turns: [SideTurn] = switch showing {
        case .open: open?.turns ?? []
        case .past: past?.turns ?? []
        case .list: []
        }
        return turns.enumerated().lazy.compactMap { i, turn in
            sideTurnLine(turn: turn, current: !turns[..<i].contains { !$0.done })?.queued
        }.first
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
            // One that stopped answering, or first told of as stopped (a stop from here, say, of
            // one read as answering): what's kept has the turns it ended with.
            let answered = closing.contains { id, was in was.running && told[id]?.running != true } || told.contains { id, now in !now.running && closing[id] == nil }
            closing = told
            if answered { Task { await readEarlier() } }
        }
    }

    /// Asks what's written; `now`, into the turn the copy is on rather than after it.
    /// Asks what's written; `now`, into the turn the copy is on rather than after it, where it
    /// still answers by the time it goes: once that turn has ended there's none to go into, and
    /// it's asked as Ask does, as the Mac's engine takes ⌃⏎ then.
    private func send(now: Bool = false) async {
        let question = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard canSend else { return }
        // `/done` is for the session's turn: the copy isn't sent it, and the box keeps it.
        if let row, case .refused(let why)? = doneCommand(row: row, text: question, attached: false, waiting: false, aside: true) {
            problem = why
            return
        }
        // Out of the box as it goes, so the box isn't asked again while it's on its way (the
        // sheet put away and opened again, say), and what Edit or Stop takes back meanwhile is
        // all that's left there. It's back if it didn't go.
        text = ""
        await ask(question, now: now && steerable != nil)
    }

    /// Asks the open one, or a new one, or the one being read, which is the open one then. One
    /// that doesn't go is put back in the box, before what's been written there since.
    private func ask(_ question: String, now: Bool = false) async {
        guard let conv = conversation else { return }
        let store = store, key = key
        // `/login` signs its account in on its Mac, as the session's box says: neither the side
        // conversation nor the session is sent it, whether it's typed here or came from the box.
        if let why = loginKept(text: question, account: row?.account ?? "Its account") {
            problem = why
            Self.putBack(question, store: store, key: key)
            return
        }
        let from: String? = if case .past(let id) = showing { id } else { nil }
        asking = true
        defer { asking = false }
        problem = nil
        do {
            _ = try await Task.detached { try conv.askSide(text: question, from: from, now: now) }.value
            open = conv.side()
            shown = .open
        } catch {
            problem = words(error)
            // A question from the session's box (`/side` and it) too: it's here to ask again.
            Self.putBack(question, store: store, key: key)
        }
    }

    /// A question that didn't go back in a session's side box, before what's been written there
    /// since: not again where the box already starts with it, where it was put back when it
    /// didn't go before (`/side` and it from the session's box, tried again, say).
    private static func putBack(_ question: String, store: Store, key: String) {
        let draft = draftPrefix + key
        let written = (store.drafts[draft] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard written != question, !written.hasPrefix(question + "\n\n") else { return }
        store.drafts[draft] = written.isEmpty ? question : question + "\n\n" + written
    }

    /// Stops the turn the one shown is on, as the Mac's Stop does for a side conversation: what
    /// was queued behind it comes back into the box, after what's written there. Stop says
    /// Stopping until the copy has stopped, and says so if it hasn't a while later, when pressing
    /// it again ends the copy.
    private func stop() async {
        guard let conv = conversation, let id = steerable, !stopping else { return }
        // Held as it's asked: the sheet may be put away before its Mac answers.
        let store = store, key = key
        stopping = true
        problem = nil
        stopTry += 1
        let attempt = stopTry
        do {
            let back = try await Task.detached { try conv.stopSide(from: id) }.value
            if !back.isEmpty { Self.addToBox(back, store: store, key: key) }
        } catch {
            stopping = false
            problem = words(error)
            return
        }
        Task {
            try? await Task.sleep(for: Self.stopWait)
            guard attempt == stopTry, stopping, shownRunning else { return }
            stopping = false
            problem = "It hasn\u{2019}t stopped yet. Press Stop again to end its copy."
        }
    }

    /// Sends a queued question into the turn the copy is on, rather than after it.
    private func steer(_ id: String) async {
        guard let conv = conversation, acting == nil else { return }
        acting = id
        defer { acting = nil }
        problem = nil
        do {
            try await Task.detached { try conv.steerSide(id: id) }.value
        } catch {
            problem = words(error)
        }
    }

    /// Takes a queued question out, so it's never asked; with `edit`, its words go in the box to
    /// change and ask from there. It comes out as you start rather than once you're done: the copy
    /// takes it as soon as the turn before it ends.
    private func unqueue(_ id: String, edit: Bool) async {
        guard let conv = conversation, acting == nil else { return }
        let store = store, key = key
        acting = id
        defer { acting = nil }
        problem = nil
        do {
            let question = try await Task.detached { try conv.unqueueSide(id: id) }.value
            if edit {
                Self.addToBox(question, store: store, key: key)
                typing = true
            }
        } catch {
            problem = words(error)
        }
    }

    /// Words in a session's side box after what's written there, as the session's box takes a held
    /// message back: in the app's drafts (`text`), which keep them though the sheet was put away
    /// while its Mac answered.
    private static func addToBox(_ words: String, store: Store, key: String) {
        let draft = draftPrefix + key
        let written = (store.drafts[draft] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        store.drafts[draft] = written.isEmpty ? words : written + "\n\n" + words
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

/// What can be done from the phone to a question queued in a side conversation, by its id, as the
/// Mac's side strip has it beside one (SideStrip.tsx `QueuedRow`).
private struct QueuedActs {
    /// One is being sent now or taken out: wait for that.
    let busy: Bool
    /// Into the turn the copy is on, rather than after it.
    let sendNow: (String) -> Void
    /// Out of the queue into the box below.
    let edit: (String) -> Void
    /// Out, so it's never asked.
    let remove: (String) -> Void
}

/// A side conversation's questions and answers, with what its copy did to answer each.
private struct SideTurns: View {
    let turns: [SideTurn]
    /// Its copy is answering: a turn without its answer is on its way.
    let running: Bool
    /// What a queued question its Mac takes them for (`SideTurnLine.queued`) offers beside it.
    var acts: QueuedActs?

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
                        if let id = line.queued, let acts {
                            QueuedLine(words: line.words ?? "Queued", id: id, acts: acts)
                        } else {
                            SideTurnLineView(line: line)
                        }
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

/// Under a queued question: that it's queued, then Send now, Edit and Remove, as beside a message
/// the session holds (`HeldView`) and as the Mac's side strip has them.
private struct QueuedLine: View {
    let words: String
    let id: String
    let acts: QueuedActs

    var body: some View {
        HStack(spacing: 10) {
            Text(words)
                .font(.caption)
                .foregroundStyle(.secondary)
                .accessibilityHint("Until the answer before it ends")
            Spacer(minLength: 0)
            Group {
                Button("Send now", systemImage: "bolt") { acts.sendNow(id) }
                    .accessibilityHint("Into the turn it's taking, rather than after it")
                Button("Edit", systemImage: "pencil") { acts.edit(id) }
                    .accessibilityHint("Out of the queue into the box below, so it can't go while you change it")
                Button("Remove", systemImage: "trash") { acts.remove(id) }
                    .accessibilityHint("So it's never asked")
            }
            .labelStyle(.iconOnly)
            .font(.footnote)
            .frame(minWidth: 28, minHeight: 28)
            .contentShape(.rect)
            .disabled(acts.busy)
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

/// Where a side conversation stands (lanes.ts `sideStatus`).
private enum SideStands {
    case answering, unseen, answered
}

/// A side conversation's speech bubble, as the Mac has it wherever it lists one (glyphs.tsx
/// `SideGlyph`): with dots while its copy answers, filled blue with an answer you haven't seen, an
/// outline once you have.
private struct SideGlyph: View {
    let stands: SideStands

    var body: some View {
        Image(systemName: symbol)
            .font(.subheadline)
            .foregroundStyle(stands == .unseen ? AnyShapeStyle(.blue) : AnyShapeStyle(.secondary))
            .symbolEffect(.pulse, options: .repeating, isActive: stands == .answering)
    }

    private var symbol: String {
        switch stands {
        case .answering: "ellipsis.bubble"
        case .unseen: "bubble.fill"
        case .answered: "bubble"
        }
    }
}

/// One of a session's side conversations kept on its Mac, by what it was first asked.
private struct EarlierRow: View {
    let kept: SideKept
    /// It's the open one, which shows instead of being read.
    let isOpen: Bool
    let stands: SideStands
    let show: () -> Void

    var body: some View {
        Button(action: show) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                // Its line says where it stands, but for an answer not seen, which only this does.
                SideGlyph(stands: stands)
                    .accessibilityLabel("Not seen yet")
                    .accessibilityHidden(stands != .unseen)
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
        if isOpen { return stands == .answering ? "Open · answering\(asked)" : "Open · last asked \(ago)\(asked)" }
        if stands == .answering { return "Answering\(asked)" }
        return "Answered \(ago)\(asked)"
    }
}
