import SwiftUI

/// What the Mac has in a session's header (SessionHeader.tsx), pulled down from its title here: what
/// it came of, its whole title, where it stands and works, the sessions that came of it, its PRs, a
/// chip for each of what else it has to open or say, and under Details its account, folder, ID and
/// times.
struct SessionDetailsView: View {
    let row: SessionRow
    /// The files it showed you, in words; nil with none.
    let files: String?
    /// The open todos it's on, once its Mac has said.
    let todos: [TodoRow]
    let act: (Act) -> Void

    /// What a tap in it asks of the page.
    enum Act {
        /// Another page over this one, by its key.
        case follow(String)
        case pr(SessionPr)
        case files, background
        case todo(TodoRow)
        case web(URL)
    }

    @Environment(Store.self) private var store
    @State private var allPrs = false
    @State private var allPages = false
    @State private var allTabs = false
    /// How many of the finished sessions that came of it show.
    @State private var finished = 0
    @State private var facts = false
    @ScaledMetric(relativeTo: .footnote) private var nameWidth: CGFloat = 88
    /// As many of a kind as the Mac shows before its "+N" (SessionHeader.tsx `CHIPS_SHOWN`).
    private let few = 3
    /// More finished sessions a tap: one that has gone for weeks has hundreds.
    private let page = 20

    var body: some View {
        let details = store.details(row)
        VStack(alignment: .leading, spacing: 12) {
            head(details)
            came(details.came)
            prs
            chips(details.pages)
            under(details.facts)
        }
    }

    private func head(_ details: SessionDetails) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if let by = row.startedBy {
                from(by.words) { act(.follow(BotView.prefix + by.bot)) }
            } else if let origin = row.origin {
                from(origin.words, open: origin.title == nil ? nil : { act(.follow(origin.key)) })
            }
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                if let emblem = row.emblem {
                    EmblemView(emblem: emblem, mac: row.device, size: 22).onCapitals(of: .title2)
                }
                Text(row.title)
                    .font(.title2.weight(.bold))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
            }
            TimelineView(.periodic(from: .now, by: 30)) { context in
                VStack(alignment: .leading, spacing: 2) {
                    if let o = row.orchestrator {
                        Text(Clock.text(o.header, now: context.date))
                    } else if let bot = row.bot {
                        Text("\(bot.handle), \(bot.session)")
                    }
                    Text("\(Text(Clock.text(details.stands, now: context.date))) · \(Names.short(row.deviceName)) · \(row.project)")
                    place
                }
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
    }

    private func from(_ words: String, open: (() -> Void)?) -> some View {
        Button { open?() } label: {
            Label(words, systemImage: "arrow.turn.left.up")
                .labelIconToTitleSpacing(5)
                .font(.footnote)
                .foregroundStyle(open == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(Color.accentColor))
                .multilineTextAlignment(.leading)
        }
        .buttonStyle(.plain)
        .disabled(open == nil)
    }

    /// Its worktree, its branch there and the account it runs on.
    private var place: some View {
        let branch = row.branch.map { Text(" · \(Image(systemName: "arrow.triangle.branch")) \(Text(verbatim: $0))") } ?? Text(verbatim: "")
        return Text("\(Text(verbatim: row.worktree))\(branch) · \(Text(verbatim: row.account))")
            .accessibilityLabel([row.worktree, row.branch.map { "branch \($0)" }, row.account].compactMap { $0 }.joined(separator: ", "))
    }

    /// The sessions that came of it, the finished ones folded.
    @ViewBuilder
    private func came(_ lines: [HelperLine]) -> some View {
        let over = lines.filter(\.folded).count
        let shown = lines.prefix(lines.count - over + min(finished, over))
        if !lines.isEmpty {
            DetailCard {
                ForEach(Array(shown.enumerated()), id: \.element.row.key) { i, line in
                    if i > 0 { Divider().padding(.leading, 34) }
                    DetailRow { act(.follow(line.row.key)) } label: {
                        QuickSessionRow(row: line.row, showDevice: false, compact: true, helper: line)
                    }
                }
                if finished < over {
                    if !shown.isEmpty { Divider().padding(.leading, 34) }
                    MoreRow(words: finished == 0 ? "Show \(over) finished" : "Show \(min(page, over - finished)) more finished") {
                        withAnimation(.snappy) { finished += page }
                    }
                }
            }
        }
    }

    /// Its PRs: one alone or two in full, else the first and how many more.
    @ViewBuilder
    private var prs: some View {
        let shown = allPrs || row.prs.count <= 2 ? row.prs : Array(row.prs.prefix(1))
        if !row.prs.isEmpty {
            DetailCard {
                ForEach(Array(shown.enumerated()), id: \.element.key) { i, pr in
                    if i > 0 { Divider().padding(.leading, 34) }
                    DetailRow { act(.pr(pr)) } label: { PrLine(pr: pr, listed: store.pr(pr.key)) }
                }
                if shown.count < row.prs.count {
                    Divider().padding(.leading, 34)
                    MoreRow(words: "Show \(row.prs.count - shown.count) more PRs") { withAnimation(.snappy) { allPrs = true } }
                }
            }
        }
    }

    /// What else the Mac has among its header's links, in its order.
    @ViewBuilder
    private func chips(_ pages: [WebPage]) -> some View {
        let tabs = row.browserTabs
        let owners = store.prOwners(row)
        if row.incognito || row.bot?.paused != nil || row.blocked != nil || row.flagged != nil || row.blockedReplies != nil || !row.ahead.isEmpty || !pages.isEmpty || files != nil || !tabs.isEmpty || row.background != nil || row.finished != nil || !row.peers.isEmpty || !owners.isEmpty || !row.labels.isEmpty || !todos.isEmpty {
            FlowLayout(spacing: 7) {
                if row.incognito { DetailChip(words: "Incognito", symbol: Incognito.symbol) }
                if let paused = row.bot?.paused { DetailChip(words: "Paused", symbol: "pause.fill").accessibilityLabel(paused) }
                ForEach(row.ahead, id: \.kind) { DetailChip(words: $0.label, symbol: $0.symbol, tint: $0.tint) }
                if row.blocked != nil || row.flagged != nil {
                    DetailChip(words: "Flagged", symbol: "flag.fill", tint: .red)
                } else if let blocked = row.blockedReplies {
                    DetailChip(words: blocked.label, symbol: "shield")
                }
                ForEach(allPages ? pages : Array(pages.prefix(few)), id: \.url) { page in
                    DetailChip(words: page.title, symbol: "doc.richtext") { open(page.url) }
                }
                if !allPages && pages.count > few { DetailChip(words: "+\(pages.count - few) pages") { withAnimation(.snappy) { allPages = true } } }
                if let files { DetailChip(words: files, symbol: "paperclip") { act(.files) } }
                ForEach(Array((allTabs ? tabs : Array(tabs.prefix(few))).enumerated()), id: \.offset) { _, tab in
                    // One on its Mac itself is only named.
                    DetailChip(words: tab.label, symbol: "globe", act: tab.opens ? { open(tab.url) } : nil)
                }
                if !allTabs && tabs.count > few { DetailChip(words: "+\(tabs.count - few) tabs") { withAnimation(.snappy) { allTabs = true } } }
                if let background = row.background {
                    DetailChip(words: background.words, symbol: "terminal", tint: background.running ? .green : .secondary) { act(.background) }
                }
                if let over = row.finished {
                    DetailChip(words: over.label, symbol: over.sure ? "checkmark.seal.fill" : "checkmark.seal", tint: over.sure ? .green : .secondary)
                }
                ForEach(row.peers, id: \.key) { p in
                    DetailChip(words: p.words, symbol: "arrow.left.arrow.right", act: p.listed ? { act(.follow(p.key)) } : nil)
                }
                ForEach(Array(owners.enumerated()), id: \.offset) { _, owner in
                    DetailChip(words: "\(owner.what)’s owner: “\(owner.title)”", symbol: "person.crop.circle.badge.checkmark") { act(.follow(owner.key)) }
                }
                ForEach(row.labels, id: \.name) { DetailChip(words: $0.name, symbol: "square.fill", tint: LabelTint.of($0.color)) }
                ForEach(todos, id: \.key) { todo in
                    DetailChip(words: todo.title.isEmpty ? "Untitled" : todo.title, symbol: todo.status == .inProgress ? "circle.lefthalf.filled" : "circle") { act(.todo(todo)) }
                }
            }
        }
    }

    private func open(_ url: String) {
        if let url = URL(string: url) { act(.web(url)) }
    }

    /// What's under Details on the Mac, folded until asked for as it is there.
    private func under(_ lines: [Fact]) -> some View {
        DetailCard {
            Button { withAnimation(.snappy) { facts.toggle() } } label: {
                HStack(spacing: 12) {
                    Image(systemName: "info.circle").foregroundStyle(.secondary).frame(width: 10).accessibilityHidden(true)
                    Text("Details")
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.down")
                        .rotationEffect(.degrees(facts ? 180 : 0))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }
                .font(.callout)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityValue(facts ? "Shown" : "Folded")
            if facts {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    VStack(alignment: .leading, spacing: 7) {
                        ForEach(lines, id: \.name) { fact in
                            HStack(alignment: .firstTextBaseline, spacing: 8) {
                                Text(fact.name).foregroundStyle(.secondary).frame(width: nameWidth, alignment: .leading)
                                Group {
                                    if fact.code {
                                        Text(verbatim: fact.value).font(.caption.monospaced())
                                    } else {
                                        Text(Clock.text(fact.value, now: context.date))
                                    }
                                }
                                // Held, it's copied.
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .accessibilityElement(children: .combine)
                        }
                    }
                    .font(.footnote)
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
            }
        }
    }
}

/// A PR a session is on: its icon, number and title, and where it stands while a Mac lists it.
private struct PrLine: View {
    let pr: SessionPr
    let listed: PrRow?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: listed?.mark.symbol ?? "arrow.triangle.pull")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(listed?.mark.color ?? .secondary)
                .frame(width: 12)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                // Verbatim: a localized number would be written #1,244.
                Text("\(Text(verbatim: "#\(pr.number)").foregroundStyle(.secondary)) \(Text(verbatim: listed?.title ?? pr.title))")
                    .font(.callout)
                    .lineLimit(1)
                if let listed {
                    Text(listed.standing.words).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 9)
    }
}

private struct DetailCard<Rows: View>: View {
    @ViewBuilder let rows: Rows
    @Environment(\.cardGround) private var ground

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { rows }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(ground, in: .rect(cornerRadius: 18))
    }
}

private struct DetailRow<Face: View>: View {
    let open: () -> Void
    @ViewBuilder let label: Face

    var body: some View {
        Button(action: open) {
            HStack(spacing: 8) {
                label
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 12)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

private struct MoreRow: View {
    let words: String
    let show: () -> Void

    var body: some View {
        Button(action: show) {
            Text(words)
                .font(.callout)
                .foregroundStyle(Color.accentColor)
                .padding(.leading, 34)
                .padding(.vertical, 10)
                // The whole row takes the tap, as the ones over it do.
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

/// One of what else a session's header has: a button where it opens something, else only said.
private struct DetailChip: View {
    let words: String
    var symbol: String?
    var tint: Color = .secondary
    var act: (() -> Void)?
    @Environment(\.cardGround) private var ground

    var body: some View {
        if let act {
            Button(action: act) { face }.buttonStyle(.plain)
        } else {
            face.accessibilityElement(children: .combine)
        }
    }

    private var face: some View {
        HStack(spacing: 5) {
            if let symbol {
                Image(systemName: symbol).font(.caption).foregroundStyle(tint).accessibilityHidden(true)
            }
            Text(verbatim: words).lineLimit(1)
        }
        .font(.footnote)
        .padding(.horizontal, 11)
        .padding(.vertical, 6)
        .background(ground, in: .capsule)
        .contentShape(.capsule)
    }
}
