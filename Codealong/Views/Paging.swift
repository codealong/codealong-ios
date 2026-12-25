import SwiftUI

/// A session's screen or a PR's page, going along what waits on you: the page follows a swipe
/// across it (`QueueSwipe`, which the page puts on what it scrolls), and the page it goes to comes
/// in beside it, the next from the right and the one you came from from the left, drawn as its
/// own page first draws it (`Glance`). The page decides where a swipe let go goes and what it does
/// on the way (`Swipe.letGo`, `Swipe.slide`).
struct Paged<Page: View>: View {
    let swipe: Swipe
    /// The page's key in the list's path.
    let key: String
    /// Where going on goes, and what you came from: where a swipe goes.
    let next: Onward?
    let back: Waiting?
    /// Going on takes this page out of what waits on you (marked done or archived, say), so the
    /// next page's own next leaves it out; otherwise it comes round again after the rest.
    let leaves: Bool
    /// The page has read what it shows: what's beside it is read after, not to hold that up.
    let ready: Bool
    @ViewBuilder let page: Page
    @Environment(Store.self) private var store

    var body: some View {
        // Side by side in a stack, so the page beside it sits in the same safe area and lines up
        // with it.
        ZStack {
            besides
            page.modifier(FollowsSwipe(swipe: swipe, next: nextKey != nil, back: backKey != nil))
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { swipe.width = $0 }
        // What's beside it, read ahead so it slides in as it is: again as what's next changes (one
        // answered elsewhere, a new one waiting) or moves.
        .task(id: reads) { await read() }
    }

    /// The pages a swipe goes to; once it's sliding, the one it slides to on its side. The other
    /// stays as it was: one going away as the slide began moved the page's own slide onto the one
    /// coming in.
    private var nextKey: String? { swipe.to.flatMap { $0.back ? nil : $0.key } ?? swipe.aimed ?? next?.key }
    private var backKey: String? { swipe.to.flatMap { $0.back ? $0.key : nil } ?? back?.key }

    @ViewBuilder
    private var besides: some View {
        let next = nextKey, back = backKey
        ZStack {
            if let next {
                // One picked under the title can be past others, which come round before this page
                // or after it as they stand, as its own page will have them.
                let from: (key: String, leaves: Bool)? = swipe.aimed == nil ? (key: key, leaves: leaves) : nil
                Glance(key: next, kept: swipe.kept[next], outcome: swipe.to?.key == next ? store.outcome : nil, from: from)
                    .modifier(FollowsSwipe(swipe: swipe, next: true, back: back != nil, at: 1))
            }
            if let back {
                Glance(key: back, kept: swipe.kept[back], outcome: swipe.to?.key == back ? store.outcome : nil)
                    .modifier(FollowsSwipe(swipe: swipe, next: next != nil, back: true, at: -1))
            }
        }
    }

    /// What `read` reads for: what's beside the page, and when the next last moved.
    private var reads: String {
        guard ready else { return "" }
        return "\(next?.waiting.map { "\($0.key)@\($0.stamp)" } ?? "")|\(back?.key ?? "")"
    }

    /// Reads what's beside the page: the next from its Mac first when it hasn't been lately, so it
    /// slides in as it is. A session's conversation is kept here; a PR's page in the store.
    private func read() async {
        guard ready else { return }
        var kept: [String: Kept] = [:]
        for (waiting, fresh) in [(back, false), (next?.waiting, true)] {
            switch waiting {
            case .session(let row): kept[row.key] = await store.kept(row.key, read: fresh)
            case .pr(let pr): if fresh { await store.readAhead(pr) }
            case nil: break
            }
        }
        // Not while it slides, or is about to: the one sliding in stays as it was drawn.
        guard swipe.to == nil, swipe.aimed == nil, !Task.isCancelled else { return }
        swipe.kept = kept
    }
}

/// What waits on you beside the page shown, as a swipe brings it in: a session or a PR, drawn as
/// its own page first draws it, so the page takes its place without a change.
struct Glance: View {
    let key: String
    /// What the phone keeps of a session's conversation.
    let kept: Kept?
    /// How the page gone on from went, as this one will say it.
    let outcome: Outcome?
    /// The page a swipe goes on from to this one, and whether that leaves what waits on you: nil
    /// going back to one.
    var from: (key: String, leaves: Bool)?

    var body: some View {
        if key == EndView.key {
            EndGlance(outcome: outcome, from: from?.key)
        } else if key.hasPrefix(PrView.prefix) {
            PrGlance(key: String(key.dropFirst(PrView.prefix.count)), outcome: outcome, from: from)
        } else {
            SessionGlance(key: key, kept: kept ?? Kept(), outcome: outcome, from: from)
        }
    }
}

/// What waits on a page's next page after it, as that page will have it once a swipe has gone on
/// to it: the page gone on from left out when going on took it out of what waits on you, else
/// after the rest.
@MainActor
func waitingAfter(_ key: String, from: (key: String, leaves: Bool)?, store: Store, project: String) -> [Waiting] {
    let queue = store.queue(after: key, project: project)
    guard let from else { return queue }
    let rest = queue.filter { $0.key != from.key }
    return from.leaves ? rest : rest + queue.filter { $0.key == from.key }
}

/// Where going on from a page goes: the next that waits on you, or once nothing else does, the
/// end of what waits (`EndView`).
enum Onward: Equatable {
    case to(Waiting)
    case end

    /// Its page's key in the list's path.
    var key: String {
        switch self {
        case .to(let next): next.key
        case .end: EndView.key
        }
    }

    var waiting: Waiting? {
        if case .to(let next) = self { return next }
        return nil
    }

    /// Where going on from a page goes: the next of what waits on you after it, else the end of
    /// what waits while you're going through it there (`Store.goingThrough`), so the last one
    /// swipes on to the page that says nothing else waits rather than nowhere.
    static func of(_ after: [Waiting], goingThrough: Bool) -> Onward? {
        after.first.map(Onward.to) ?? (goingThrough ? .end : nil)
    }
}

/// What a page is called in its bar: a session's title with its emblem, and its Mac, project, its
/// worktree's PR and labels under it; a PR's number; nothing for the end of what waits. A tap on it
/// drops down what else waits on you, where `jump` is given (`WaitingMenu`). Sliding to another, the
/// page names that one: its own takes a moment to draw once the slide is over.
struct TitleBlock: View {
    let key: String
    /// What waits on you after the page, the next first, and what going to one picked does.
    var after: [Waiting] = []
    var jump: ((Waiting) -> Void)? = nil
    /// Opens a session's PR, under what waits.
    var openPr: ((PrRow) -> Void)? = nil
    @Environment(Store.self) private var store

    var body: some View {
        // A session opened from a search that found it outside the list too.
        switch store.waiting(key) ?? store.row(key).map(Waiting.session) {
        case .pr(let pr):
            dropping(prs: []) {
                HStack(spacing: 5) {
                    // Verbatim: a localized number would be written #1,244.
                    Text(verbatim: "#\(pr.number)").font(.headline)
                    chevron
                }
            }
        case .session(let row):
            let prs = store.prs(of: row.prs)
            dropping(prs: prs) { sessionTitle(row, prs: prs) }
        case nil where key == EndView.key:
            EmptyView()
        case nil:
            Text(key.hasPrefix(PrView.prefix) ? "PR" : "Session").font(.headline)
        }
    }

    /// The title, a tap on which drops down what waits, or on its own with nowhere to go from it
    /// (the end of what waits, naming the page it slides to). The menu lies over the title rather
    /// than around it: a menu's label takes the width it would like, and a long title went under
    /// the bar's buttons.
    @ViewBuilder
    private func dropping(prs: [PrRow], @ViewBuilder title: () -> some View) -> some View {
        if let jump {
            let shown = title()
            shown
                .accessibilityHidden(true)
                .overlay {
                    WaitingMenu(after: after, jump: jump, prs: prs, openPr: openPr)
                        .accessibilityLabel { _ in shown }
                        .accessibilityHint("Shows what else waits on you")
                }
        } else {
            title()
        }
    }

    /// Says a tap drops something down, as iOS marks a title with a menu.
    private var chevron: some View {
        Image(systemName: "chevron.down")
            .font(.caption2.weight(.bold))
            .foregroundStyle(.secondary)
            .accessibilityHidden(true)
    }

    /// A session's title, and under it where it is, the PRs it's on and its labels.
    private func sessionTitle(_ row: SessionRow, prs: [PrRow]) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                if let emblem = row.emblem {
                    EmblemView(emblem: emblem, mac: row.device, size: 18)
                }
                Text(row.title).font(.headline).lineLimit(1)
                chevron
            }
            // An orchestrator's session keeps watch from a chat of its own: it says when it last
            // looked and what over, as the Mac's header does, its Mac only where there are several.
            // The time is read again every half a minute, so it doesn't stand still between feeds.
            if let o = row.orchestrator {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    placeLine([String(Clock.text(o.header, now: context.date).characters), store.devices.count > 1 ? Names.short(row.deviceName) : nil].compactMap { $0 }.joined(separator: " · "), row: row, prs: prs)
                }
            } else if let bot = row.bot {
                // A bot's session says whose it is and which of its sessions, as the Mac's header
                // does over its title, then where it is.
                placeLine("\(bot.handle), \(bot.session) · \(Names.short(row.deviceName)) · \(row.project)\(row.archived ? " · Archived" : "")", row: row, prs: prs)
            } else {
                placeLine("\(Names.short(row.deviceName)) · \(row.project)\(row.archived ? " · Archived" : "")", row: row, prs: prs)
            }
        }
    }

    /// The line under a session's title: where it is, then its labels and the first of its PRs,
    /// with how many more there are.
    private func placeLine(_ place: String, row: SessionRow, prs: [PrRow]) -> some View {
        // The PR stays whole: where it is and its labels give way to it, as on a session's row.
        HStack(spacing: 0) {
            withLabels(Text(place), row.labels).lineLimit(1)
            if let pr = prs.first {
                Text("\(Text(verbatim: " · "))\(prText(pr))\(Text(verbatim: prs.count > 1 ? " +\(prs.count - 1)" : ""))").fixedSize()
            }
        }
        .font(.caption2)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([place, prs.first.map { "PR \($0.number), \($0.standing.words)" }, prs.count > 1 ? "and \(prs.count - 1) more" : nil, row.labels.isEmpty ? nil : labelsSaid(row.labels)].compactMap { $0 }.joined(separator: ", "))
    }

    /// A PR as the line under a session's title names it: its icon, number and where it stands, as
    /// a session's row ends with it (`PrBadge`).
    private func prText(_ pr: PrRow) -> Text {
        let text = Text("\(Text(Image(systemName: pr.mark.symbol)).foregroundStyle(pr.mark.color)) \(Text(verbatim: "#\(pr.number)"))")
        guard let symbol = pr.standing.symbol, symbol != pr.mark.symbol else { return text }
        return Text("\(text) \(Text(Image(systemName: symbol)).foregroundStyle(pr.standing.color))")
    }
}

/// What else waits on you, dropped down from a page's title: the sessions and PRs a swipe goes
/// through, in its order, the next first, each with its state, project and how long it has waited;
/// then the PRs a session is on. Picking one goes straight to it. It stays as it stood when it was opened
/// (`HeldMenu`): what waits changes every few seconds with several agents at work, and the list
/// would move under your finger.
private struct WaitingMenu: View {
    let after: [Waiting]
    let jump: (Waiting) -> Void
    let prs: [PrRow]
    let openPr: ((PrRow) -> Void)?
    /// The inbox's project: with one picked, all of them are in it.
    @AppStorage("project") private var project = ""

    var body: some View {
        HeldMenu { [waits, opensPr].compactMap { $0 } }
    }

    private var waits: UIMenuElement {
        if after.isEmpty { return UIAction(title: "Nothing else waits on you", attributes: .disabled) { _ in } }
        return UIMenu(
            title: after.count == 1 ? "1 more waits on you" : "\(after.count) more wait on you",
            options: .displayInline,
            children: after.map { waiting in
                UIAction(title: name(waiting), subtitle: standing(waiting), image: icon(waiting)) { _ in jump(waiting) }
            }
        )
    }

    private var opensPr: UIMenuElement? {
        guard let first = prs.first, let openPr else { return nil }
        let image = UIImage(systemName: "arrow.triangle.pull")
        guard prs.count > 1 else {
            return UIMenu(options: .displayInline, children: [
                UIAction(title: "Open PR #\(first.number)", image: image) { _ in openPr(first) },
            ])
        }
        return UIMenu(options: .displayInline, children: [
            UIMenu(title: "Open a PR", image: image, children: prs.map { pr in
                UIAction(title: "#\(pr.number) \(pr.title)", subtitle: pr.standing.words) { _ in openPr(pr) }
            }),
        ])
    }

    /// A session's title after its emoji, as its row has its emblem (a menu draws no picture an
    /// account drew); a PR's after its number.
    private func name(_ waiting: Waiting) -> String {
        switch waiting {
        case .session(let row): [row.emblem?.emoji, row.title].compactMap { $0 }.joined(separator: " ")
        case .pr(let pr): "#\(pr.number) \(pr.title)"
        }
    }

    /// Its state, its project where the inbox has them all, and how long it has waited.
    private func standing(_ waiting: Waiting) -> String {
        let (state, of) = switch waiting {
        case .session(let row): (row.mark.words, row.project)
        case .pr(let pr): ((pr.queued == .merges ? QuickGroup.merges : .reviews).title, pr.project)
        }
        return [state, project.isEmpty ? of : "", Clock.ago(waiting.since, now: .now)].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// A menu draws its icons in its own color: its state's mark, kept in its own.
    private func icon(_ waiting: Waiting) -> UIImage? {
        let (symbol, color) = switch waiting {
        case .session(let row): ("circle.fill", row.mark.color)
        case .pr(let pr): (pr.mark.symbol, pr.mark.color)
        }
        let size = UIImage.SymbolConfiguration(scale: symbol == "circle.fill" ? .small : .medium)
        return UIImage(systemName: symbol, withConfiguration: size)?.withTintColor(UIColor(color), renderingMode: .alwaysOriginal)
    }
}

/// A swipe across a page, kept apart from what's drawn: it changes every frame, and only where the
/// page and the pages beside it sit should redraw, not what's on them.
@MainActor @Observable final class Swipe {
    /// How far it's gone, negative to the left.
    var distance: CGFloat = 0
    /// The pages beside this one are drawn: a swipe is under way, or settling back. Otherwise
    /// they're left out, so iOS's own slide to and from the list doesn't show them.
    var showing = false
    /// How wide the screen is: sliding to another goes this far.
    var width: CGFloat = 0
    /// The page it slides to, once let go far enough or gone on to by a button.
    var to: Slide?
    /// What the phone keeps of the sessions beside the page, by key, read once the page is open.
    var kept: [String: Kept] = [:]
    /// One picked under the title, drawn in the next one's place for the slide to it.
    var aimed: String?

    /// Draws `target`, picked under the title of `page`, where the next one is, from what the phone
    /// keeps of it, so the slide that follows brings it in as it is. What it waits on you for is its
    /// own page's to ask its Mac, unless it was the next and so read already. False when you've left
    /// `page` meanwhile, which there's then nothing to slide from.
    func aim(at target: Waiting, from page: String, store: Store) async -> Bool {
        guard to == nil, aimed == nil else { return false }
        aimed = target.key
        if case .session(let row) = target, kept[row.key] == nil {
            kept[row.key] = await store.keptHere(row.key)
        }
        // Drawn before it moves: changed as the slide began, it would fade in on the way.
        try? await Task.sleep(for: .milliseconds(40))
        if store.showing == page { return true }
        aimed = nil
        return false
    }

    /// The finger moved, this far from where the swipe began.
    func moved(_ distance: CGFloat) {
        guard to == nil else { return }
        showing = true
        self.distance = distance
    }

    /// A swipe let go: whether it went far or fast enough to go to what's that way (`toward`,
    /// there is something), which the page then slides to; otherwise the page settles back. A
    /// flick back the way it came settles it, however far it went.
    func letGo(_ distance: CGFloat, _ speed: CGFloat, toward: Bool) -> Bool {
        guard to == nil else { return false }
        let away = abs(speed) > 300 && (speed < 0) != (distance < 0)
        let far = !away && (abs(distance) >= width * 0.3 || (abs(distance) > 30 && abs(speed) > 500))
        if far && toward { return true }
        withAnimation(motion(to: 0, speed: speed)) { self.distance = 0 } completion: { [self] in
            if self.distance == 0 && to == nil { showing = false }
        }
        return false
    }

    /// Slides the page away and `target`'s in after it, then does `then` and shows `target` in its
    /// place (`go`), already where it slid to. Gone on to by a button with Reduce Motion on, it's
    /// shown in this one's place at once.
    func slide(to target: String, back: Bool, speed: CGFloat, reduceMotion: Bool, go: @escaping (String) -> Void, then: @escaping () -> Void) {
        guard width > 0, !reduceMotion || distance != 0 else {
            then()
            go(target)
            return
        }
        let end = back ? width : -width
        // All in one change: drawn between a change to where it slides and the slide itself, the
        // page stayed where the finger left it while the one beside it slid over it.
        withAnimation(motion(to: end, speed: speed)) {
            to = Slide(key: target, back: back)
            showing = true
            distance = end
        } completion: {
            then()
            // Already where it slid to: it takes the slide's place without moving again.
            var still = Transaction()
            still.disablesAnimations = true
            withTransaction(still) { go(target) }
        }
    }

    /// Where the page sits for the swipe: with the finger toward a page beside it; where there's
    /// none, held back more the further it goes, as a scroll view is past its end.
    func offset(next: Bool, back: Bool) -> CGFloat {
        if to != nil || (distance < 0 ? next : back) { return distance }
        guard width > 0 else { return 0 }
        let held = (1 - 1 / (abs(distance) * 0.55 / width + 1)) * width
        return distance < 0 ? -held : held
    }

    /// A curve to `end` that carries on at the speed the finger let go at and eases to a stop,
    /// ending as it looks to end: the page's own screen takes the slide's place then, where a
    /// spring said it was done a quarter of a second after it stopped moving.
    func motion(to end: CGFloat, speed: CGFloat) -> Animation {
        let left = end - distance
        guard abs(left) >= 1 else { return .easeOut(duration: 0.1) }
        // Quicker for a flick, never slower than a third of a second.
        let duration = min(max(abs(left) / max(abs(speed), 1) * 2, 0.18), 0.3)
        // How steeply it starts: the finger's speed toward the end, as a share of the move over
        // its duration; let go still, or from a button, it starts briskly anyway.
        let slope = max(max(speed / left, 0) * duration, 1.6)
        return .timingCurve(0.25, min(0.25 * slope, 1), 0.3, 1, duration: duration)
    }
}

/// Where a swipe let go goes: the next, or back to the page you came from.
struct Slide: Equatable {
    let key: String
    let back: Bool
}

/// Puts a page where a swipe has it: the page's own at 0, the ones beside it a screen to the right
/// (1) or the left (-1), drawn only while a swipe shows them.
struct FollowsSwipe: ViewModifier {
    let swipe: Swipe
    /// There's a page that way to go to.
    let next: Bool
    let back: Bool
    var at: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .offset(x: swipe.offset(next: next, back: back) + at * swipe.width)
            .opacity(at == 0 || swipe.showing ? 1 : 0)
    }
}
