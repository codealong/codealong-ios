import SwiftUI

/// The lines to draw beside one helper. Looking back from the last visible row tells us
/// which branches continue below each one, including when finished helpers are folded.
struct HelperBranch: Identifiable {
    let line: HelperLine
    let continuing: Set<Int>
    var id: String { line.row.key }

    static func branches(_ lines: [HelperLine], expanded: Bool) -> [Self] {
        var below = Set<Int>()
        var result = [Self]()
        for line in lines.reversed() where expanded || !line.folded {
            let depth = Int(line.depth)
            below = below.filter { $0 <= depth }
            result.append(Self(line: line, continuing: below))
            below.insert(depth)
        }
        return result.reversed()
    }

    // Keep the title readable even when a helper has started several generations of helpers.
    var inset: CGFloat { 20 + 22 * CGFloat(min(line.depth, 3)) }

    func thread() -> some View {
        Canvas { context, size in
            var path = Path()
            for level in continuing where level <= 3 {
                let x = 25 + CGFloat(level - 1) * 22
                path.move(to: CGPoint(x: x, y: 0))
                path.addLine(to: CGPoint(x: x, y: size.height))
            }
            let x = inset - 17
            let y = line.row.section == .needsYou && line.row.listDetail?.isEmpty == false ? 22 : size.height / 2
            path.move(to: CGPoint(x: x, y: 0))
            path.addLine(to: CGPoint(x: x, y: y - 8))
            path.addQuadCurve(to: CGPoint(x: x + 8, y: y), control: CGPoint(x: x, y: y))
            path.addLine(to: CGPoint(x: x + 12, y: y))
            context.stroke(path, with: .color(.primary.opacity(0.25)), lineWidth: 1)
        }
        .flipsForRightToLeftLayoutDirection(true)
        .accessibilityHidden(true)
    }
}

/// A session in the list, as the Mac's panel lists one: its state, its title with the words that
/// matched, what it's doing or asking (or the line of what was said that matched), and where it
/// is, with how long its state has lasted (or, at work, how long it has worked on what you last
/// asked, which its line of what it's doing leaves out then). Compact, in the list by project under its worktree, it
/// is its state, title and time on one line, as Codex's phone app lists a folder's chats. Its
/// worktree's PR, where it has one, ends the line that says where it is (`PrBadge`).
struct QuickSessionRow: View {
    let row: SessionRow
    var said: SaidHit?
    var words: [String] = []
    let showDevice: Bool
    var showProject = true
    var compact = false
    var helper: HelperLine?
    /// The PRs it's on, as the PRs listed have them, the first shown and the rest counted; none on
    /// a PR's own page, nor a helper's under its session, whose row has them. Under its worktree's
    /// heading, only the ones that isn't on (`SessionRow.prsInWorktree`).
    var prs: [PrRow] = []

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            if helper?.folded == true {
                Image(systemName: "checkmark.circle")
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: 10)
                    .accessibilityLabel("Finished")
            } else {
                StatusMark(mark: row.mark)
            }
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    if let emblem = row.emblem {
                        EmblemView(emblem: emblem, mac: row.device, size: 18)
                            .onCapitals(of: .body)
                            .padding(.trailing, -2)
                    }
                    Text(Marked.text(row.title, words: words))
                        .font((helper != nil ? Font.callout : .body).weight(wantsYou ? .semibold : .regular))
                        .foregroundStyle(helper?.folded == true ? .secondary : .primary)
                        .lineLimit(1)
                    // One listed under another that says so is in it with that one.
                    if row.incognito && helper?.withIt != true {
                        Image(systemName: Incognito.symbol)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .accessibilityLabel("Incognito")
                    }
                    Spacer(minLength: 0)
                    // A compact row has no line for its chips: its PR is beside its time, and its
                    // title gives way to it.
                    if compact && helper == nil { PrBadges(prs: prs) }
                    if compact {
                        ForEach(row.ahead, id: \.kind) { ahead in
                            Image(systemName: ahead.symbol)
                                .font(.caption.weight(.bold))
                                .foregroundStyle(ahead.tint)
                                .accessibilityLabel(ahead.kind == .move ? "Moved to the top" : ahead.label)
                        }
                    }
                    TimelineView(.periodic(from: .now, by: 30)) { context in
                        if let until = row.snoozedUntil, row.snoozedForRoom {
                            // Until its account has room, its time is only the latest: it says so
                            // in place of the time, as the Mac's Room chip does.
                            Label("Room", systemImage: "moon.zzz")
                                .accessibilityLabel("Snoozed until its account has room, back by \(Snooze.words(Date(ms: until), now: context.date)) at the latest")
                        } else if let until = row.snoozedUntil {
                            Label(Clock.until(until, now: context.date), systemImage: "moon.zzz")
                                .accessibilityLabel(row.snoozedWake.map { "Snoozed until \(Snooze.ends(Date(ms: until), wake: $0, now: context.date)), back in \(Clock.until(until, now: context.date)) at the latest" } ?? "Snoozed, back in \(Clock.until(until, now: context.date))")
                        } else if row.archived && (row.mark == .archived || row.mark == .done) {
                            // Its mark is the box (or the check) already.
                            Text(Clock.ago(row.since, now: context.date))
                                .accessibilityLabel("\(row.mark.words), \(Clock.ago(row.since, now: context.date))")
                        } else if row.archived {
                            // Listed only because searches and PRs list archived sessions too; one
                            // at work or waiting on you has that for its mark.
                            Label(Clock.ago(row.since, now: context.date), systemImage: "archivebox")
                                .accessibilityLabel("Archived, \(Clock.ago(row.since, now: context.date))")
                        } else if row.atWork {
                            // How long it has worked, which its line under the title leaves out;
                            // its turn over, how long it has waited on its helpers.
                            Text(Clock.elapsed(row.since, now: context.date))
                                .accessibilityLabel("\(row.waitsOnHelpers ? "Waiting on its helpers" : "Working") for \(Clock.elapsed(row.since, now: context.date))")
                        } else {
                            Text(Clock.ago(row.since, now: context.date))
                        }
                    }
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                }
                if !compact || (helper != nil && row.section == .needsYou) {
                    if let said {
                        Text("\(said.you ? "You: " : "")\(Marked.text(said.snippet, words: words))")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    } else if let detail = row.listDetail, !detail.isEmpty {
                        TimelineView(.periodic(from: .now, by: 30)) { context in
                            Text(Clock.text(detail, now: context.date))
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                                .lineLimit(2)
                        }
                    }
                }
                if !compact {
                    if row.labels.isEmpty {
                        whereLine(labels: false)
                    } else {
                        // Its labels beside where it is while they fit, as on the Mac; else on a
                        // line of their own, which ends where the row does, so where it is still shows.
                        ViewThatFits(in: .horizontal) {
                            whereLine(labels: true)
                            VStack(alignment: .leading, spacing: 3) {
                                whereLine(labels: false)
                                labelsText(row.labels)
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .accessibilityLabel(labelsSaid(row.labels))
                            }
                        }
                    }
                }
            }
        }
        .padding(.vertical, helper != nil ? 10 : compact ? 6 : 3)
        .opacity(row.deviceOnline ? 1 : 0.55)
        .accessibilityElement(children: .combine)
    }

    /// Its marks (Moved to, Started by, what it's ahead for, Flagged, On the side, Finished, Seen by agent, back and forth
    /// with another), its labels with `labels`, and where it is.
    private func whereLine(labels: Bool) -> some View {
        HStack(spacing: 6) {
            // Where it went, first, as the Mac's row has it; its page goes there.
            if let moved = row.movedTo {
                Chip(words: moved.words, symbol: "arrow.up.right", tint: .secondary)
            }
            // A full session of yours a bot started, listed on its own as any of yours is, says
            // which bot, as the Mac's row does: else it reads as one you started.
            if let by = row.startedBy {
                StartedByChip(by: by, mac: row.device)
            }
            // Another app runs it, so it's answered there, as the Mac's row says it.
            if let app = row.hostApp {
                Chip(words: app, symbol: "macwindow", tint: .secondary)
                    .accessibilityLabel("Runs in \(app)")
            }
            // What it's ahead of the rest for: Top, Paged you, Urgent, Loud.
            ForEach(row.ahead, id: \.kind) { ahead in
                Chip(words: ahead.label, symbol: ahead.symbol, tint: ahead.tint, ringed: ahead.kind == .paged)
                    .accessibilityLabel(ahead.says)
            }
            // Its provider's safety filter ended a turn of it, or blocked replies it went on from, as
            // the Mac's chips say it; its page says whose and what that comes to.
            if row.blocked != nil || row.flagged != nil {
                Chip(words: "Flagged", symbol: "flag.fill", tint: .red)
            } else if let blocked = row.blockedReplies {
                Chip(words: blocked.label, symbol: "shield", tint: .secondary)
                    .accessibilityLabel(blocked.says)
            }
            if row.aside {
                Chip(words: "On the side", symbol: "bubble.left.and.bubble.right", tint: .blue)
            }
            if let finished = row.finished {
                Chip(words: finished.label, symbol: finished.sure ? "checkmark.seal.fill" : "checkmark.seal", tint: finished.sure ? .green : .secondary)
            }
            // Its bot is paused, on the row of its session now, as the Mac's chip says it.
            if let paused = row.bot?.paused {
                Chip(words: "Paused", symbol: "pause.fill", tint: .secondary)
                    .accessibilityLabel(paused)
            }
            if row.agentSeen != nil {
                Chip(words: "Seen by agent", symbol: "eye", tint: .secondary)
            }
            // Marked done once its turn finishes, or why it wasn't after all, as the Mac's chip
            // says it; the rest is its tooltip there, its spoken label here and its page's line.
            if let after = row.doneAfter {
                Chip(words: after.chip, symbol: after.symbol, tint: after.tint)
                    .accessibilityLabel(after.says)
            }
            // Done, how long what was made for it is kept, or Kept past its days, as the Mac's
            // DoneChip says; what that means is its tooltip there, its spoken label here.
            if let kept = row.kept {
                DoneKeptChipView(kept: kept)
            }
            // Going back and forth with another session, as the Mac's ↔ chip warns.
            if let chatter = row.chatter {
                Chip(words: "\(chatter.count)", symbol: "arrow.left.arrow.right", tint: .orange)
                    .accessibilityLabel(chatter.says)
            }
            if labels {
                ForEach(row.labels, id: \.id) { SessionLabelChip(label: $0) }
            }
            Text(place)
                .font(.footnote.monospaced())
                .foregroundStyle(.tertiary)
                .lineLimit(1)
            // After where it is, which gives way to it: the worktree's name is cut short first.
            PrBadges(prs: prs)
        }
    }

    private var wantsYou: Bool {
        row.section == .needsYou || row.section == .yourTurn
    }

    /// Where it is, as the Mac's row says it: the account and the worktree (its repo, unless it's
    /// one reused for one piece of work after another, `place`), and the Mac and project when
    /// those aren't plain. Then the headless runs its commands started while one is at work or
    /// waits on you, which the list counts here rather than listing, as the Mac's row does on a
    /// chip; or, for a headless run listed as a session of its own (no session on a linked Mac
    /// ran it), that it is one.
    private var place: String {
        var parts: [String] = []
        if showDevice { parts.append(Names.short(row.deviceName)) }
        parts.append(row.account)
        // An orchestrator's session keeps watch from a chat of its own, so it says what it keeps
        // watch over where another's says its project and worktree.
        if let o = row.orchestrator {
            parts.append(o.words)
        } else {
            parts.append(showProject ? row.placeAcross : row.place)
        }
        if let runs = row.runs { parts.append(runs) }
        if row.headless { parts.append("headless") }
        return parts.joined(separator: " · ")
    }
}

/// A Done session's chip (the core's `DoneKeptChip`): how long what was made for it is kept, or
/// Kept. Its Mac's feed doesn't change as that time comes, so the rows are read again then, to
/// say Kept or have it Archived as the core finds it.
private struct DoneKeptChipView: View {
    let kept: DoneKeptChip
    @Environment(Store.self) private var store

    var body: some View {
        TimelineView(.periodic(from: .now, by: 60)) { context in
            Chip(words: kept.until.map { Clock.untilShort($0, now: context.date) } ?? "Kept", symbol: "hourglass", tint: .secondary)
                .accessibilityLabel(String(Clock.text(kept.says, now: context.date).characters))
        }
        .task(id: kept.until) {
            guard let until = kept.until else { return }
            let wait = Double(until) / 1000 - Date.now.timeIntervalSince1970
            if wait > 0 { try? await Task.sleep(for: .seconds(wait + 1)) }
            if !Task.isCancelled { store.refresh() }
        }
    }
}

/// A word on a row that says something of it, as the Mac's chips do: Moved to, Top, On the side,
/// Finished, Seen by agent (and the labels you put on it, `SessionLabelChip`). Its page says who
/// and why, which a Mac's tooltip does there.
private struct Chip: View {
    let words: String
    let symbol: String
    let tint: Color
    /// Louder than any other, a ring goes round it.
    var ringed = false

    var body: some View {
        // A label's icon keeps a width of its own, which leaves a gap wider than the word here.
        HStack(spacing: 2) {
            Image(systemName: symbol).accessibilityHidden(true)
            Text(words)
        }
        .font(.caption2.weight(.medium))
        .foregroundStyle(tint)
        .lineLimit(1)
        .fixedSize()
        .padding(.horizontal, ringed ? 5 : 0)
        .padding(.vertical, ringed ? 1 : 0)
        .background { if ringed { Capsule().strokeBorder(tint, lineWidth: 1) } }
    }
}

extension Raised {
    var symbol: String {
        switch kind {
        case .move: "arrow.up"
        case .paged: "bell.and.waves.left.and.right.fill"
        case .urgent: "light.beacon.max.fill"
        case .loud: "speaker.wave.2.fill"
        }
    }

    /// A move and Loud are quiet, as on the Mac (RaisedChips.css): the other two are why you'd look now.
    var tint: Color { kind == .move || kind == .loud ? .secondary : .orange }
}

/// "Started by" and the bot's face, or its name where it has none (or its picture can't be had),
/// as the Mac's row's chip (LaneRow.tsx `StartedByChip`). Short, so the row keeps room for where
/// it is: a long name is cut short as that is, rather than pushing it off the row. Its page's menu
/// opens the bot.
private struct StartedByChip: View {
    let by: StartedBy
    /// The Mac the bot is on, which keeps its picture.
    let mac: String

    var body: some View {
        HStack(spacing: 3) {
            Text("Started by").fixedSize()
            if let face = by.face {
                EmblemView(emblem: face, mac: mac, size: 12, fallback: by.name)
            } else {
                Text(by.name)
            }
        }
        .font(.caption2.weight(.medium))
        .foregroundStyle(.secondary)
        .lineLimit(1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(by.words)
    }
}

/// A todo that's due, in Queue: what it is, its project and when it's due.
struct QuickDueRow: View {
    let todo: DueRow
    @Environment(Store.self) private var store

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "calendar")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(.pink)
                .frame(width: 16)
            VStack(alignment: .leading, spacing: 3) {
                Text(todo.title.isEmpty ? "Untitled" : todo.title)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                if !meta.isEmpty {
                    Text(meta)
                        .font(.footnote.monospaced())
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }
                Text(Self.due(todo.due))
                    .font(.subheadline)
                    .foregroundStyle(.pink)
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 3)
        .accessibilityElement(children: .combine)
        .accessibilityHint("Opens it")
    }

    private var meta: String {
        [todo.project == "Elsewhere" ? nil : todo.project, store.devices.count > 1 ? Names.short(todo.deviceName) : nil].compactMap(\.self).joined(separator: " · ")
    }

    /// When, by the day it says, wherever its Mac and this phone are: "Due today", "Due 3 days ago".
    static func due(_ day: String?) -> String {
        let parts = (day ?? "").split(separator: "-").compactMap { Int($0) }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        guard parts.count == 3, let date = calendar.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2])) else { return "Due" }
        let days = calendar.dateComponents([.day], from: date, to: calendar.startOfDay(for: .now)).day ?? 0
        return switch days {
        case 0: "Due today"
        case 1: "Due yesterday"
        case -1: "Due tomorrow"
        case 2...: "Due \(days) days ago"
        default: "Due in \(-days) days"
        }
    }
}

/// A PR in the list: its number and title, who it waits on, and where it stands, its checks or
/// its review, with how much it changes.
struct QuickPrRow: View {
    let pr: PrRow
    var words: [String] = []

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(color)
                .frame(width: 16)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text("\(Text(verbatim: "#\(pr.number)").foregroundStyle(.secondary)) \(Marked.text(pr.title, words: words))")
                        .font(.body.weight(pr.waits ? .semibold : .regular))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    TimelineView(.periodic(from: .now, by: 30)) { context in
                        Text(Clock.ago((pr.waits ? pr.requestedAt : nil) ?? pr.updatedAt, now: context.date))
                    }
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                }
                // Its labels after its repo, as many as fit, as the Mac's row has them after its title.
                HStack(spacing: 8) {
                    Text(meta)
                        .font(.footnote.monospaced())
                        .foregroundStyle(.tertiary)
                        .layoutPriority(1)
                    if !pr.labels.isEmpty {
                        PrLabels(labels: pr.labels, compact: true)
                    }
                    // Its face alone, as at the end of the Mac's row: its page says why it's there.
                    if let bot = pr.bot {
                        Spacer(minLength: 0)
                        BotFace(bot: bot, size: 20)
                            .padding(.vertical, -2)
                            .layoutPriority(2)
                            .accessibilityElement()
                            .accessibilityLabel("With \(bot.name)")
                    }
                }
                .lineLimit(1)
                HStack(spacing: 5) {
                    if let s = standing.symbol {
                        Image(systemName: s).font(.caption.weight(.bold))
                    }
                    Text(standing.words)
                    Spacer(minLength: 4)
                    if pr.additions + pr.deletions > 0 {
                        Text("+\(pr.additions) −\(pr.deletions)")
                            .font(.footnote.monospaced())
                            .foregroundStyle(Color.secondary)
                    }
                }
                .font(.subheadline)
                .foregroundStyle(standing.color)
                .lineLimit(1)
            }
        }
        .padding(.vertical, 3)
        .accessibilityElement(children: .combine)
        .accessibilityHint(pr.slug.isEmpty ? "Opens it on GitHub" : "Opens it")
    }

    /// Its repo, which tells two repos' numbers apart, and who it's by or who asked for your
    /// review.
    private var meta: String {
        var parts = [pr.repo]
        if pr.waits {
            parts.append(pr.requestedBy.map { "\($0) asked you" } ?? "your review is asked for")
        } else if let until = pr.snoozedUntil, pr.reviewRequested {
            parts.append("review back in \(Clock.until(until, now: .now))")
        } else if !pr.mine, let author = pr.author {
            parts.append(author)
        }
        return parts.joined(separator: " · ")
    }

    /// Where it stands, as the core says it (`PrStanding`): GitHub's merge box's lead.
    private var standing: (symbol: String?, words: String, color: Color) {
        (pr.standing.symbol, pr.standing.words, pr.standing.color)
    }

    private var symbol: String { pr.mark.symbol }

    private var color: Color { pr.mark.color }
}

/// The first of the PRs a session is on, and how many more there are, at the end of its row.
struct PrBadges: View {
    let prs: [PrRow]

    var body: some View {
        if let pr = prs.first {
            HStack(spacing: 6) {
                PrBadge(pr: pr)
                if prs.count > 1 {
                    Text(verbatim: "+\(prs.count - 1)")
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                        .fixedSize()
                        .accessibilityLabel(prs.count == 2 ? "and another PR" : "and \(prs.count - 1) more PRs")
                }
            }
        }
    }
}

/// A session's PR at the end of the line that says where it is, as small as it can say it: its
/// icon in its mark's color, its number, and where it stands as a symbol where that says more than
/// the icon (checks passed or failing, approved, your move). Its page says the rest.
struct PrBadge: View {
    let pr: PrRow

    var body: some View {
        HStack(spacing: 3) {
            Image(systemName: pr.mark.symbol)
                .foregroundStyle(pr.mark.color)
            Text(verbatim: "#\(pr.number)")
                .font(.footnote.monospaced())
                .foregroundStyle(.secondary)
            if let symbol = pr.standing.symbol, symbol != pr.mark.symbol {
                Image(systemName: symbol)
                    .foregroundStyle(pr.standing.color)
            }
        }
        .font(.caption2.weight(.semibold))
        .lineLimit(1)
        .fixedSize()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("PR \(pr.number), \(pr.standing.words)")
    }
}

/// A menu's way to the PRs a session is on: the one it has, or a menu of them, each with its title,
/// where the Mac has a chip for each on the session's header.
struct OpenPrs: View {
    let prs: [SessionPr]
    let open: (SessionPr) -> Void

    var body: some View {
        if prs.count == 1, let pr = prs.first {
            Button("Open PR #\(String(pr.number))", systemImage: "arrow.triangle.pull") { open(pr) }
        } else if !prs.isEmpty {
            Menu("Open a PR", systemImage: "arrow.triangle.pull") {
                ForEach(prs, id: \.key) { pr in
                    Button { open(pr) } label: {
                        // Verbatim: a localized number would be written #1,244.
                        Text(verbatim: "#\(pr.number) \(pr.title)")
                    }
                }
            }
        }
    }
}

extension PrStanding {
    /// What's drawn beside its words, where anything is.
    var symbol: String? {
        switch kind {
        case .merged: "arrow.triangle.merge"
        case .closed: "xmark.circle"
        // It waits for your words, or a bot has it to put to you.
        case .asked(let yours): yours ? "questionmark.bubble" : "ellipsis.bubble"
        case .failing: "xmark"
        case .agentApproves: "checkmark.seal"
        case .agentReviewing: "hourglass"
        case .turn(let turn, _): TurnLabel.symbol(kind: turn)
        case .changes: "exclamationmark.bubble"
        case .conflicts: "exclamationmark.triangle"
        case .checksRunning: "clock"
        // Approved only before its latest commits: GitHub still counts it, so it says so in amber.
        case .staleApproval: "clock.badge.exclamationmark"
        case .approved, .checksPassed: "checkmark"
        case .draft, .open: nil
        }
    }

    var color: Color {
        switch kind {
        case .merged: .purple
        case .failing: .red
        case .agentApproves, .approved, .checksPassed: .prPassed
        case .turn(_, let yours), .asked(let yours): yours ? .orange : .secondary
        case .changes, .conflicts, .staleApproval: .orange
        case .closed, .agentReviewing, .draft, .checksRunning, .open: .secondary
        }
    }
}

extension PrMark {
    var symbol: String {
        switch self {
        case .merged: "arrow.triangle.merge"
        case .closed: "xmark.circle"
        case .open, .draft, .waits, .failing: "arrow.triangle.pull"
        }
    }

    var color: Color {
        switch self {
        case .merged: .purple
        case .closed, .draft: .secondary
        case .waits: .orange
        case .failing: .red
        case .open: .green
        }
    }
}

extension Color {
    /// A PR's green: dark enough to read as words on white, and the system's own on black.
    static let prPassed = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? .systemGreen : UIColor(red: 0.12, green: 0.55, blue: 0.23, alpha: 1) })
}

/// A Mac's suggestion for what's typed: what it would do, where, why, and how likely, as it's
/// listed over the start box, short so that three fit over the keyboard: where leads the line
/// under the title, so two sessions of a title are told apart before a tap sends to one.
struct SuggestionRow: View {
    let suggestion: Suggestion
    let composer: Composer
    let showDevice: Bool
    /// It's under Or send it to, so a session or bot it goes to is just named, as the Mac's is.
    var named = false
    /// A bot says how it's named in a prompt, where one's looked for, rather than what it answers on.
    var handle = false

    var body: some View {
        let said = describe
        HStack(alignment: .top, spacing: 12) {
            if let bot = suggestion.bot, let face = bot.face {
                EmblemView(emblem: face, mac: bot.device, size: 28)
            } else {
                Image(systemName: said.symbol)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Color(.systemBackground))
                    .frame(width: 28, height: 28)
                    .background(Color(.label), in: .circle)
            }
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(said.title)
                        .font(.body.weight(.medium))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    // Nobody weighed one you look for yourself (`Core.sendTargets`).
                    if suggestion.p > 0 {
                        Text("\(Int((suggestion.p * 100).rounded()))%")
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(sureColor)
                    }
                }
                Group {
                    if said.place.isEmpty {
                        Text(said.why)
                    } else {
                        Text("\(Text(said.place).monospaced().foregroundStyle(Color(.tertiaryLabel)))  \(said.why)")
                    }
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
                .lineLimit(2)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var sureColor: Color {
        switch suggestion.sureness {
        case .sure: .primary
        case .likely: .secondary
        case .unsure: Color.secondary.opacity(0.6)
        }
    }

    /// What the row says, as the Mac's panel words it.
    private var describe: (symbol: String, title: String, why: String, place: String) {
        if let x = suggestion.session {
            let place = [showDevice ? Names.short(x.deviceName) : nil, x.account, x.worktree].compactMap { $0 }.joined(separator: " · ")
            // How old it is leads, so an old session isn't mistaken for the one you started this morning.
            let age = x.startedAt.map { "Started \(Clock.ago($0, now: .now)) ago. " } ?? ""
            if suggestion.kind == .open {
                return x.atAPrompt
                    ? ("arrow.up.forward", "Answer “\(x.title)”", "\(age)It’s waiting on you, so it opens and you answer there.", place)
                    : ("arrow.up.forward", "Open “\(x.title)”", age + (x.detail.map { String(Clock.text($0, now: .now).characters) } ?? ""), place)
            }
            return ("paperplane", named ? x.title : "Send to “\(x.title)”", age + x.sendWhy, place)
        }
        if let bot = suggestion.bot {
            let place = [showDevice ? Names.short(bot.deviceName) : nil, handle ? "bot:\(bot.slug)" : suggestion.runsOn].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
            return ("cpu", named ? bot.name : "Hand to \(bot.name)", suggestion.botWhy, place)
        }
        guard let w = suggestion.worktree else { return ("plus", "Start a new session", "", "") }
        if w.chat {
            return ("plus", "Start a general chat", composer.happens(in: w, newWorktree: false), "General chat")
        }
        let tree = composer.takesNewWorktree && suggestion.newWorktree
        let title = tree ? "Start in a new worktree of \(w.repo)" : "Start in \(w.main ? "\(w.name) (main)" : w.name)"
        let place = [w.project, w.repo].joined(separator: " · ")
        return ("plus", title, composer.happens(in: w, newWorktree: tree), place)
    }
}

/// A session's state as a small mark, as the core reads it (`Mark`, the Mac's SessionGlyph): an
/// orange dot when it needs you or is stuck, red on an error, blue (breathing) while it works, the
/// accent color when it's your turn, and nothing when it's idle. One working only in that it
/// waits, on what its turn left running (a CI watch, a build, its agents) or, set aside, on its
/// side conversation, is a still clock; one hearing a meeting is a recording light; an archived
/// one is a box.
struct StatusMark: View {
    let mark: Mark

    /// A turn's own state where there's no session's row to read it from (a side conversation's
    /// turn, what a session waits on).
    init(status: Status, stalled: Bool, waiting: Bool = false) {
        mark = switch status {
        case _ where stalled: .stuck
        case .working where waiting: .waiting
        case .needs: .needs
        case .error: .error
        case .working: .working
        case .unread: .unread
        case .idle, .stopped: .quiet
        }
    }

    init(mark: Mark) {
        self.mark = mark
    }

    var body: some View {
        switch mark {
        case .waiting:
            Image(systemName: "clock")
                .font(.system(size: 10, weight: .semibold))
                .foregroundStyle(.blue)
                .frame(width: 10)
                .accessibilityLabel("Waiting")
        case .hearing:
            // A recording light in a ring, beating as the Mac's does.
            Image(systemName: "record.circle")
                .font(.system(size: 10, weight: .semibold))
                .foregroundStyle(.red)
                .symbolEffect(.pulse, options: .repeating)
                .frame(width: 10)
                .accessibilityLabel("Listening")
        case .archived:
            Image(systemName: "archivebox")
                .font(.system(size: 9, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: 10)
                .accessibilityLabel("Archived")
        case .done:
            // Done rather than Archived: a check for the box, as the Mac's rows in Done & Archived.
            Image(systemName: "checkmark.circle")
                .font(.system(size: 9, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: 10)
                .accessibilityLabel("Done")
        default:
            Image(systemName: "circle.fill")
                .font(.system(size: 9))
                .foregroundStyle(mark.color)
                .symbolEffect(.pulse, options: .repeating, isActive: mark == .working)
                .frame(width: 10)
                .accessibilityLabel(mark.words)
        }
    }
}

extension Mark {
    var color: Color {
        switch self {
        case .needs, .stuck: .orange
        case .error: .red
        case .working, .waiting: .blue
        case .unread: .accentColor
        case .hearing: .red
        case .archived, .done, .quiet: .clear
        }
    }

    var words: String {
        switch self {
        case .needs: "Needs you"
        case .stuck: "Stuck"
        case .error: "Error"
        case .working: "Working"
        case .waiting: "Waiting"
        case .unread: "Your turn"
        case .hearing: "Listening"
        case .archived: "Archived"
        case .done: "Done"
        case .quiet: "Idle"
        }
    }
}
