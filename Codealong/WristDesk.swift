import UIKit
import WatchConnectivity

/// Answers the Watch app (Watch/), which can't reach a Mac by itself: what there is to talk to,
/// what one of them says, and what you say to it. iOS runs the app behind for each thing asked,
/// with the phone locked in a pocket too, and it stays connected for as long after as when you
/// leave it (`Store.reachBehind`), or until what you said has been answered for.
@MainActor
final class WristDesk: NSObject {
    private unowned let store: Store
    /// What the Watch was last shown of each session, for a reply to go only to that.
    private var read: [String: (row: SessionRow, pending: Pending?, last: String?)] = [:]
    /// The sessions told something from there, by when each was last prompted before it: until that
    /// changes, what it says is from before.
    private var told: [String: (before: Int64, at: Date)] = [:]
    /// What came of each thing sent from there, by its ID; none while it's on its way.
    private var sends: [String: WristWent?] = [:]
    /// Something sent from there is on its way: the Macs aren't let go of meanwhile.
    var busy: Bool { sends.values.contains { $0 == nil } }
    /// A bot's key, from its row's here.
    private static let bot = "bot:"

    init(store: Store) { self.store = store }

    /// Hears the Watch from now on, as iOS wants of an app it may run behind for it.
    func open() {
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    func answer(_ ask: WristAsk) async -> WristAnswer {
        let time = Time("Answer the Watch")
        defer { time.end() }
        // What came of something sent is known here, whatever the Macs say.
        if case .came(let id) = ask { return .went(await came(id)) }
        let heard = await store.reachBehind()
        guard !store.devices.isEmpty else { return .no("Open Codealong on your iPhone and link a Mac first.") }
        if case .list = ask { return .list(await list(heard: heard)) }
        if case .picture(let name) = ask { return await picture(name).map(WristAnswer.picture) ?? .no("There's no picture.") }
        // One sent already isn't sent again for want of a Mac: what came of it is what's asked.
        guard heard else { return .no("No Mac answered. They have to be awake, with Codealong running.") }
        switch ask {
        case .list, .picture, .came: return .done
        case .read(let key):
            switch await turn(key) {
            case .success(let turn): return .turn(turn)
            case .failure(let why): return .no(why.words)
            }
        case .reply(let id, let key, let text, let mark): return .went(await once(id) { await self.reply(key, text, mark) })
        case .answer(let id, let key, let asking, let picks): return .went(await once(id) { await self.answer(key, asking, picks) })
        case .start(let id, let text, let at): return .went(await once(id) { await self.start(text, at) })
        case .seen(let key, let mark):
            // Only the turn that was read: one that has ended since hasn't been.
            if let was = read[key], was.last == mark, let row = store.row(key), row.lastActivity == was.row.lastActivity, row.section == .yourTurn, row.seenable { store.markSeen(key) }
            return .done
        }
    }

    /// Time iOS gives the app behind, handed back when it wants it: it ends an app that keeps it.
    @MainActor
    private final class Time {
        private var id = UIBackgroundTaskIdentifier.invalid
        init(_ name: String) { id = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in self?.end() } }
        func end() {
            guard id != .invalid else { return }
            UIApplication.shared.endBackgroundTask(id)
            id = .invalid
        }
    }

    // MARK: Sending each thing once

    /// The IDs of what was sent from there lately, past the app: sent again after iOS ended it, one
    /// may have gone.
    private static var sent: [String] {
        get { UserDefaults.standard.stringArray(forKey: "wrist.sent") ?? [] }
        set { UserDefaults.standard.set(Array(newValue.suffix(40)), forKey: "wrist.sent") }
    }

    /// Does what was asked with this ID, unless it was before, and says what came of it.
    private func once(_ id: String, _ work: @escaping @MainActor () async -> WristWent) async -> WristWent {
        if !sends.keys.contains(id), !Self.sent.contains(id) {
            sends[id] = .some(nil)
            Self.sent.append(id)
            Task {
                let time = Time("Send from the Watch")
                sends[id] = await work()
                store.leaveIfBehind()
                time.end()
            }
        }
        return await came(id)
    }

    /// What came of it, waiting a few seconds for that.
    private func came(_ id: String) async -> WristWent {
        guard let known = sends[id] else { return .unsure("It may have gone already.") }
        if let known { return known }
        for _ in 0..<50 {
            try? await Task.sleep(for: .milliseconds(150))
            if let went = sends[id] ?? nil { return went }
        }
        return .going
    }

    // MARK: What there is

    private func list(heard: Bool) async -> WristList {
        let waiting = store.queueRows(project: "").compactMap { if case .session(let row, _) = $0.row { row } else { nil } }
        let waits = Set(waiting.map(\.key))
        let bots = store.botList(project: "").bots
        let theirs = Set(bots.compactMap(\.session))
        let recent = store.recent(project: "").filter { !waits.contains($0.key) && !theirs.contains($0.key) && !$0.unattended && !$0.archived }
        return WristList(
            waiting: waiting.prefix(20).map(Self.row),
            // One whose session waits is up there as that.
            bots: bots.filter { $0.session.map(waits.contains) != true }.prefix(12).map(Self.row),
            recent: recent.prefix(10).map(Self.row),
            starts: heard ? await starts() : nil,
            old: !heard
        )
    }

    /// A message to the Watch holds 64 KB, and a wrist far less.
    private static func cut(_ text: String, to most: Int) -> String {
        text.count > most ? text.prefix(most) + "…" : text
    }

    private static func row(_ row: SessionRow) -> WristRow {
        let state: WristRow.State = switch row.status {
        // It paged you, or its bot asked you something, while its turn goes on: it needs you, as Queue
        // has it.
        case _ where row.pagedMidturn || row.askedMidturn: .needs
        case .needs: .needs
        case .error: .error
        case .unread: .turn
        case .working: .working
        default: .idle
        }
        return WristRow(key: row.key, title: cut(row.title, to: 120), emoji: row.emblem?.emoji, picture: name(row.emblem), state: state, since: Date(ms: row.statusSince ?? row.lastActivity))
    }

    private static func row(_ bot: BotRow) -> WristRow {
        let state: WristRow.State = switch bot.standing {
        case .needs, .error: .needs
        case .unread: .turn
        case .working: .working
        default: .idle
        }
        return WristRow(key: Self.bot + bot.key, title: cut(bot.name, to: 120), emoji: bot.face?.emoji, picture: name(bot.face), state: state, stands: cut(bot.status ?? bot.stands, to: 120))
    }

    /// The file name of an emblem's picture, which is the hash of its bytes.
    private static func name(_ emblem: Emblem?) -> String? { emblem?.picture.map { ($0 as NSString).lastPathComponent } }

    private func picture(_ name: String) async -> Data? {
        let emblems = store.sessions.map { ($0.device, $0.emblem) } + store.botList(project: "").bots.map { ($0.device, $0.face) }
        guard let (mac, emblem) = emblems.first(where: { Self.name($0.1) == name }), let path = emblem?.picture, let image = await store.image(mac: mac, path: path) else { return nil }
        return (image.preparingThumbnail(of: CGSize(width: 64, height: 64)) ?? image).pngData()
    }

    // MARK: What one says

    private struct Why: Error { let words: String }

    private func turn(_ key: String) async -> Result<WristTurn, Why> {
        if let bot = bot(key) { return await turn(of: bot) }
        guard let row = store.row(key) else { return .failure(Why(words: "It isn't listed on a linked Mac any more.")) }
        let cannot = store.cannotReach(row).map { "\($0)." }
        if let sent = told[key], row.lastPromptAt == sent.before, Date.now.timeIntervalSince(sent.at) < 60, row.status != .needs {
            var now = Self.row(row)
            (now.state, now.since) = (.working, .now)
            return .success(WristTurn(row: now, says: ["It has your message."], cannot: cannot))
        }
        let working = { (row: SessionRow) in WristTurn(row: Self.row(row), says: Self.doing(row), mark: Self.atWork(row), cannot: cannot) }
        guard row.status != .working else {
            read[key] = nil
            return .success(working(row))
        }
        let (now, turn, pending, last, stale) = await store.spoken(row)
        if now.status == .working { return .success(working(now)) }
        if stale == nil { read[key] = (now, pending, last) }
        // A field that says what words it takes needs a page to write them on.
        let asks = pending.map { p in turn.wants == .answers && p.questions.count <= 6 && p.questions.allSatisfy { $0.options.count <= 10 && $0.hint == nil } ? p.questions : [] } ?? []
        return .success(WristTurn(
            row: Self.row(now),
            // Why it goes ahead of the rest first, which its row there has no room for.
            says: Self.short((turn.ahead.isEmpty ? [] : [turn.ahead]) + turn.pieces),
            asks: asks.map { q in
                WristQuestion(question: Self.cut(q.question, to: 600), choices: q.options.map { .init(label: Self.cut($0.label, to: 120), about: $0.description.map { Self.cut($0, to: 240) }) }, many: q.multiSelect, onlyChoices: q.onlyChoices, needed: q.required || pending?.form != true)
            },
            asking: pending.map(Self.asking) ?? "",
            look: turn.wants == .look || (turn.wants == .answers && asks.isEmpty),
            mark: last,
            cannot: cannot ?? (stale == nil ? nil : "Its Mac didn't say what it said last.")
        ))
    }

    /// What one at work is doing; or that it paged you, or its bot asks you something, and what.
    private static func doing(_ row: SessionRow) -> [String] {
        guard row.pagedMidturn || row.askedMidturn else { return [cut(spokenHeadline(headline: row.headline), to: 400)].filter { !$0.isEmpty } }
        let turn = spokenTurn(row: row, pending: nil, items: [], now: Date.now.ms)
        return short([turn.ahead] + turn.pieces)
    }

    /// Which turn it's working on, as its `mark`.
    private static func atWork(_ row: SessionRow) -> String { "working \(row.lastPromptAt)" }

    private static func asking(_ pending: Pending) -> String { "\(pending.id) \(pending.instance.map(String.init) ?? "")" }

    private static func short(_ pieces: [String]) -> [String] {
        var left = 6000
        let fit = pieces.prefix { left -= $0.count; return left > 0 }
        if fit.isEmpty, let first = pieces.first { return [cut(first, to: 6000)] }
        return fit.count < pieces.count ? Array(fit) + ["There's more on your iPhone."] : Array(fit)
    }

    private func turn(of bot: BotRow) async -> Result<WristTurn, Why> {
        guard let talk = store.botTalk(bot.key) else { return .failure(Why(words: "Its Mac doesn't share its bots.")) }
        do { try await Task.detached { try talk.read() }.value } catch { return .failure(Why(words: words(error))) }
        let lines = talk.lines()
        // What it has said since what you last wrote, the last few things.
        var said: [String] = []
        for line in lines.lines.reversed() {
            if case .you = line.kind { break }
            if case .said(let text, _, _, _, _, let failed, _, _) = line.kind { said.insert(contentsOf: spokenWords(text: text) + [failed].compactMap(\.self), at: 0) }
            if case .updates(_, let latest, _, _) = line.kind { said.insert(contentsOf: spokenWords(text: latest), at: 0) }
            if said.count > 12 { break }
        }
        var row = Self.row(bot)
        if lines.working?.answering == true { row.state = .working }
        let device = store.devices.first { $0.key == bot.device }
        let cannot = device?.online != true ? "\(bot.deviceName) isn't connected." : device?.remoteControl != true ? "Remote control is off on \(bot.deviceName)." : nil
        // Its asks have a page of their own on the phone, with what they show.
        return .success(WristTurn(row: row, says: Self.short(said), look: !bot.asks.isEmpty, cannot: cannot))
    }

    private func bot(_ key: String) -> BotRow? {
        guard key.hasPrefix(Self.bot) else { return nil }
        let own = String(key.dropFirst(Self.bot.count))
        return store.botList(project: "").bots.first { $0.key == own }
    }

    // MARK: What you say

    private func reply(_ key: String, _ text: String, _ mark: String?) async -> WristWent {
        if key.hasPrefix(Self.bot) {
            guard let bot = bot(key), let talk = store.botTalk(bot.key) else { return .not("Its Mac doesn't share that bot any more.") }
            do {
                let sent = try await Task.detached { try talk.send(text: text) }.value
                return sent.uncertain ? .unsure(sent.message) : .sent(key: key, said: nil)
            } catch { return Self.failed(error) }
        }
        guard let row = store.row(key) else { return .not("It isn't listed on a linked Mac any more.") }
        let before = row.lastPromptAt
        var (went, id): (Store.Went, String?)
        if row.status == .working {
            // Words for what it had said, or was at, and it works on something else now.
            if let mark, mark != Self.atWork(row) { return await moved(key, else: "It has moved on since you read it.") }
            if let why = store.cannotReach(row) { return .not("\(why).") }
            (went, id) = await store.tell(row, text)
        } else {
            // Not read there, or this app was started again since: as it is now, where that's what
            // was read.
            if read[key] == nil || read[key]?.last != mark {
                let (now, _, pending, last, stale) = await store.spoken(row)
                if stale != nil { return .not("Its Mac didn't say where it stands, so that hasn't gone.") }
                read[key] = (now, pending, last)
                if let mark, mark != last { return await moved(key, else: "It has moved on since you read it.") }
            }
            guard let was = read[key] else { return .not("Its Mac didn't say where it stands, so that hasn't gone.") }
            (went, id) = await store.reply(was.row, text, after: was.last)
            if case .not(let why) = went {
                // Refused because it has changed, what it says now is what to look at.
                let now = store.row(key)
                return now?.lastActivity == was.row.lastActivity && now?.status == was.row.status ? .not(why) : await moved(key, else: why)
            }
        }
        if went == .going, let id { went = await store.went(id, within: .seconds(40)) }
        switch went {
        case .sent:
            (told[key], read[key]) = ((before, .now), nil)
            // A bot's session of before: its bot took it in the one it keeps going now.
            if let elsewhere = id.flatMap(store.tookElsewhere) {
                told[key] = nil
                return .sent(key: nil, said: elsewhere)
            }
            return .sent(key: key, said: nil)
        case .going: return .unsure("Its Mac hasn't said it has that.")
        case .unsure(let why): return .unsure(why)
        case .not(let why): return .not(why)
        }
    }

    /// One its Mac was asked for and never answered may have been done.
    private static func failed(_ error: any Error) -> WristWent {
        let why = words(error)
        return mayBeDone(error: why) ? .unsure(why) : .not(why)
    }

    /// It isn't where it was read: with what it says now, for you to send it to that instead.
    private func moved(_ key: String, else why: String) async -> WristWent {
        if case .success(let turn) = await turn(key) { .moved(turn) } else { .not(why) }
    }

    private func answer(_ key: String, _ asking: String, _ picks: [WristPick]) async -> WristWent {
        guard let was = read[key], let pending = was.pending, Self.asking(pending) == asking, picks.count == pending.questions.count else { return await moved(key, else: "It's asking something else now.") }
        let answers = zip(pending.questions, picks).filter { !$1.isEmpty }.map { question, pick in
            QuestionAnswer(question: question.question, multiSelect: question.multiSelect, picks: pick.choices.filter(question.options.indices.contains).map { question.options[$0].label } + [pick.own].compactMap(\.self))
        }
        do {
            try await store.answer(was.row, pending, answers)
            read[key] = nil
            return .sent(key: key, said: nil)
        } catch {
            return Self.failed(error)
        }
    }

    // MARK: A new session

    /// Where one starts with no picking: the Mac you last started on, or another that's here while
    /// that one isn't, in the project the list shows.
    private func starts() async -> WristStart? {
        let last = store.lastStart
        let here = store.devices.filter { $0.online && $0.remoteControl }
        guard let device = here.first(where: { $0.key == last.device }) ?? here.first else { return nil }
        let choices = if let known = store.choices[device.key] { known } else { try? await store.startChoices(device.key) }
        guard let account = choices?.account(last: last), let place = account.place(last: last), let worktree = store.startWorktree(device.key, project: last.project, isolatesIn: place.isolatesIn) else { return nil }
        let at = store.devices.count > 1 ? " · \(device.name)" : ""
        return WristStart(words: "\(worktree.chat ? "General chat" : worktree.repo) · \(account.name)\(at)", mac: device.key, worktree: worktree.id, account: account.name, place: place.id)
    }

    private func start(_ text: String, _ at: WristStart) async -> WristWent {
        guard let device = store.devices.first(where: { $0.key == at.mac }), device.online else { return .not("The Mac it was to start on isn't connected.") }
        guard device.remoteControl else { return .not("Remote control is off on \(device.name).") }
        guard store.worktrees(device.key).contains(where: { $0.id == at.worktree }) else { return .not("\(device.name) doesn't list that folder any more. Pull down on the list and try again.") }
        do {
            let started = try await store.startSession(device: device.key, worktree: at.worktree, account: at.account, place: at.place, prompt: plainMessage(said: text, shared: "", images: []), model: nil, effort: nil, newWorktree: false)
            return .sent(key: started.key, said: started.message)
        } catch {
            return Self.failed(error)
        }
    }
}

extension WristDesk: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: (any Error)?) {}
    nonisolated func sessionDidBecomeInactive(_ session: WCSession) {}
    // Another Watch was put on.
    nonisolated func sessionDidDeactivate(_ session: WCSession) { session.activate() }

    nonisolated func session(_ session: WCSession, didReceiveMessageData data: Data, replyHandler: @escaping (Data) -> Void) {
        let reply = Reply(send: replyHandler)
        guard let ask = WristWire.read(WristAsk.self, data) else { return reply.send(WristWire.write(WristAnswer.no("Update Codealong on your iPhone."))) }
        Task { @MainActor in reply.send(WristWire.write(await answer(ask))) }
    }

    /// Called once, from wherever the answer is had.
    private struct Reply: @unchecked Sendable { let send: (Data) -> Void }
}
