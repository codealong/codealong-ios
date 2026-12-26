import UIKit
import WatchConnectivity

/// Answers the Watch app (Watch/), which can't reach a Mac by itself: what there is to talk to,
/// what one of them says, and what you say to it. iOS runs the app behind for each thing asked,
/// with the phone locked in a pocket too, and it stays connected for as long after as when you
/// leave it (`Store.reachBehind`).
@MainActor
final class WristDesk: NSObject {
    private unowned let store: Store
    /// What the Watch was last shown of each session, for a reply to go only to that.
    private var read: [String: (row: SessionRow, pending: Pending?, last: String?)] = [:]
    /// The sessions told something from there, by when each was last prompted before it: until that
    /// changes, what it says is from before.
    private var told: [String: (before: Int64, at: Date)] = [:]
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
        // The time iOS gives for one message is short, and a Mac can take a while to answer.
        let time = UIApplication.shared.beginBackgroundTask(withName: "Answer the Watch")
        defer { if time != .invalid { UIApplication.shared.endBackgroundTask(time) } }
        let heard = await store.reachBehind()
        guard !store.devices.isEmpty else { return .no("Open Codealong on your iPhone and link a Mac first.") }
        switch ask {
        case .list: return .list(await list(heard: heard))
        case .picture(let name): return await picture(name).map(WristAnswer.picture) ?? .no("There's no picture.")
        default: break
        }
        guard heard else { return .no("No Mac answered. They have to be awake, with Codealong running.") }
        switch ask {
        case .list, .picture: return .done
        case .read(let key): return await turn(key)
        case .reply(let key, let text, let mark): return .went(await reply(key, text, mark))
        case .answer(let key, let mark, let picks): return .went(await answer(key, mark, picks))
        case .start(let text): return .went(await start(text))
        case .came(let id): return .went(Self.went(await store.went(id, within: .seconds(8)), id, key: nil))
        case .seen(let key):
            if let row = store.row(key), row.section == .yourTurn, row.seenable { store.markSeen(key) }
            return .done
        }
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
            starts: heard ? await startsAt()?.words : nil,
            old: !heard
        )
    }

    private static func row(_ row: SessionRow) -> WristRow {
        let state: WristRow.State = switch row.status {
        case .needs: .needs
        case .error: .error
        case .unread: .turn
        case .working: .working
        default: .idle
        }
        return WristRow(key: row.key, title: row.title, emoji: row.emblem?.emoji, picture: name(row.emblem), state: state, since: Date(ms: row.statusSince ?? row.lastActivity))
    }

    private static func row(_ bot: BotRow) -> WristRow {
        let state: WristRow.State = switch bot.standing {
        case .needs, .error: .needs
        case .unread: .turn
        case .working: .working
        default: .idle
        }
        return WristRow(key: Self.bot + bot.key, title: bot.name, emoji: bot.face?.emoji, picture: name(bot.face), state: state, stands: bot.status ?? bot.stands)
    }

    /// The file name of an emblem's picture, which is the hash of its bytes.
    private static func name(_ emblem: Emblem?) -> String? { emblem?.picture.map { ($0 as NSString).lastPathComponent } }

    private func picture(_ name: String) async -> Data? {
        let emblems = store.sessions.map { ($0.device, $0.emblem) } + store.botList(project: "").bots.map { ($0.device, $0.face) }
        guard let (mac, emblem) = emblems.first(where: { Self.name($0.1) == name }), let path = emblem?.picture, let image = await store.image(mac: mac, path: path) else { return nil }
        return (image.preparingThumbnail(of: CGSize(width: 64, height: 64)) ?? image).pngData()
    }

    // MARK: What one says

    private func turn(_ key: String) async -> WristAnswer {
        if let bot = bot(key) { return await turn(of: bot, key) }
        guard let row = store.row(key) else { return .no("It isn't listed on a linked Mac any more.") }
        let cannot = store.cannotReach(row).map { "\($0)." }
        if let sent = told[key], row.lastPromptAt == sent.before, Date.now.timeIntervalSince(sent.at) < 60, row.status != .needs {
            return .turn(WristTurn(row: Self.working(row), says: ["It has your message."], cannot: cannot))
        }
        guard row.status != .working else {
            read[key] = nil
            return .turn(WristTurn(row: Self.row(row), says: [spokenHeadline(headline: row.headline)].filter { !$0.isEmpty }, cannot: cannot))
        }
        let (now, turn, pending, last, stale) = await store.spoken(row)
        if now.status == .working { return .turn(WristTurn(row: Self.row(now), says: [spokenHeadline(headline: now.headline)].filter { !$0.isEmpty }, cannot: cannot)) }
        if stale == nil { read[key] = (now, pending, last) }
        let asks = turn.wants == .answers ? pending?.questions ?? [] : []
        return .turn(WristTurn(
            row: Self.row(now),
            says: Self.short(turn.pieces),
            asks: asks.map { q in WristQuestion(question: q.question, choices: q.options.map { .init(label: $0.label, about: $0.description) }, many: q.multiSelect, onlyChoices: q.onlyChoices) },
            look: turn.wants == .look,
            mark: last,
            cannot: cannot ?? (stale == nil ? nil : "Its Mac didn't say what it said last.")
        ))
    }

    private static func working(_ row: SessionRow) -> WristRow {
        var row = Self.row(row)
        (row.state, row.since) = (.working, .now)
        return row
    }

    /// A message to the Watch holds 64 KB, and a wrist far less.
    private static func short(_ pieces: [String]) -> [String] {
        var left = 6000
        let fit = pieces.prefix { left -= $0.count; return left > 0 }
        return fit.count < pieces.count ? Array(fit) + ["There's more on your iPhone."] : Array(fit)
    }

    private func turn(of bot: BotRow, _ key: String) async -> WristAnswer {
        guard let talk = store.botTalk(bot.key) else { return .no("Its Mac doesn't share its bots.") }
        do { try await Task.detached { try talk.read() }.value } catch { return .no(words(error)) }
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
        return .turn(WristTurn(row: row, says: Self.short(said), look: !bot.asks.isEmpty, cannot: cannot))
    }

    private func bot(_ key: String) -> BotRow? {
        guard key.hasPrefix(Self.bot) else { return nil }
        let own = String(key.dropFirst(Self.bot.count))
        return store.botList(project: "").bots.first { $0.key == own }
    }

    // MARK: What you say

    private func reply(_ key: String, _ text: String, _ mark: String?) async -> WristWent {
        if let bot = bot(key) {
            guard let talk = store.botTalk(bot.key) else { return .not("Its Mac doesn't share its bots.") }
            do { _ = try await Task.detached { try talk.send(text: text) }.value } catch { return .not(words(error)) }
            return .sent(key: key)
        }
        guard let row = store.row(key) else { return .not("It isn't listed on a linked Mac any more.") }
        let before = row.lastPromptAt
        let (went, id): (Store.Went, String?)
        if row.status == .working {
            if let why = store.cannotReach(row) { return .not("\(why).") }
            (went, id) = await store.tell(row, text)
        } else {
            // Not read there, or this app was started again since: as it is now, where that's what
            // was read.
            if read[key] == nil || read[key]?.last != mark {
                let (now, _, pending, last, stale) = await store.spoken(row)
                if stale != nil { return .not("Its Mac didn't say where it stands, so that hasn't gone.") }
                if let mark, mark != last { return .not("It has moved on since you read it, so that hasn't gone. Look again first.") }
                read[key] = (now, pending, last)
            }
            guard let was = read[key] else { return .not("It has moved on since you read it, so that hasn't gone. Look again first.") }
            (went, id) = await store.reply(was.row, text, after: was.last)
        }
        switch went {
        case .sent, .going:
            told[key] = (before, .now)
            read[key] = nil
        case .unsure, .not: break
        }
        return Self.went(went, id, key: key)
    }

    private func answer(_ key: String, _ mark: String?, _ picks: [[String]]) async -> WristWent {
        guard let was = read[key], let pending = was.pending, was.last == mark, picks.count == pending.questions.count else { return .not("It's asking something else now. Look again first.") }
        do {
            try await store.answer(was.row, pending, zip(pending.questions, picks).map { QuestionAnswer(question: $0.question, multiSelect: $0.multiSelect, picks: $1) })
            read[key] = nil
            return .sent(key: key)
        } catch {
            return .not(words(error))
        }
    }

    private static func went(_ went: Store.Went, _ id: String?, key: String?) -> WristWent {
        switch went {
        case .sent: .sent(key: key)
        case .going: id.map { .going(id: $0) } ?? .sent(key: key)
        case .unsure(let why), .not(let why): .not(why)
        }
    }

    // MARK: A new session

    /// Where one starts with no picking: the Mac you last started on, or another that's here while
    /// that one isn't, in the project the list shows.
    private func startsAt() async -> (device: DeviceRow, account: StartAccount, place: StartPlace, worktree: Worktree, words: String)? {
        let last = store.lastStart
        let here = store.devices.filter { $0.online && $0.remoteControl }
        guard let device = here.first(where: { $0.key == last.device }) ?? here.first else { return nil }
        let choices = if let known = store.choices[device.key] { known } else { try? await store.startChoices(device.key) }
        guard let account = choices?.account(last: last), let place = account.place(last: last), let worktree = store.startWorktree(device.key, project: last.project, isolatesIn: place.isolatesIn) else { return nil }
        let at = here.count > 1 ? " on \(device.name)" : ""
        return (device, account, place, worktree, "\(worktree.chat ? "General chat" : worktree.repo) · \(account.name)\(at)")
    }

    private func start(_ text: String) async -> WristWent {
        guard let (device, account, place, worktree, _) = await startsAt() else { return .not("No Mac here can start one: it needs remote control on, in Codealong's Settings › Devices.") }
        do {
            let started = try await store.startSession(device: device.key, worktree: worktree.id, account: account.name, place: place.id, prompt: plainMessage(said: text, shared: "", images: []), model: nil, effort: nil, newWorktree: false)
            return .sent(key: started.key)
        } catch {
            return .not(words(error))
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
