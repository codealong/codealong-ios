import PhotosUI
import SwiftUI

/// A bot's page, as the Mac's bot panel shows it (BotConversation.tsx, BotAsk.tsx): its face, name
/// and where it stands, its status line, then your conversation with it (what you wrote, its
/// replies and what it said by itself, the turns something else woke it for folded into a line,
/// and where another of its sessions took over), what it asks you, to answer over the box however
/// long ago it asked (`BotAskTray`), and a box at the foot that writes to it, as yours: to its
/// session itself while that takes it (the core's `BotRow::writes_to`), so what you write shows on its
/// way, then queued with Send now while its turn goes on, and Stop ends that turn, as on the session's
/// page. Its session is a step away, in the ⋯ menu and on each turn. Its Mac reads and writes all of
/// it (the core's `BotTalk`), so writing needs remote control on there, as a reply does.
struct BotView: View {
    /// What a bot's place in the list's path starts with, before its key.
    nonisolated static let prefix = "bot:"
    /// Its key here (`BotRow.key`).
    let key: String
    /// Opens another page over this one: a session, a PR or another bot.
    var follow: (String) -> Void = { _ in }
    @Environment(Store.self) private var store
    @Environment(\.openURL) private var openURL
    /// The bot as the core last listed it: read once per change it reports, as every row is
    /// rebuilt to find it.
    @State private var bot: BotRow?
    /// Its Mac, as last listed: links in what's read go by it after the bot is gone from there.
    @State private var mac: String?
    /// Its name, kept once its Mac no longer lists it.
    @State private var called: String?
    @State private var talk: BotTalk?
    @State private var lines: BotLines?
    /// Its asks still open, over the box, as its session's page has them (`Store.sessionBotAsk`).
    @State private var asks: BotAskOver?
    /// You're writing an answer of your own to one, so the keyboard is up for it.
    @State private var writingAsk = false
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
    /// Rename… in its menu, asking for the name.
    @State private var renaming: Renaming?
    @State private var snoozing: SnoozePick?
    @State private var atBottom = true
    /// It has opened at the end of what was read.
    @State private var landed = false
    /// A test asked for its closed asks' lines open (`PRESS=bot:past`).
    @State private var pastOpen = false
    /// Its lines of updates along a turn open, for a test (`PRESS=bot:updates`).
    @State private var updatesOpen = false
    /// Its session's conversation, by its key, for Run beside a shell block in what it said: the
    /// commands run as its session's do, in its folder, as the Mac's bot panel has them since
    /// 442e0d52.
    @State private var session: (key: String, conversation: Conversation)?
    /// Which commands its Mac's shell takes, for Run on a block with no language.
    @State private var commands: UInt32 = 0
    /// The files what it said links to, as a tap opens them.
    @State private var files = FileLinks()
    /// What its session left running in the background is listed, each with its Stop.
    @State private var background: BackgroundShown?
    /// A queued message Edit or Remove didn't take out cleanly, and why.
    @State private var unheld: Unheld?
    /// Its session's turn is being stopped.
    @State private var stopping = false
    /// Photos picked to go with what you write, and how many are still being read.
    @State private var picking = false
    @State private var picked: [PhotosPickerItem] = []
    @State private var loadingPhotos = 0
    @ScaledMetric(relativeTo: .body) private var sendSize: CGFloat = 32

    /// Whether the end of the conversation shows, how tall all of it is, how far down it's
    /// scrolled, and what's over its foot: the box with what's above it, and the keyboard.
    private struct End: Equatable {
        let shown: Bool
        let height: CGFloat
        let offset: CGFloat
        let bottom: CGFloat
    }
    /// Where it was scrolled to as the end went out of view with nothing scrolled nor added: what's
    /// over the box is growing over it, and by how much comes next, as on a session's page
    /// (`ScrollSpot.covered`). By where it was, not since the last frame, as a slow drag moves less
    /// than a point in one.
    @State private var coveredAt: CGFloat?

    private var page: String { Self.prefix + key }
    /// What its files are asked for by.
    private var address: String { botAddress(bot: key) }
    private var macOnline: Bool { store.devices.first { $0.key == bot?.device }?.online == true }
    /// Why nothing can be written to it from here now, if it can't: what it says in place of the
    /// box's words, as a session's box does.
    private var whyNot: String? {
        guard let bot else {
            // Its page can be open as it's archived, deleted or moved to another Mac, which its Mac
            // doesn't tell apart here: whichever it was, it takes no words there now.
            guard let mac else { return "Its Mac doesn't list it any more" }
            if !store.devices.contains(where: { $0.key == mac }) { return "Its Mac isn't linked any more" }
            return "Archived, deleted or moved from \(macName)"
        }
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
            // A picture takes its room once it comes, after the page was placed: at the end, the page
            // stays there, as the Mac's does since 0.62. So it does as what's over the box grows or
            // shrinks: an ask coming in, opened or folded, or the keyboard. Shrinking in an animation,
            // the page is otherwise left scrolled past its end, with a gap over the box.
            .onScrollGeometryChange(for: End.self) { End(shown: $0.atEnd, height: $0.contentSize.height, offset: $0.contentOffset.y, bottom: $0.contentInsets.bottom) } action: { was, now in
                let grew = now.bottom > was.bottom + 0.5
                if was.shown, now.shown, now.bottom < was.bottom - 0.5 {
                    proxy.scrollTo("end", anchor: .bottom)
                } else if was.shown || coveredAt != nil, !now.shown, was.height != now.height || grew {
                    coveredAt = nil
                    proxy.scrollTo("end", anchor: .bottom)
                } else {
                    let from = coveredAt ?? (was.shown ? was.offset : nil)
                    let under = now.shown ? nil : from.flatMap { abs(now.offset - $0) < 1 ? $0 : nil }
                    if coveredAt != under { coveredAt = under }
                    let end = now.shown || under != nil
                    if atBottom != end { atBottom = end }
                }
            }
            // What's added comes into view while you're at the end, as the Mac's does.
            .onChange(of: lines?.lines.last?.id) { _, _ in
                if atBottom { withAnimation { proxy.scrollTo("end", anchor: .bottom) } }
            }
            .onChange(of: lines?.working) { _, _ in
                if atBottom { withAnimation { proxy.scrollTo("end", anchor: .bottom) } }
            }
            // Something you wrote, on its way or held by its session, comes into view wherever you
            // are, as the Mac's panel follows what you send.
            .onChange(of: queued.count + outgoing(sessionRow).count) { was, now in
                if now > was { withAnimation { proxy.scrollTo("end", anchor: .bottom) } }
            }
            // It opens at the end of what's read: what's read first comes after the page has laid
            // out, so the scroll's own anchor doesn't take it there.
            .onChange(of: lines?.loaded == true && !(lines?.lines.isEmpty ?? true)) { _, now in
                if now && !landed {
                    landed = true
                    Task { @MainActor in proxy.scrollTo("end", anchor: .bottom) }
                }
            }
            // A hard edge by the box's own solid ground, not `safeAreaBar`, as on a session's page: with
            // an ask's keyboard up, the scroll pocket iOS puts around such a bar moved the conversation
            // and didn't bring it back.
            .safeAreaInset(edge: .bottom) { box.background(.background, ignoresSafeAreaEdges: .bottom) }
        }
        .environment(\.openURL, OpenURLAction { openLink($0) })
        .environment(\.runPlace, runPlace)
        // A queued message's images are read from its Mac, as a session's are.
        .environment(\.imageMac, bot?.device)
        // The pictures and files in what it said are asked for by the bot, whose session's record
        // hasn't got them.
        .environment(\.conversationKey, address)
        .overlay(alignment: .top) {
            if let opening = files.opening {
                FileDownloadPill(file: opening.file, key: address) { files.cancel() }
                    .padding(.horizontal)
                    .padding(.top, 6)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.snappy, value: files.opening?.id)
        .modifier(OpensFiles(links: files, key: address, mac: bot?.device))
        .navigationTitle(called ?? "Bot")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                ImproveButton()
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu { menu } label: { Image(systemName: "ellipsis") }
                    .accessibilityLabel("More")
            }
        }
        .asksName($renaming) { name, ask in Task { await rename(name, ask) } }
        .sheet(item: $snoozing) { SnoozePicker(pick: $0) }
        .sheet(item: $background) { shown in
            if let session = bot?.session { BackgroundSheet(key: session, showFirst: shown.showFirst) }
        }
        .asksToCall(address)
        // Read again as it's added to (`said`), and once its Mac connects.
        .task(id: "\(key) \(bot?.said ?? 0) \(macOnline)") { await read() }
        // Run needs its session, which another can take over, and its Mac's remote control, which
        // can come on while this is open.
        .task(id: "\(bot?.session ?? "") \(whyNot == nil)") { await learnCommands() }
        // It and its session's turn, as the feed tells of them, without reading again.
        .onChange(of: store.tick, initial: true) { _, _ in
            bot = store.bot(key)
            if let bot { (mac, called) = (bot.device, bot.name) }
            // Not under another page: this one can go from there without coming back.
            if store.showing == page { store.follow(bot?.session, on: page) }
            lines = talk?.lines() ?? lines
            readAsks()
            settleSent()
        }
        // What its session held and gave back as its turn was stopped, or ended on an error.
        .task(id: "\(sessionRow?.returned.map(\.id) ?? [])\(whyNot == nil)\(sending)") { takeReturned() }
        // Why a message to its session didn't go: it's back in the box.
        .onChange(of: store.sendNotes[page], initial: true) { _, note in
            guard let note else { return }
            store.sendNotes[page] = nil
            (said, saidFailed) = (note.here, true)
        }
        // One answered or dismissed on its session's page, or in another window, goes from here too.
        .onChange(of: store.asksClosed) { _, _ in readAsks() }
        .task(id: lines?.loaded == true) { await pressForTest() }
        .onAppear {
            store.showing = page
            store.follow(bot?.session, on: page)
        }
        .onDisappear {
            store.follow(nil, on: page)
            if store.showing == page { store.showing = nil }
        }
    }

    /// What a test asks to press here once the conversation is read (`PRESS=bot:<acts>
    /// scripts/run.sh`, with `OPEN=bot:<slug>`): acts split by `;`, `send:<words>` writes those to
    /// it as the box does, `now:<words>` as Send now does, `stop` stops its turn, `tasks` lists what it
    /// left running, `answer:<words>` answers the ask over the box with them as a choice's
    /// button does, `dismiss` dismisses it as its Dismiss does, `ask:<n>` brings up the nth of its
    /// open asks and `fold` folds them, as taps on them do, `question:<n>` shows the nth question of the
    /// one over the box and `pick:<label>` picks that choice of the one showing, `earlier` reads the page before,
    /// `opens:<path>` opens a file it named, by its path as it wrote it, as a tap on it does,
    /// `rename`, `fresh`, `pause`, `resume`, `quiet`, `loud` (each on or off) and `call` do what its menu does, `past` opens its closed asks' lines,
    /// and `wait:<seconds>` waits.
    private func pressForTest() async {
        guard lines?.loaded == true, let press = store.pressWhenOpen, press.hasPrefix(Self.prefix) else { return }
        store.pressWhenOpen = nil
        for act in press.dropFirst(Self.prefix.count).split(separator: ";").map(String.init) {
            if act.hasPrefix("wait:"), let secs = Double(act.dropFirst("wait:".count)) {
                try? await Task.sleep(for: .seconds(secs))
            } else if act.hasPrefix("send:") {
                text = String(act.dropFirst("send:".count))
                await send()
            } else if act.hasPrefix("now:") {
                text = String(act.dropFirst("now:".count))
                await send(now: true)
            } else if act == "stop" {
                await stop()
            } else if act == "tasks" {
                background = BackgroundShown(showFirst: true)
            } else if act == "fold" {
                withAnimation(.snappy) { store.foldAsks(of: key) }
            } else if act.hasPrefix("ask:"), let n = Int(act.dropFirst("ask:".count)), let asks, asks.asks.indices.contains(n - 1) {
                bringUp(asks.asks[n - 1].key)
            } else if act.hasPrefix("question:"), let n = Int(act.dropFirst("question:".count)), let ask = asks?.shown(store.askTrays[key]) {
                withAnimation(.snappy) { store.askDrafts[AskDraft.key(bot: key, ask: ask.key), default: AskDraft()].at = n - 1 }
            } else if act.hasPrefix("pick:"), let ask = asks?.shown(store.askTrays[key]) {
                var kept = store.askDrafts[AskDraft.key(bot: key, ask: ask.key)] ?? AskDraft()
                kept.pick(String(act.dropFirst("pick:".count)), for: ask.questions[kept.shown(of: ask)], in: ask)
                withAnimation(.snappy) { store.askDrafts[AskDraft.key(bot: key, ask: ask.key)] = kept }
            } else if act.hasPrefix("answer:"), let ask = asks?.shown(store.askTrays[key]) {
                // `answer:<words>|<words>`: each question's in turn.
                let given = act.dropFirst("answer:".count).split(separator: "|").map(String.init)
                let picks = zip(ask.questions, given).map { BotPick(question: $0.question, picks: [$1]) }
                do { try await settle(ask, .answer(picks)) } catch {
                    said = words(error)
                    saidFailed = true
                }
            } else if act.hasPrefix("uncheck:"), let ask = asks?.shown(store.askTrays[key]), let offered = ask.archive?.sessions.first(where: { $0.title == act.dropFirst("uncheck:".count) }) {
                withAnimation(.snappy) { store.askDrafts[AskDraft.key(bot: key, ask: ask.key), default: AskDraft()].toggle(offered.key) }
            } else if act == "archive", let ask = asks?.shown(store.askTrays[key]), let offer = ask.archive {
                let unchecked = store.askDrafts[AskDraft.key(bot: key, ask: ask.key)]?.unchecked ?? []
                do { try await settle(ask, .archive(botArchiveSays(archive: offer, unchecked: Array(unchecked)).keys)) } catch {
                    said = words(error)
                    saidFailed = true
                }
            } else if act == "dismiss", let ask = asks?.shown(store.askTrays[key]) {
                do { try await settle(ask, .dismiss) } catch {
                    said = words(error)
                    saidFailed = true
                }
            } else if act == "rename", let ask = naming {
                renaming = Renaming(ask)
            } else if act == "quiet", let heard {
                await setQuiet(!store.isQuiet(heard))
            } else if act == "loud", let heard {
                await setLoud(!heard.loud)
            } else if act == "earlier" {
                await readEarlier()
            } else if act.hasPrefix("opens:") {
                let path = String(act.dropFirst("opens:".count))
                let named = { saidFiles.last { $0.written == path || $0.path == path } }
                for _ in 0..<30 where named() == nil { try? await Task.sleep(for: .milliseconds(500)) }
                if let file = named(), let url = URL(string: sentLinkTo(file: file)) { _ = openLink(url) }
            } else if act == "call" {
                await store.calling.startForTest(address)
            } else if act == "past" {
                pastOpen = true
            } else if act == "updates" {
                updatesOpen = true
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
            if lines.loaded && lines.lines.isEmpty && queued.isEmpty && outgoing(sessionRow).isEmpty {
                Text("Nothing said yet. What you write below goes to \(bot?.name ?? "it"), and its replies show here; what else wakes it shows only when it has something to tell you.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            let open = Set(asks?.asks.map(\.key) ?? [])
            ForEach(lines.lines, id: \.id) { line in
                BotLineView(line: line, open: open, pastOpen: pastOpen, updatesOpen: updatesOpen, bringUp: bringUp, show: follow)
            }
            Apart { underLines(lines.working) }
        } else if problem == nil {
            ProgressView().frame(maxWidth: .infinity)
        }
    }

    /// Under what's been said: what's on its way to its session, what that does now, and what waits.
    @ViewBuilder
    private func underLines(_ working: BotWorking?) -> some View {
        let row = sessionRow
        let held = queued
        // What you wrote to its session that its conversation hasn't got yet.
        ForEach(outgoing(row)) { o in
            OutgoingView(outgoing: o, held: o.held(in: row), working: row?.status == .working) {
                if let key = bot?.session { store.dismissOutgoing(key, id: o.id) }
            }
        }
        if let row, let waits = row.waitsOn {
            // Its turn is over, or held: what it waits on, as its session's page says it.
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                WaitsOnLine(waits: waits)
                Button { follow(row.key) } label: { Image(systemName: "doc.text") }
                    .buttonStyle(.borderless)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityLabel("Watch it in the session")
            }
        } else if let working {
            WorkingLine(working: working, show: follow)
        }
        if let waits = bot?.waits { BotWaitsLine(words: waits) }
        // What you wrote that waits for its turn to end, as the Mac's panel shows it under the
        // conversation (QueuedMessages.tsx, since 3ed049a0): Send now, Edit and Remove.
        ForEach(held, id: \.id) { m in heldView(m, row) }
        // One taken out that's no longer held to say why under: its words are still yours to
        // write again.
        if let unheld, !held.contains(where: { $0.id == unheld.id }) {
            UnheldView(unheld: unheld, putInBox: unheld.words.map { w in { putInBox(w) } }) { self.unheld = nil }
        }
    }

    @ViewBuilder
    private var menu: some View {
        CallButton(key: address)
        if let session = bot?.session ?? bot?.kept {
            Button("Open its session", systemImage: "text.bubble") { follow(session) }
        }
        // The PRs its session is on, its helpers' while they're open among them, as the Mac's
        // panel of a bot has them on chips.
        OpenPrs(prs: bot?.prs ?? []) { pr in
            if let listed = store.pr(pr.key), !listed.slug.isEmpty { follow(PrView.prefix + listed.key) } else if let url = URL(string: pr.url) { openURL(url) }
        }
        // Its session is named with it, on a Mac that names both from a phone.
        if let ask = naming {
            Button("Rename…", systemImage: "pencil") {
                renaming = Renaming(ask)
            }
            .disabled(!macOnline)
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
            if let session = sessionRow, session.snoozes {
                SnoozeMenu(row: session, auto: { store.autoSnooze(session.key) }) { until, wake in
                    Task { await snooze(session.key, until: until, wake: wake) }
                } pick: {
                    snoozing = SnoozePick(id: session.key, title: "Snooze") { until in Task { await snooze(session.key, until: until) } }
                }
                .disabled(!macOnline)
            }
            if let heard {
                Section {
                    Toggle("Quiet", systemImage: "speaker.slash", isOn: Binding(get: { store.isQuiet(heard) }, set: { on in Task { await setQuiet(on) } }))
                    Toggle("Loud", systemImage: "speaker.wave.2", isOn: Binding(get: { heard.loud }, set: { on in Task { await setLoud(on) } }))
                }
            }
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

    /// What Rename… asks, where the session it keeps going names it too: one idle for days, which the
    /// list leaves out, as well.
    private var naming: RenameAsk? {
        bot?.session.flatMap { store.rows([$0]).first?.rename }.flatMap { $0.bot ? $0 : nil }
    }

    private func rename(_ name: String, _ ask: RenameAsk) async {
        guard let session = bot?.session else { return }
        do {
            try await store.rename(session, to: name, asked: ask)
        } catch {
            said = words(error)
            saidFailed = true
        }
    }

    /// Its session, which says how much you hear of it, as that one's menu has it too, where it can be
    /// said from here. Between sessions its Mac doesn't say, so it's changed there.
    private var heard: SessionRow? { sessionRow.flatMap { store.canBeLoud($0) ? $0 : nil } }

    /// Snoozes the bot, or with no time wakes it, as its Mac knows it now (`BotRow.snoozedAs`): it can
    /// have gone on in another session while a time was picked. Its Mac ends it when it next asks you
    /// something.
    private func snooze(_ session: String, until: Date?, wake: SnoozeWake? = nil) async {
        guard let asked = bot?.snoozedAs, !asked.isEmpty else {
            (said, saidFailed) = ("It has no session to snooze now. Try again once its next one is there.", true)
            return
        }
        do {
            try await store.snooze(session, as: asked, until: until, wake: wake)
            (said, saidFailed) = (until.map { "Snoozed until \(Snooze.ends($0, wake: wake))." } ?? "Awake: it waits on you again as it would.", false)
        } catch {
            (said, saidFailed) = (words(error), true)
        }
    }

    /// Quiets it, or makes it heard again.
    private func setQuiet(_ on: Bool) async {
        await hear(on ? "Quiet: its turns won’t wait on you, only what needs you will." : "Heard again: its turns wait on you as before.") { try await store.quiet($0, on) }
    }

    /// Makes it Loud, or takes that off.
    private func setLoud(_ on: Bool) async {
        await hear(on ? "Loud: it goes ahead of the rest each time it waits on you." : "Not Loud any more.") { try await store.loud($0, on) }
    }

    /// Changes how much you hear of it, then says so (`done`), or why it couldn't, over the box. By the
    /// bot's own address: another session may take over from this one as it's asked.
    private func hear(_ done: String, _ ask: (String) async throws -> Void) async {
        do {
            try await ask(address)
            (said, saidFailed) = (done, false)
        } catch {
            (said, saidFailed) = (words(error), true)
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
            // What's written already is where the box would say it.
            if let whyNot, !text.isEmpty {
                Text(whyNot)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
            }
            // What it asks you, however far up it asked, as over its session's box.
            if let asks {
                BotAskTray(over: asks, crowded: typing, writingOwn: $writingAsk, opened: { typing = false }, settle: settle)
                    .padding(.vertical, 4)
            }
            if let commands = sessionRow?.background {
                BackgroundLine(background: commands) { background = BackgroundShown() }
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
            }
            if let session = bot?.session, store.listening.on?.key == session {
                ListeningStrip()
            }
            CallStrip(key: address)
            // A photo picked or pasted goes with what you write, kept on its Mac as a session's box
            // keeps one, as the Mac's bot box takes one since 04b34b2a.
            ReplyBox(open: typing || !text.isEmpty || !attached.isEmpty, size: sendSize, attach: whyNot == nil ? { picking = true } : nil, took: { attach($0) }, attachDisabled: sending) {
                if !attached.isEmpty {
                    AttachedRow(images: attached) { id in store.detach(id, from: page) }
                }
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
                    WritingField(text: Binding(get: { text }, set: { text = $0 }), focused: $typing, label: placeholder, editable: whyNot == nil && !sending, pasted: whyNot == nil ? { data in
                        if let data { attach(data) } else { fail("The image you copied couldn't be read.") }
                    } : nil, reading: $loadingPhotos, commandReturn: {
                        Task { await send() }
                    })
                }
            } tools: {
                if bot?.writesTo != nil, sessionRow?.steerable == true {
                    // Into the turn its session is taking, at once, as on that one's page.
                    Button {
                        Task { await send(now: true) }
                    } label: {
                        SendNowMark(size: sendSize)
                    }
                    .buttonStyle(.plain)
                    .disabled(!canSend)
                    .accessibilityLabel("Send now")
                    .accessibilityHint("Into the turn it's taking, rather than once the step it's on ends")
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
                    .accessibilityLabel(stopping ? "Stopping" : "Stop this turn")
                // Its session is who listens: before its first, there's none to.
                } else if let session = bot?.session, text.isEmpty, attached.isEmpty, !busy, whyNot == nil, store.listening.on?.key != session, store.calling.on == nil, store.canListen(session) {
                    ListenButton(key: session, calls: address, size: sendSize)
                } else {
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
        }
        .padding(.horizontal)
        .padding(.bottom, 6)
        .animation(.snappy, value: said)
        .photosPicker(isPresented: $picking, selection: $picked, maxSelectionCount: 6, matching: .images)
        .onChange(of: picked) { _, items in
            guard !items.isEmpty else { return }
            picked = []
            loadingPhotos += items.count
            for item in items {
                Task {
                    let data = try? await item.loadTransferable(type: Data.self)
                    loadingPhotos -= 1
                    if let data { attach(data) } else { fail("That photo couldn't be read from your library.") }
                }
            }
        }
    }

    /// The images going with what you write, kept on its Mac, under its page's key.
    private var attached: [AttachedImage] { store.attached[page] ?? [] }

    private func attach(_ data: Data) {
        guard let device = bot?.device else { return }
        store.attach(data, to: page, mac: device) { why in fail(why) }
    }

    private func fail(_ why: String) {
        said = why
        saidFailed = true
    }

    private var placeholder: String {
        if let whyNot { return whyNot }
        return "Talk to \(bot?.name ?? "it")"
    }

    /// Words, or images alone, once each is kept on its Mac.
    private var canSend: Bool {
        let words = !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return whyNot == nil && !busy && (words || !attached.isEmpty) && loadingPhotos == 0 && !attached.contains { $0.state == .keeping }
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
        // A follow-up Codex offers goes in the box, as on a session's page.
        if let prompt = followUpPrompt(url: url.absoluteString) {
            if let whyNot {
                store.notice = whyNot
            } else if !sending {
                text = text.allSatisfy(\.isWhitespace) ? prompt : text + "\n\n" + prompt
                typing = true
            }
            return .handled
        }
        if let linked = sentLink(url: url.absoluteString) {
            if let file = saidFiles.first(where: linked.names) {
                files.open(file, at: linked.line, of: address, on: mac, store: store)
            } else {
                store.notice = "That file is no longer in the conversation."
            }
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

    /// The files in what's read of its conversation, and in its open asks, which can be further back.
    private var saidFiles: [SentFile] {
        guard let lines else { return [] }
        return lines.lines.flatMap(\.files) + (asks?.asks ?? []).flatMap(\.files)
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
        settleSent()
        readAsks()
        await learnCommands()
        await findNamed()
    }

    /// Links to the files what it said names that its Mac says are there, as a session's page does.
    private func findNamed() async {
        guard macOnline, let talk else { return }
        if await Task.detached(operation: { talk.findNamed() }).value {
            lines = talk.lines()
            readAsks()
        }
    }

    /// Its asks still open, for over the box: none once its Mac no longer lists it.
    private func readAsks() {
        let now = bot.flatMap { store.sessionBotAsk($0.key, bot: $0.id) }
        if now != asks { asks = now }
    }

    /// Brings an ask up over the box, from its line in the conversation.
    private func bringUp(_ ask: String) {
        typing = false
        withAnimation(.snappy) { store.showAsk(ask, of: key) }
    }

    /// An ask answered or dismissed here goes from the box now, for its next.
    private func closed(_ ask: BotAskView) {
        withAnimation(.snappy) {
            store.closedAsk(ask.key, of: key)
            readAsks()
        }
    }

    /// Its session's row, listed or not: a bot's session can be in a worktree the list leaves out, and is
    /// kept while this page shows it (`Store.follow(_:on:)`).
    private var sessionRow: SessionRow? {
        bot?.session.flatMap { store.rows([$0]).first }
    }

    /// Stop is in send's place while its session's turn runs and there's nothing to send, as on that
    /// one's page.
    private var stopsHere: Bool {
        whyNot == nil && !busy && sessionRow?.stoppable == true && text.allSatisfy(\.isWhitespace) && attached.isEmpty
    }

    private func stop() async {
        guard let key = bot?.session, let conv = store.conversation(key) else { return }
        stopping = true
        defer { stopping = false }
        do {
            (said, saidFailed) = (try await Task.detached { try conv.stop() }.value, false)
        } catch {
            (said, saidFailed) = (words(error), true)
        }
    }

    /// What you wrote to its session, whose row is `row`, that's on its way there, but what that holds,
    /// which shows once: under the conversation (`queued`), or in it from a Mac before 0.50.
    private func outgoing(_ row: SessionRow?) -> [Outgoing] {
        guard let key = bot?.session else { return [] }
        let held = Set((row?.queued ?? []).map(\.id))
        let removing = store.removals[key]?.contains(where: \.going) == true
        return (store.outgoing[key] ?? []).filter { o in
            // One that isn't yours, sent into the turn from its session's page, stays there, as does
            // your answer to what that waited on, which no entry of the bot's has.
            if o.read || o.card != nil || o.sentAs != .prompt { return false }
            guard let id = o.heldAs else { return true }
            return !held.contains(id) && !removing
        }
    }

    /// What its conversation has now of what you wrote to its session: no longer on its way.
    private func settleSent() {
        if let talk, let key = bot?.session { store.shown(key, talk: talk) }
    }

    /// What you wrote that its session holds until its turn ends (the core's `BotRow::queued`,
    /// from Macs of 0.50 or later): less those sent into the turn or taken out from here, as a
    /// session's page leaves them out.
    private var queued: [HeldMessage] {
        guard let bot, let key = bot.session else { return [] }
        let steered = Set((store.outgoing[key] ?? []).compactMap { o -> String? in
            if case .steer(let id) = o.how { id } else { nil }
        })
        let removed = Set((store.removals[key] ?? []).map(\.id))
        return bot.queued.filter { !steered.contains($0.id) && !removed.contains($0.id) }
    }

    /// A message its session holds, with what can be done to it from here, as a session's page has
    /// it: Send now while the turn would take it sooner, and Edit and Remove then too, or wherever
    /// Codealong holds it (`unqueues`).
    private func heldView(_ m: HeldMessage, _ row: SessionRow?) -> HeldView {
        guard let key = bot?.session, let row else { return HeldView(message: m, busy: true, why: nil) }
        var view = HeldView(message: m, busy: store.removals[key]?.contains(where: \.going) == true, why: unheld?.id == m.id ? unheld?.why : nil)
        guard store.cannotReach(row) == nil else { return view }
        if row.steerable {
            view.sendNow = { Task { await steer(m, in: key) } }
        }
        if row.unqueues {
            view.remove = { Task { await removeHeld(m, in: key) } }
            if bot?.writesTo != nil, let words = store.heldWords(key, m) {
                view.edit = { Task { await editHeld(m, words: words, in: key) } }
            }
        }
        return view
    }

    /// Why Send now didn't, said over the box: the message can be gone from the queue by then (a turn
    /// took it), with nowhere under it to say so.
    private func steer(_ m: HeldMessage, in key: String) async {
        if let why = await store.steer(key, message: m) {
            said = why
            saidFailed = true
        }
    }

    private func removeHeld(_ m: HeldMessage, in key: String) async {
        unheld = nil
        if let why = await store.unqueue(key, message: m) {
            unheld = Unheld(id: m.id, why: why, removing: true)
        }
    }

    /// Takes a queued message out and puts its words in the box, as on its session's page: once it's
    /// out, so one its turn took first isn't there to send twice. Where its Mac couldn't say it came
    /// out cleanly, they're offered under why (`UnheldView`).
    private func editHeld(_ m: HeldMessage, words: String, in key: String) async {
        unheld = nil
        if let why = await store.unqueue(key, message: m) {
            unheld = Unheld(id: m.id, why: why, removing: true, words: words)
        } else {
            putInBox(words)
        }
    }

    private func putInBox(_ words: String) {
        text = SessionView.adding(words, after: text)
        unheld = nil
        typing = true
    }

    /// What Codealong held for its session and gave back goes in the box after what's written there,
    /// once, here or on that one's page, whichever takes it first: still running or not, as the bot
    /// takes what the box sends either way.
    private func takeReturned() {
        guard whyNot == nil, !sending, let key = bot?.session, let listed = sessionRow?.returned, !listed.isEmpty, let conv = store.conversation(key) else { return }
        if let words = conv.takeReturned(listed: listed) { text = SessionView.adding(words, after: text) }
    }

    /// Where the commands in what it said run, for Run beside a shell block: its session, on its
    /// Mac, where it can be acted on from here.
    private var runPlace: RunPlace? {
        guard whyNot == nil, let session, session.key == bot?.session, let row = store.rows([session.key]).first else { return nil }
        return RunPlace(conversation: session.conversation, mac: Names.short(row.deviceName), account: row.account, commandsKnown: commands > 0) {
            said = $0
            saidFailed = false
        }
    }

    /// Its session's conversation, and which commands its Mac's shell takes, for Run on a block
    /// with no language: asked whenever it's read, as a session's page asks. The core asks its Mac
    /// once a minute at most.
    private func learnCommands() async {
        guard whyNot == nil, let key = bot?.session else { return }
        if session?.key != key {
            guard let conv = store.conversation(key) else { return }
            session = (key, conv)
        }
        guard let conv = session?.conversation else { return }
        commands = await Task.detached { conv.learnCommands() }.value
    }

    private func readEarlier() async {
        guard let talk else { return }
        do {
            try await Task.detached { try talk.readEarlier() }.value
        } catch {
            problem = words(error)
        }
        lines = talk.lines()
        await findNamed()
    }

    /// Writes what's in the box to it: the box empties as it goes, and what you wrote comes back
    /// before anything you wrote since if it didn't go. While its session takes it, it goes there as a
    /// message on its page does, shown on its way at once, `now` into the turn it's taking.
    private func send(now: Bool = false) async {
        let wrote = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard canSend, let talk else { return }
        // Its images after its words, as the Mac's bot box writes them (the core's
        // `message_with_images`). They leave the box as it goes, wherever the page is by then, so
        // nothing sends them twice; ones attached meanwhile wait for the next, and those that went
        // come back if it doesn't go.
        let going = attached
        let message = messageWithImages(text: wrote, references: going.compactMap(\.reference))
        store.attached[page] = nil
        if let session = bot?.writesTo {
            text = ""
            (said, saidFailed) = (nil, false)
            store.post(session, title: called ?? "the bot", text: message, how: .send(now: now), box: page)
            return
        }
        sending = true
        text = ""
        defer { sending = false }
        do {
            let sent = try await Task.detached { try talk.send(text: message) }.value
            (said, saidFailed) = (sent.message, sent.uncertain)
        } catch {
            store.attached[page] = going + (store.attached[page] ?? [])
            text = text.isEmpty ? wrote : wrote + "\n\n" + text
            said = words(error)
            saidFailed = true
        }
        lines = talk.lines()
    }

    /// Has its Mac do `act` with one of its asks: throws why it didn't go, for the ask to say.
    private func settle(_ ask: BotAskView, _ act: BotAskAct) async throws {
        guard let talk else { throw Busy() }
        guard !sending && !acting && !answering else { throw Busy() }
        answering = true
        defer { answering = false }
        said = try await Task.detached { try act.settle(ask, with: talk) }.value
        saidFailed = false
        lines = talk.lines()
        closed(ask)
    }
}

/// What an answer says while something else asked of its Mac waits on its answer.
private struct Busy: LocalizedError {
    var errorDescription: String? { "Wait a moment: what was asked of its Mac before hasn't been answered yet." }
}

/// A bot's face, its name and where it stands, its status line, and what's in its way.
struct BotHeader: View {
    let bot: BotRow
    var compact = false

    var body: some View {
        TimelineView(.everyMinute) { context in
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 12) {
                    BotFace(bot: bot, size: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(bot.name).font(compact ? .headline : .title3.weight(.semibold))
                        // Another Mac has a bot of this name: this one's Mac tells them apart.
                        if bot.namedTwice {
                            Text("On \(bot.deviceName)")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                        HStack(spacing: 6) {
                            // Idle or with no session, its words say it: no dot's room before them.
                            if let mark = bot.badge { StatusMark(mark: mark) }
                            Text(stands(now: context.date))
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                if let status = bot.status {
                    Text(status)
                        .font(.subheadline)
                        .lineLimit(compact ? 2 : nil)
                        .accessibilityLabel("Its status: \(status)")
                }
                if bot.pausedApart {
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
        guard let next = bot.wakesAt, Double(next) / 1000 > now.timeIntervalSince1970 else { return bot.stands }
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
                                    if let mark = bot.badge {
                                        StatusMark(mark: mark)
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
    let face: Emblem?
    /// The Mac the bot is on, which keeps its picture.
    let mac: String
    let size: CGFloat

    init(bot: BotRow, size: CGFloat) { (face, mac, self.size) = (bot.face, bot.device, size) }

    /// The bot a PR is with.
    init(bot: PrBotRow, size: CGFloat) { (face, mac, self.size) = (bot.face, bot.device, size) }

    var body: some View {
        Group {
            if let face {
                EmblemView(emblem: face, mac: mac, size: size * 0.7)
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
    /// The asks over the box, by their keys. One open by the conversation alone isn't there to
    /// answer: its bot is on its Mac's list no more, or the feed or the conversation is behind.
    var open: Set<String> = []
    /// Its closed asks' lines open, for a test (`PRESS=bot:past`).
    var pastOpen = false
    /// Its lines of updates open, for a test (`PRESS=bot:updates`).
    var updatesOpen = false
    /// Brings an open ask up over the box, by its key.
    let bringUp: (String) -> Void
    let show: (String) -> Void

    var body: some View {
        switch line.kind {
        case .you(_, _, _, let ran?):
            RanCommand(ran)
        case .you(let text, let at, let answers, nil):
            VStack(alignment: .trailing, spacing: 4) {
                HStack {
                    Spacer(minLength: 40)
                    Group {
                        if answers.isEmpty {
                            PromptText(text: text)
                        } else {
                            YourAnswers(answers: answers)
                        }
                    }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(Color.accentColor.opacity(0.15), in: .rect(cornerRadius: 16))
                        .textSelection(.enabled)
                }
                // When it went, as under yours on the Mac.
                Ago(at: at)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        case .said(let text, let about, let at, let worked, let cause, let failed, let session, let files):
            VStack(alignment: .leading, spacing: 6) {
                if let failed {
                    Text(failed).font(.footnote.weight(.semibold)).foregroundStyle(.red)
                }
                if !text.isEmpty { MarkdownText(text: text, files: files) }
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
        case .files(let caption, let files, let elsewhere, let at, let alone, let cause, let session):
            HandedFiles(caption: caption, files: files, elsewhere: elsewhere, at: at, alone: alone, cause: cause, session: session, show: show)
        case .ask(let ask, let state, let asked, let dismissed, let merged, let came, let archived):
            // Open, it's answered over the box, and its line brings it up there; closed, or not there
            // to answer, it folds to a line that opens to what it asked, what you wrote after it a row
            // of its own, as the Mac's conversation has it since ab497393.
            if state == .open, open.contains(ask.key) {
                OpenAskLine(ask: ask) { bringUp(ask.key) }
            } else {
                PastAskLine(ask: ask, state: state, asked: asked, dismissed: dismissed, merged: merged, came: came, archived: archived, pressed: pastOpen)
            }
        case .tookOver(let text, let at):
            TookOverLine(text: text, at: at)
        case .updates(let count, let latest, let at, let updates):
            UpdatesLine(count: count, latest: latest, at: at, updates: updates, show: show, pressed: updatesOpen)
        }
    }
}

/// Files it put in front of you, where it did (BotConversation.tsx `Files`): the card its session's page
/// has. Its reply under them says when; where that's folded away, the card does, with what woke its
/// turn and the way there. Those it put there on another Mac before it moved are only named.
private struct HandedFiles: View {
    let caption: String?
    let files: [SentFile]
    let elsewhere: [String]
    let at: Int64
    let alone: Bool
    let cause: String?
    let session: String?
    let show: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if elsewhere.isEmpty {
                SentFilesView(files: files, caption: caption, headed: true)
            } else {
                VStack(alignment: .leading, spacing: 2) {
                    Label(caption ?? (elsewhere.count == 1 ? "1 file" : "\(elsewhere.count) files"), systemImage: "paperclip")
                    Text("\(elsewhere.joined(separator: ", ")), on the Mac it was on then").foregroundStyle(.secondary)
                }
                .font(.caption)
            }
            if alone {
                HStack(spacing: 8) {
                    Ago(at: at)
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
        }
    }
}

/// Where another of its sessions took over: a line across, its words and when in the middle
/// (BotConversation.tsx `TookOver`). Its words can be long, saying why ("Session 4 took over:
/// session 3 had grown past 300k tokens of context"), so they wrap between the rules, as the Mac's
/// do: kept to one line, they made the whole page wider than the screen, cut off on both sides.
private struct TookOverLine: View {
    let text: String
    let at: Int64

    var body: some View {
        HStack(spacing: 8) {
            rule
            TimelineView(.everyMinute) { context in
                Text(verbatim: "\(text) · \(Ago.words(at, now: context.date))")
            }
            .multilineTextAlignment(.center)
            // Its words take the room they need first; the rules have what's left.
            .layoutPriority(1)
            rule
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
    }

    /// A rule either side, never narrower than a stub, so a line that wraps still reads as one.
    private var rule: some View {
        VStack { Divider() }.frame(minWidth: 16)
    }
}

/// How long ago, kept up to date.
struct Ago: View {
    let at: Int64

    var body: some View {
        TimelineView(.everyMinute) { context in
            Text(Self.words(at, now: context.date))
        }
    }

    static func words(_ at: Int64, now: Date) -> String {
        let ago = Clock.ago(at, now: now)
        return ago == "now" ? "just now" : "\(ago) ago"
    }
}

/// Your answers to a bot's ask or a session's questions, a question to a line: its header, else
/// its words, then what you picked or wrote, as the Mac's bubble of your answers lays them out
/// (ThreadRows.tsx `YourAnswers`). As written: an answer of `---` is that, not a rule.
struct YourAnswers: View {
    let answers: [AnswerLine]

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(answers.enumerated()), id: \.offset) { _, line in
                if let header = line.header {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(verbatim: header)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.primary.opacity(0.08), in: .capsule)
                            .accessibilityLabel(line.question)
                        Text(verbatim: line.answer).font(.body)
                    }
                } else {
                    VStack(alignment: .leading, spacing: 2) {
                        // Drawn as the questions card draws it, as yours: its lines as written.
                        MarkdownText(text: line.question, written: true).font(.caption).foregroundStyle(.secondary)
                        Text(verbatim: line.answer).font(.body)
                    }
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// An ask that's closed, or not there to answer (its bot gone, say), as one quiet line (BotAsk.tsx `PastBotAsk`): that it asked you, or that
/// it was dismissed, and what, with Superseded where a newer one took its place; it opens to its
/// words, what it's about, its questions with what you picked, and why it was dismissed.
private struct PastAskLine: View {
    let ask: BotAskView
    let state: BotAskState
    let asked: [Question]
    let dismissed: String?
    /// What its merge's own click came to, where that answered it: "Merged", or "Queued".
    var merged: String?
    /// What its Mac said came of its merge, or of what it archived.
    var came: String?
    /// Its archive's own tap answered it.
    var archived = false
    /// A test asked for it open (`PRESS=bot:past`).
    var pressed = false
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation(.snappy) { open.toggle() }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    // An untitled one is named by its question, with its bold and code.
                    Text(AttributedString(state == .dismissed ? "Dismissed · " : "Asked you · ") + MarkdownText.label(markdownLineMarked(text: ask.headline))).lineLimit(1)
                    if state == .superseded {
                        Text("Superseded").fontWeight(.semibold).fixedSize()
                    }
                    if let merged {
                        // In merged PRs' purple, as the Mac's line has it beside its title.
                        Label(merged, systemImage: "arrow.triangle.merge")
                            .fontWeight(.semibold)
                            .foregroundStyle(.purple)
                            .fixedSize()
                    }
                    if archived {
                        Label("Archived", systemImage: "archivebox").fontWeight(.semibold).fixedSize()
                    }
                    Spacer(minLength: 0)
                    Ago(at: ask.at).fixedSize()
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityValue(open ? "Open" : "Folded")
            if open {
                VStack(alignment: .leading, spacing: 8) {
                    if !ask.text.isEmpty { MarkdownText(text: ask.text, files: ask.files).font(.subheadline) }
                    if !ask.about.isEmpty { MarkdownText(text: ask.about).font(.subheadline) }
                    AskedList(questions: asked, files: ask.files, choices: ask.questions)
                    if let dismissed {
                        Text(dismissed).font(.caption).foregroundStyle(.secondary)
                    }
                    if let came {
                        Text(came).font(.caption).foregroundStyle(.secondary)
                    }
                    if state == .superseded {
                        Text("It asked again since: the newer question takes your answer.").font(.caption).foregroundStyle(.secondary)
                    }
                }
                .padding(.leading, 18)
            }
        }
        .onChange(of: pressed, initial: true) {
            if pressed { open = true }
        }
    }
}

/// What it said along a turn of yours, in a row, as one line with the latest, open to each in full
/// (BotConversation.tsx `Updates`).
private struct UpdatesLine: View {
    let count: String
    let latest: String
    let at: Int64
    let updates: [BotUpdate]
    let show: (String) -> Void
    /// Opened for a test (`PRESS=bot:updates`).
    var pressed = false
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation(.snappy) { open.toggle() }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    Text(count).fontWeight(.semibold)
                    if !open { Text(MarkdownText.inline(latest)).lineLimit(1) }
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
                ForEach(Array(updates.enumerated()), id: \.offset) { _, update in
                    VStack(alignment: .leading, spacing: 6) {
                        MarkdownText(text: update.text, files: update.files)
                        HStack(spacing: 8) {
                            Ago(at: update.at)
                            Spacer(minLength: 0)
                            if let session = update.session {
                                Button { show(session) } label: { Image(systemName: "doc.text") }
                                    .buttonStyle(.borderless)
                                    .accessibilityLabel("Show it in the session")
                            }
                        }
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }
                    .padding(.leading, 18)
                }
            }
        }
        .onChange(of: pressed, initial: true) {
            if pressed { open = true }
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

/// Your picks and words so far for one bot ask: each question's, by its words, and which question
/// you're on where it has several, so it's the same one on the bot's page and its session's, and
/// when you come back.
struct AskDraft: Equatable {
    var picks: [String: [String]] = [:]
    var own: [String: String] = [:]
    /// The question showing, by its place.
    var at = 0
    /// The sessions of its offer to archive you've unchecked, by their keys, which stay open.
    var unchecked: Set<String> = []

    /// Where one is kept (`Store.askDrafts`): by its bot's key and its ask's.
    static func key(bot: String, ask: String) -> String { "\(bot) \(ask)" }

    /// Nothing's picked nor written, or what was has been taken back.
    var isEmpty: Bool { unchecked.isEmpty && picks.values.allSatisfy(\.isEmpty) && own.values.allSatisfy { $0.allSatisfy(\.isWhitespace) } }

    /// Checks one of the sessions it offers to archive, or unchecks it.
    mutating func toggle(_ session: String) {
        if unchecked.remove(session) == nil { unchecked.insert(session) }
    }

    /// The place of the question showing.
    func shown(of ask: BotAskView) -> Int { max(0, min(at, ask.questions.count - 1)) }

    /// Each question's answer as it stands: its picks, then words of your own.
    func answers(to ask: BotAskView) -> [BotPick] {
        ask.questions.map { q in
            let typed = (own[q.question] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            // A choice that's no longer offered, the question asked again with others, is no pick.
            let picked = (picks[q.question] ?? []).filter { label in q.options.contains { $0.label == label } }
            if !q.multiSelect { return BotPick(question: q.question, picks: typed.isEmpty ? Array(picked.prefix(1)) : [typed]) }
            return BotPick(question: q.question, picks: picked + (typed.isEmpty ? [] : [typed]))
        }
    }

    /// Which of its questions have a pick or words.
    func answered(of ask: BotAskView) -> [Bool] { answers(to: ask).map { !$0.picks.isEmpty } }

    /// Where Next goes from the one showing, or none, where Answer takes its place (the core's
    /// `askQuestionAfter`).
    func next(in ask: BotAskView) -> Int? {
        askQuestionAfter(answered: answered(of: ask), at: UInt32(shown(of: ask))).map(Int.init)
    }

    /// A choice tapped: picked or taken back where the question takes several. Where it takes one, it's
    /// in place of the last and of words of your own, as the last you gave is the answer, and is all the
    /// question takes, so the next without an answer shows, as on the Mac.
    mutating func pick(_ label: String, for q: BotAskQuestion, in ask: BotAskView) {
        if q.multiSelect {
            var now = picks[q.question] ?? []
            if let i = now.firstIndex(of: label) { now.remove(at: i) } else { now.append(label) }
            picks[q.question] = now
        } else {
            picks[q.question] = [label]
            own[q.question] = nil
            if let next = next(in: ask) { at = next }
        }
    }

    /// Words of your own: in place of a pick where it takes one, beside them where it takes several.
    mutating func write(_ words: String, for q: BotAskQuestion) {
        own[q.question] = words
        if !q.multiSelect && !words.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { picks[q.question] = nil }
    }
}

/// A bot's ask to you (BotAsk.tsx, QuestionSteps): its title, the words ahead of its questions,
/// a question with the choices it offers as buttons (the one it recommends marked) and a box for
/// words of your own, and what it's about. One question is answered with a tap on a choice, or, where
/// it takes several, with Answer once they're picked. Several questions show one at a time, as a
/// session's do (`QuestionsCard`), with a strip of them to go between them: a choice goes on to the
/// next without an answer, or Next does, and once each has a pick or words, Answer sends them
/// together. It goes to the bot as yours. It shows over a box, its session's or its page's
/// (`BotAskTray`), out of the page's scroll: it scrolls past a point, so a long ask leaves the page its
/// room, but the question showing and how it's answered keep their place under what's said ahead of
/// them, where there's the room (`inSight`). Answered or dismissed, it goes from there, and in the
/// bot's conversation it's a line (`PastAskLine`).
struct AskCard: View {
    let name: String
    /// Where its draft is kept (`Store.askDrafts`): its bot's key and its own.
    let draftKey: String
    let ask: BotAskView
    /// Why it can't be answered from here now, if it can't: said in place of the note, its buttons
    /// off.
    let whyNot: String?
    /// Words of your own for it have the keyboard.
    @Binding var writing: Bool
    /// Folds it to its line.
    let fold: () -> Void
    /// Does what's been tapped with it.
    let settle: (BotAskAct) async throws -> Void
    @Environment(Store.self) private var store
    /// What this card has on its way but an answer, in a word: "Dismissing…".
    @State private var under: String?
    /// The question whose words of your own have the keyboard.
    @FocusState private var ownFocused: String?
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.verticalSizeClass) private var tall
    /// The question showing, among what scrolls with it.
    private static let question = "question"

    private var draft: AskDraft { store.askDrafts[draftKey] ?? AskDraft() }
    /// Its answer is on its way, from this card or another of the same ask.
    private var busy: Bool { store.askSending.contains(draftKey) }
    /// A tap on a choice answers it: one question, one pick.
    private var quick: Bool { ask.questions.count == 1 && ask.questions.first?.multiSelect == false }
    /// It has several questions, which show one at a time.
    private var stepped: Bool { ask.questions.count > 1 }
    /// The question showing stays in sight, with how it's answered, while what's said ahead of it
    /// scrolls, on a screen with the height for that: one of several, or the only one where its choices
    /// are a few plain words each.
    private var inSight: Bool {
        guard !typeSize.isAccessibilitySize, tall != .compact else { return false }
        if stepped { return true }
        guard quick, let q = ask.questions.first else { return false }
        return ask.merge == nil && ask.archive == nil && q.options.count <= 4 && !FlowChoices.detailed(q.options)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .center, spacing: 8) {
                // On its side, a phone hasn't the height for the questions' strip under it.
                if stepped, tall == .compact {
                    Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange)
                        .accessibilityLabel("\(name) asks you")
                    steps
                } else {
                    Label("\(name) asks you", systemImage: "questionmark.bubble.fill")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.orange)
                        .lineLimit(1)
                }
                Spacer(minLength: 8)
                Button(action: fold) {
                    Image(systemName: "chevron.down")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .frame(minWidth: 28, minHeight: 28)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Fold it away")
                .accessibilityHint("To read the conversation")
            }
            let q = ask.questions[draft.shown(of: ask)]
            if inSight {
                if ask.title != nil || !ask.text.isEmpty || !ask.about.isEmpty {
                    // Less of it with several, whose strip takes some room, and which it's read once for.
                    scrolling(most: stepped ? 110 : 150) {
                        VStack(alignment: .leading, spacing: 8) {
                            ahead
                            after
                        }
                    }
                }
                if stepped { steps.layoutPriority(2) }
                // First to the room there is: how it's answered. What it asks comes before what's ahead of
                // it only while you write, with the keyboard up; else each has its share, so neither is
                // out of reach. Long choices scroll with it rather than push it off.
                scrolling(most: 260) {
                    VStack(alignment: .leading, spacing: 8) {
                        asks(q)
                        choices(q)
                    }
                }
                // Another question starts at its top.
                .id(q.question)
                .layoutPriority(ownFocused == nil ? 0 : 1)
                own(q).layoutPriority(2)
            } else {
                if stepped, tall != .compact { steps }
                ScrollViewReader { page in
                    scrolling(most: 320) {
                        VStack(alignment: .leading, spacing: 12) {
                            ahead
                            VStack(alignment: .leading, spacing: 8) {
                                asks(q)
                                choices(q)
                                own(q)
                            }
                            .id(Self.question)
                            after
                        }
                    }
                    // Gone on to another, or come back to one, that's what shows, not what's said ahead
                    // of them all.
                    .onChange(of: draft.shown(of: ask)) { _, _ in
                        withAnimation(.snappy) { page.scrollTo(Self.question, anchor: .top) }
                    }
                    .onAppear {
                        if draft.shown(of: ask) > 0 { page.scrollTo(Self.question, anchor: .top) }
                    }
                }
            }
            if let failed = store.askFailed[draftKey] {
                Text(failed).font(.footnote).foregroundStyle(.red)
            }
            // Not while you write your answer to its one question, whose Answer is beside the field: the
            // room is the question's.
            if !quick || ownFocused == nil { foot }
        }
        .onChange(of: ownFocused) { _, now in
            withAnimation(.snappy) { writing = now != nil }
        }
        // Answered, folded or put behind another with the keyboard up, it goes with its field.
        .onDisappear { writing = false }
        .accessibilityElement(children: .contain)
    }

    /// Its questions, to go between them.
    private var steps: some View {
        QuestionStrip(headers: ask.questions.map(\.header), answered: draft.answered(of: ask), shown: draft.shown(of: ask), go: step)
    }

    /// That it doesn't wait for you, or what's going on with it, beside Dismiss and, where a tap on a
    /// choice doesn't answer it, Next while another question has no answer, then Answer.
    private var foot: some View {
        // Its words over the buttons at the largest text sizes, where they left each a few letters.
        let row = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        return row {
            Text(busy ? under ?? "Answering…" : whyNot.map { "\($0): it can be answered once it's on." } ?? "Keeps working until you answer")
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                // As the Mac's: it closes the ask, and the bot is told quietly to drop it.
                Button("Dismiss") { Task { await settle(.dismiss, saying: "Dismissing…") } }
                    .buttonStyle(.bordered)
                    .disabled(busy || whyNot != nil)
                    .accessibilityHint("Closes the ask and tells \(name) you're dropping it")
                if let next = draft.next(in: ask) {
                    // Its Mac away, the rest can still be read.
                    Button("Next") { step(next) }
                        .buttonStyle(.borderedProminent)
                        .disabled(busy)
                } else if !quick {
                    Button("Answer") { Task { await go(collected) } }
                        .buttonStyle(.borderedProminent)
                        .disabled(busy || whyNot != nil || !complete)
                }
            }
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .layoutPriority(1)
        }
    }

    /// As tall as what's in it, up to `most`, past which it scrolls.
    private func scrolling(most: CGFloat, @ViewBuilder _ content: () -> some View) -> some View {
        let content = content()
        return UpTo(most: most) {
            ScrollView {
                content.frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollBounceBehavior(.basedOnSize)
            .modifier(FadesWhereCut())
        }
    }

    /// Its title, and what it says ahead of its questions.
    @ViewBuilder
    private var ahead: some View {
        if let title = ask.title {
            Text(title).font(.headline)
        }
        if !ask.text.isEmpty {
            MarkdownText(text: ask.text, files: ask.files).font(.subheadline)
        }
    }

    /// What it's about.
    @ViewBuilder
    private var after: some View {
        if !ask.about.isEmpty {
            MarkdownText(text: ask.about).font(.subheadline)
        }
    }

    /// What one of its questions asks.
    private func asks(_ q: BotAskQuestion) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            // Among several, the strip names it.
            if let header = q.header, !stepped {
                Text(header.uppercased()).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
            }
            MarkdownText(text: q.question, files: ask.files)
            // Said, as a tap on one doesn't answer it or go on to the next.
            if q.multiSelect {
                Text("Pick one or more").font(.caption).foregroundStyle(.secondary)
            }
            // The choice that merges a PR, apart from the others, as the Mac's tray leads with it.
            if let merge = ask.merge {
                BotMergeCard(merge: merge, busy: busy || whyNot != nil, merging: under == merge.working) { Task { await settle(.merge(head: merge.head), saying: merge.working) } }
            }
            // So is the one that archives sessions.
            if let offer = ask.archive {
                BotArchiveCard(archive: offer, unchecked: draft.unchecked, busy: busy || whyNot != nil, toggle: { key in
                    withAnimation(.snappy) { store.askDrafts[draftKey, default: AskDraft()].toggle(key) }
                }) { keys in Task { if !keys.isEmpty { await settle(.archive(keys), saying: "Archiving…") } } }
            }
        }
    }

    /// The choices it offers for a question.
    @ViewBuilder
    private func choices(_ q: BotAskQuestion) -> some View {
        if !q.options.isEmpty {
            FlowChoices(choices: q.options, picked: draft.picks[q.question] ?? [], busy: busy || whyNot != nil) { label in
                if quick {
                    Task { await go([BotPick(question: q.question, picks: [label])]) }
                } else {
                    var kept = draft
                    kept.pick(label, for: q, in: ask)
                    show(kept)
                }
            }
        }
    }

    /// The field for words of your own, with Answer beside it where they answer the whole ask.
    private func own(_ q: BotAskQuestion) -> some View {
        HStack(spacing: 8) {
            TextField(q.options.isEmpty ? "Write your answer" : "Or write an answer of your own", text: Binding(get: { draft.own[q.question] ?? "" }, set: { words in
                // A field that grows with its words takes Return as a line break, not as `onSubmit`.
                if returnPressed(before: draft.own[q.question] ?? "", after: words) {
                    entered()
                } else {
                    store.askDrafts[draftKey, default: AskDraft()].write(words, for: q)
                }
            }), axis: .vertical)
                .textFieldStyle(.roundedBorder)
                .lineLimit(1...4)
                .submitLabel(quick ? .send : draft.next(in: ask) != nil ? .next : .done)
                .focused($ownFocused, equals: q.question)
            if quick {
                Button("Answer") { Task { await go(collected) } }
                    .buttonStyle(.borderedProminent)
                    .disabled(busy || whyNot != nil || !complete)
            }
        }
        // Not while its answer is on its way: what goes was taken as it set out.
        .disabled(whyNot != nil || busy)
    }

    /// What Return in the field does, as its key says: sends the answer to one question that takes one;
    /// among several, goes on to the next without an answer, as on the Mac, and never answers them all;
    /// else puts the keyboard away, as with the last of them or one that takes several picks, which you
    /// may not have done picking: Answer is there to send them.
    private func entered() {
        if quick, complete {
            Task { await go(collected) }
        } else if let next = draft.next(in: ask) {
            step(next)
        } else {
            ownFocused = nil
        }
    }

    /// Goes to another of its questions.
    private func step(_ i: Int) {
        var kept = draft
        kept.at = i
        show(kept)
    }

    /// Keeps a draft that may have gone on to another question. With the keyboard up for the last one's
    /// words, it stays up for one that takes only words, and goes for one with choices, which it would
    /// leave little room.
    private func show(_ kept: AskDraft) {
        let q = ask.questions[kept.shown(of: ask)].question
        if let writing = ownFocused, writing != q { ownFocused = ask.questions[kept.shown(of: ask)].options.isEmpty ? q : nil }
        withAnimation(.snappy) { store.askDrafts[draftKey] = kept }
    }

    private var collected: [BotPick] { draft.answers(to: ask) }

    /// Every question has a pick or words.
    private var complete: Bool { collected.allSatisfy { !$0.picks.isEmpty } }

    private func go(_ picks: [BotPick]) async {
        guard picks.allSatisfy({ !$0.picks.isEmpty }) else { return }
        await settle(.answer(picks), saying: nil)
    }

    /// `saying`: what it says meanwhile, for anything but an answer.
    private func settle(_ what: BotAskAct, saying words: String?) async {
        guard whyNot == nil, !busy else { return }
        under = words
        defer { under = nil }
        await act { try await settle(what) }
    }

    /// Answers or dismisses it, one at a time: its draft goes once it has, and why it didn't is kept
    /// where its line says so too, as it can be folded, or another brought up, by then.
    private func act(_ close: () async throws -> Void) async {
        guard !busy else { return }
        let key = draftKey
        store.askSending.insert(key)
        store.askFailed[key] = nil
        defer { store.askSending.remove(key) }
        do {
            try await close()
            store.askDrafts[key] = nil
        } catch {
            store.askFailed[key] = words(error)
        }
    }
}

/// A question's choices as buttons, as many to a line as fit, those picked filled in, the one the
/// bot recommends saying so, and each one's words under it where it has some. What one would look
/// like is under its button rather than in it, so its words can be selected without picking it.
struct FlowChoices: View {
    let choices: [BotChoice]
    let picked: [String]
    let busy: Bool
    let pick: (String) -> Void

    /// Some of them say more than their labels: words, a preview, or files under them.
    static func detailed(_ choices: [BotChoice]) -> Bool {
        choices.contains { $0.description != nil || $0.preview != nil || !$0.files.isEmpty }
    }

    var body: some View {
        if Self.detailed(choices) {
            VStack(alignment: .leading, spacing: 8) { buttons }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { buttons }
                VStack(alignment: .leading, spacing: 8) { buttons }
            }
        }
    }

    private var buttons: some View {
        ForEach(choices, id: \.label) { choice in
            let on = picked.contains(choice.label)
            Button { pick(choice.label) } label: {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Text(choice.label)
                        if choice.recommended {
                            Text("Recommended").font(.caption2.weight(.semibold)).foregroundStyle(on ? AnyShapeStyle(.white.opacity(0.85)) : AnyShapeStyle(.secondary))
                        }
                    }
                    if let description = choice.description {
                        Text(MarkdownText.label(description)).font(.caption).foregroundStyle(on ? AnyShapeStyle(.white.opacity(0.85)) : AnyShapeStyle(.secondary)).multilineTextAlignment(.leading)
                    }
                }
                // A long one wraps, whole, rather than being cut to a line where room's short.
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
            }
            .buttonStyle(ChoiceStyle(on: on))
            .disabled(busy)
            .accessibilityAddTraits(on ? .isSelected : [])
            if let preview = choice.preview {
                ChoicePreviewView(preview: preview)
            }
            if !choice.files.isEmpty {
                SentFilesView(files: choice.files, caption: nil)
            }
        }
    }
}

/// The choice of a bot's ask that merges a PR (`BotMerge`), set apart from its other choices as the
/// Mac's tray has it (BotMergeChoice.tsx): the merge's mark and the bot's label for it, the PR as
/// GitHub named it and what picking it does, its own button, which alone merges it, and the terms it
/// merges on. In the button's place, that the PR merged, closed or moved on since the bot asked, by its
/// merge box as its Mac reads it now, or that its Mac takes no tap for it from here.
private struct BotMergeCard: View {
    let merge: BotMerge
    /// It's answered, or can't be from here now.
    let busy: Bool
    /// GitHub is at it.
    let merging: Bool
    let go: () -> Void
    @Environment(Store.self) private var store
    @Environment(\.imageMac) private var mac
    @State private var stale: String?

    private var online: Bool { store.devices.first { $0.key == mac }?.online == true }
    /// Its Mac merges at a tap from here.
    private var takes: Bool { store.devices.first { $0.key == mac }?.takesMerges == true }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: "arrow.triangle.merge").foregroundStyle(.purple)
                Text(MarkdownText.label(markdownLineMarked(text: merge.option))).fontWeight(.semibold)
                Spacer(minLength: 4)
                Text("Merges a PR").font(.caption2.weight(.semibold)).foregroundStyle(.purple).fixedSize()
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(merge.title).font(.subheadline.weight(.medium))
                Text(merge.what).font(.caption.monospaced()).foregroundStyle(.secondary)
            }
            // Its Mac away, the card's own foot says so.
            if let why = stale ?? (takes || busy ? nil : merge.there) {
                Text(why).font(.footnote.weight(.medium))
            } else {
                Button(action: go) {
                    Label(merging ? merge.working : merge.button, systemImage: "arrow.triangle.merge").font(.subheadline.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .tint(.purple)
                .controlSize(.small)
                .disabled(busy)
                .padding(.vertical, 2)
            }
            Text(merge.terms).font(.caption).foregroundStyle(.secondary)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.purple.opacity(0.08), in: .rect(cornerRadius: 10, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(.purple.opacity(0.35)))
        .accessibilityElement(children: .contain)
        // Read again once its Mac is back, and not while it's away; a read that fails, or that a
        // newer one replaced, leaves what was known.
        .task(id: "\(merge.repo)#\(merge.number)@\(merge.head) \(mac ?? "") \(online)") {
            guard let mac, online else { return }
            guard let read = try? await store.mergeStale(merge, mac: mac), !Task.isCancelled else { return }
            stale = read
        }
    }
}

/// The choice of a bot's ask that archives idle sessions (`BotArchive`), set apart from its other choices
/// as the Mac's tray has it (BotArchiveChoice.tsx): the bot's label for it, each session with why the bot
/// thinks it's done with, or why it can't be archived as asked any more, a check for each where there are
/// several, the terms, and its own button. A tap on a title opens its session.
private struct BotArchiveCard: View {
    let archive: BotArchive
    let unchecked: Set<String>
    /// It's answered, or can't be from here now.
    let busy: Bool
    let toggle: (String) -> Void
    let go: ([String]) -> Void
    @Environment(Store.self) private var store
    @Environment(\.imageMac) private var mac

    /// Its Mac archives at a tap from here.
    private var takes: Bool { store.devices.first { $0.key == mac }?.takesAsks == true }

    var body: some View {
        let says = botArchiveSays(archive: archive, unchecked: Array(unchecked))
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: "archivebox").foregroundStyle(.tint)
                // Its button says how many it archives, so the bot's label has the line where they'd not fit.
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        option.fixedSize()
                        Spacer(minLength: 4)
                        Text(archive.does).font(.caption2.weight(.semibold)).foregroundStyle(.tint).fixedSize()
                    }
                    option
                }
            }
            .accessibilityElement(children: .combine)
            VStack(alignment: .leading, spacing: 2) {
                ForEach(archive.sessions, id: \.key) { session($0) }
            }
            // Its Mac away, the card's own foot says so.
            if let stale = says.stale ?? (takes || busy ? nil : archive.there) {
                Text(stale).font(.footnote.weight(.medium))
            } else {
                Button { go(says.keys) } label: {
                    Label(says.button, systemImage: "archivebox").font(.subheadline.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(busy || says.keys.isEmpty)
            }
            // Under the button, which a card with hardly the height for both keeps in sight.
            if says.stale == nil {
                Text(says.terms).font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.tint.opacity(0.08), in: .rect(cornerRadius: 10, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(.tint.opacity(0.35)))
    }

    private var option: some View {
        Text(MarkdownText.label(markdownLineMarked(text: archive.option))).fontWeight(.semibold)
    }

    private func session(_ s: BotArchiveSession) -> some View {
        let on = s.stale == nil && !unchecked.contains(s.key)
        return HStack(alignment: .firstTextBaseline, spacing: 4) {
            if archive.sessions.count > 1 {
                Button { toggle(s.key) } label: {
                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary))
                        .frame(width: 30, height: 34, alignment: .leading)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .disabled(busy || s.stale != nil)
                .accessibilityLabel("Archive \(s.title)")
                .accessibilityAddTraits(on ? .isSelected : [])
            }
            Button { store.openWhenListed = s.key } label: {
                VStack(alignment: .leading, spacing: 1) {
                    Text(s.title).font(.subheadline).lineLimit(2).multilineTextAlignment(.leading)
                    if let under = s.stale ?? s.reason {
                        Text(under).font(.caption).foregroundStyle(s.stale == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.orange)).multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint("Opens the session")
        }
    }
}

/// A choice's button: bordered, filled in once picked. A rounded rectangle, not a capsule: a long
/// choice wraps, and a capsule several lines tall is an oval.
private struct ChoiceStyle: ButtonStyle {
    let on: Bool
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
            .background(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.fill.secondary), in: .rect(cornerRadius: 10, style: .continuous))
            .opacity(enabled ? (configuration.isPressed ? 0.7 : 1) : 0.5)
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

/// What was sent to a bot that its session hasn't got yet, and what it waits for (the core's
/// `BotRow::waits`), on the bot's page and its session's: the bot's conversation shows what you wrote
/// as soon as it's sent, whether or not it has gone in.
struct BotWaitsLine: View {
    let words: String

    var body: some View {
        Label(words, systemImage: "hourglass")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private extension BotLine {
    /// The pictures and files in what this line says.
    var files: [SentFile] {
        switch kind {
        case .said(_, _, _, _, _, _, _, let files): files
        case .ask(let ask, _, _, _, _, _, _): ask.files
        case .updates(_, _, _, let updates): updates.flatMap(\.files)
        case .files(_, let files, _, _, _, _, _): files
        case .you, .quiet, .tookOver: []
        }
    }
}
