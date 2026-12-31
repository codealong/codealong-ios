import SwiftUI

/// What the caret in a page's box (or its bar) can do to it on the way on, besides what a swipe does
/// to it (`SwipeOn` on a session's screen, `ReviewSwipeOn` on a PR's page).
protocol GoOnPick: Hashable {
    var label: String { get }
    var symbol: String { get }
    /// The time it snoozes to: it goes among the snoozes in the bar's menu.
    var time: Snooze.For? { get }
}

/// What going on from a session's screen to the next that waits on you can do to it. A swipe, Go
/// to next in the menu and ⌘] mark it seen, which opening it doesn't, or mark a finished turn done
/// (`swipe`); the caret in the box offers the rest, and the one picked is done as it goes
/// on. Leave as it is goes on without marking it anything, so a turn that ended stays in Your
/// turn, or one that asks you something in Needs you, and comes round again after the rest. A
/// snooze runs for a time the menus offer, as the session's own Snooze does (`Snooze`), or for one
/// picked.
enum SwipeOn: GoOnPick {
    case keep, seen, done, archive
    case snooze(Snooze.For)

    var label: String {
        switch self {
        case .keep: "Leave as it is"
        case .seen: "Mark as seen"
        case .done: "Mark as done"
        case .archive: "Archive"
        case .snooze(let time): "Snooze \(Snooze.phrase(time.picked()))"
        }
    }

    /// As the session's menu draws the same.
    var symbol: String {
        switch self {
        case .keep: Going.later.symbol
        case .seen: "eye"
        case .done: "checkmark.circle"
        case .archive: "archivebox"
        case .snooze: "moon.zzz"
        }
    }

    var time: Snooze.For? {
        if case .snooze(let time) = self { return time }
        return nil
    }

    /// What a swipe does to it: marks it done where it waits on you only to be read and its Mac is
    /// sure its work is done (a PR of its merged, a todo of its done, its own status line), as its
    /// Finished note asks once you've read it; otherwise marks it seen. Looks finished, which only
    /// the read of its last reply says, is left to be marked done from the menu.
    static func swipe(row: SessionRow?) -> SwipeOn {
        // An archived one, opened from a search, has nothing left to end, as its menu has it.
        row?.finished?.sure == true && row?.waitsFinished == true && row?.orchestrator == nil && row?.archived != true ? .done : .seen
    }

    /// What the caret's menu offers besides what a swipe does, as it is now (`Going.offered`).
    static func offers(row: SessionRow?, pending: Pending?, acted: Bool) -> [SwipeOn] {
        // An archived one, opened from a search, is in no list to wait in: it isn't offered
        // archiving or snoozing, as its menu doesn't offer them, nor Mark as done, which would make
        // one cleaned up already Done again for days.
        // An orchestrator's session is neither marked done nor archived, as its menu has it: its next
        // look would only start another. A bot's is snoozed as any is.
        let ends: [SwipeOn] = row?.orchestrator != nil || row?.archived == true ? [] : [.done, .archive]
        let picks = [.keep, .seen] + ends + (row?.snoozes == false ? [] : Snooze.For.offered.map(SwipeOn.snooze))
        return Going.offered(picks, besides: swipe(row: row)) {
            Going.of($0, row: row, pending: pending, acted: acted)
        }
    }
}

/// What going on from a PR waiting on your review can do to it: a swipe skips it, so it comes
/// round again after the rest, as the Mac's ⌘E does, and the caret offers snoozing your
/// review of it instead, as its Snooze review does, for a time the menus offer (`Snooze`) or one
/// picked.
enum ReviewSwipeOn: GoOnPick {
    case later
    case snooze(Snooze.For)

    /// The snooze it is, as the menus offer it now; nil for coming back to it later.
    func snoozeChoice(now: Date = .now) -> Snooze.Choice? {
        if case .snooze(let time) = self { return time.picked(now: now) }
        return nil
    }

    var label: String {
        snoozeChoice().map { "Snooze \(Snooze.phrase($0))" } ?? "Come back to it later"
    }

    var symbol: String { self == .later ? Going.later.symbol : "moon.zzz" }

    var time: Snooze.For? {
        if case .snooze(let time) = self { return time }
        return nil
    }

    /// What the caret's menu offers besides coming back to it later, as it is now.
    static func offers(pr: PrRow?, acted: Bool) -> [ReviewSwipeOn] {
        Going.offered(Snooze.For.offered.map(ReviewSwipeOn.snooze), besides: .later) { Going.of($0, pr: pr, acted: acted) }
    }
}

extension Snooze.For {
    /// The times the menus offer now, in their order.
    static var offered: [Snooze.For] { allCases.filter { $0.choice() != nil } }
}

/// What going on from a page does to what it shows: what a swipe does, or what was picked from the
/// caret's menu (`SwipeOn` on a session's screen, `ReviewSwipeOn` on a PR's page), where that
/// applies. A session you've replied to or answered here is left to the turn you gave it, one at
/// work is left to its work (Mark as done would only be held by it), and one that waits on you to
/// allow a call or answer its questions comes round again after the rest, as it did before there
/// was a choice; a snooze picked for one is done whatever it waits on. A PR you reviewed here, or
/// one that doesn't wait on your review, is left as it is.
enum Going: Hashable {
    case seen, done, archive
    /// Nothing more is done to it: you've replied here, or there's nothing in it to mark seen.
    case on
    /// It's at work, so Mark as done or Archive leaves it be.
    case working
    /// It waits on an answer from you, or a PR on your review, so it comes round again after the
    /// rest.
    case later
    /// It's snoozed, a session or your review of a PR, for as long as this says ("for 1 hour").
    case snooze(String)

    /// `acted`: you replied or answered here, or a message to it is still on its way. Going on
    /// leaves it to that turn, whatever was picked: a snooze would be ended by the prompt as it
    /// lands in the session's record, as its Mac has it (board.rs `apply_snooze`).
    static func of(_ pick: SwipeOn, row: SessionRow?, pending: Pending?, acted: Bool) -> Going {
        guard let row else { return .on }
        // Before its Mac has said what it waits on, its status says it waits on something.
        let waits = pending != nil || (row.status == .needs && !row.seenable)
        switch pick {
        case _ where acted: return .on
        // A snooze picked for this one is done whatever it waits on: it puts nothing off for
        // good, and its Mac snoozes a session at any stage, as its own Snooze does.
        case .snooze(let time): return .snooze(Snooze.phrase(time.picked()))
        case _ where waits: return .later
        // Left as it is, one there was something to mark seen in still waits on you.
        case .keep: return row.seenable ? .later : .on
        case .seen: return row.seenable ? .seen : .on
        case .done: return row.status == .working ? .working : .done
        case .archive: return row.status == .working ? .working : .archive
        }
    }

    static func of(_ pick: ReviewSwipeOn, pr: PrRow?, acted: Bool) -> Going {
        guard let pr, pr.waits, !acted else { return .on }
        return pick.snoozeChoice().map { .snooze(Snooze.phrase($0)) } ?? .later
    }

    /// What the line under the box says it does.
    var words: String {
        switch self {
        case .seen: "Swipe to mark as seen"
        case .done: "Swipe to mark as done"
        case .archive: "Swipe to archive"
        case .on: "Swipe to go on"
        case .working: "It’s working: swipe to go on"
        case .later: "Swipe to come back to it later"
        case .snooze(let phrase): "Swipe to snooze \(phrase)"
        }
    }

    var symbol: String {
        switch self {
        case .seen: SwipeOn.seen.symbol
        case .done: SwipeOn.done.symbol
        case .archive: SwipeOn.archive.symbol
        case .on, .working: "arrow.forward"
        case .later: "clock.arrow.circlepath"
        case .snooze: "moon.zzz"
        }
    }

    /// It in the caret's menu, where picking it goes on.
    var title: String {
        switch self {
        case .seen: SwipeOn.seen.label
        case .done: SwipeOn.done.label
        case .archive: SwipeOn.archive.label
        case .on, .working: "Go on"
        case .later: "Come back to it later"
        case .snooze(let phrase): "Snooze \(phrase)"
        }
    }

    /// Of `picks`, what the caret's menu offers besides `swipe`, what a swipe does: the ones that do
    /// something else to it, each once, in their order. Mark as done or Archive on one at work, or
    /// any pick on one you've replied to here, would only go on as the swipe does.
    static func offered<Pick>(_ picks: [Pick], besides swipe: Pick, _ going: (Pick) -> Going) -> [Pick] {
        var does = [going(swipe)]
        return picks.filter { pick in
            let it = going(pick)
            guard it != .working, !does.contains(it) else { return false }
            does.append(it)
            return true
        }
    }
}

/// Going on from a page while you go through what waits on you: where to, what a swipe does to this
/// one, and what else can be done to it on the way. Under a session's reply box or a PR's review box
/// a line says it (`GoOnLine`), with a caret in the box for the rest (`GoOnCaret`); a page without a
/// box has both on a bar (`GoOnBar`).
struct GoOn<Pick: GoOnPick> {
    let next: Onward
    /// How many wait on you after this one, the next among them.
    let left: Int
    /// What a swipe does to this one.
    let going: Going
    /// What else can be done to it on the way, in the menu's order (`Going.offered`).
    var offers: [Pick] = []
    /// Pick a time… under More snooze times: asks for a time to snooze it to, then goes on.
    var pickTime: (() -> Void)?
    /// Auto snooze, first under More snooze times where snoozing is offered, as the Mac's queue
    /// strip has it on its Snooze button (a Mac of 0.38 or later), and what pressing it does
    /// before going on.
    var auto: AutoSnooze?
    var autoSnooze: (() -> Void)?
    /// Does a pick to it and goes on; nil for what a swipe does.
    let go: (Pick?) -> Void

    /// How many wait on you after this one, and which goes next, so where a swipe goes reads
    /// before it's made, as the Mac's strip says it (SessionPanel.tsx `queueWords`, since
    /// e9dab5c2).
    @MainActor func count(_ store: Store, project: String) -> String {
        guard let after = next.waiting else {
            let due = store.dueCount(project: project)
            return due == 0 ? "Nothing else waits on you" : due == 1 ? "Last one · a todo is due" : "Last one · \(due) todos are due"
        }
        return "\(left == 1 ? "1 more waits" : "\(left) more wait") · next: \(after.title)"
    }
}

/// What opens the menu of what can be done to a page on the way on, what a swipe does nearest:
/// picking one does it and goes on, to the next or on the last to the end of what waits. With
/// nothing else to do to it (you've replied here, say), a tap goes on as a swipe does. `face` draws
/// it, told whether there's a menu.
private struct GoOnControl<Pick: GoOnPick, Face: View>: View {
    let on: GoOn<Pick>
    @ViewBuilder let face: (_ menu: Bool) -> Face

    var body: some View {
        if on.offers.isEmpty {
            Button { on.go(nil) } label: { face(false) }
                .buttonStyle(.plain)
                .accessibilityHint(on.next == .end ? "Goes on to the end of what waits on you" : "Goes on to the next")
        } else {
            Menu {
                menu
            } label: {
                face(true)
            }
            // What a swipe does nearest the finger, the menu opening up from it.
            .menuOrder(.priority)
            // A menu's label takes the tint: this one reads as the words around it.
            .tint(.primary)
            .accessibilityHint("Opens what to do to it on the way to the next")
        }
    }

    @ViewBuilder
    private var menu: some View {
        Button(on.going.title, systemImage: on.going.symbol) { on.go(nil) }
        Divider()
        ForEach(on.offers.filter { $0.time == nil }, id: \.self) { pick in
            Button(pick.label, systemImage: pick.symbol) { on.go(pick) }
        }
        let snoozes = on.offers.filter { $0.time != nil }
        if !snoozes.isEmpty {
            let common = snoozes.filter { $0.time.map(Snooze.For.common.contains) == true }
            // The times picked most, a tap each. A menu shows no heading over a row of buttons, so
            // the moon on each says what they do.
            ControlGroup {
                ForEach(common, id: \.self) { pick in
                    Button(pick.time?.short() ?? pick.label, systemImage: pick.symbol) { on.go(pick) }
                }
            }
            Menu("More snooze times", systemImage: "clock") {
                if let auto = on.auto, let autoSnooze = on.autoSnooze {
                    Section {
                        Button(action: autoSnooze) {
                            Text(Snooze.auto(auto))
                            Text(auto.why)
                        }
                    }
                }
                ForEach(snoozes.filter { !common.contains($0) }, id: \.self) { pick in
                    Button(pick.time?.picked().label ?? pick.label) { on.go(pick) }
                }
                if let pickTime = on.pickTime {
                    Button("Pick a time…", systemImage: "calendar", action: pickTime)
                }
            }
        }
    }
}

/// In a reply or review box, among its buttons: what else can be done to the page on the way on.
/// The line under the box says what a swipe does.
struct GoOnCaret<Pick: GoOnPick>: View {
    let on: GoOn<Pick>
    /// The box's other buttons'.
    let size: CGFloat

    var body: some View {
        GoOnControl(on: on) { menu in
            // Up, where the menu opens; on, where a tap goes on.
            Image(systemName: menu ? "chevron.up" : "chevron.forward")
                .font(.system(size: size * 0.44, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: size, height: size)
                .contentShape(.circle)
                .accessibilityLabel(on.next == .end ? "Go on to the end" : "Go on to the next")
        }
    }
}

/// Under a reply or review box, in a line: what a swipe does to the page, how many more wait on you,
/// and which is next.
struct GoOnLine<Pick: GoOnPick>: View {
    let on: GoOn<Pick>
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(Store.self) private var store
    @AppStorage("project") private var project = ""

    var body: some View {
        Text("\(Text(on.going.words).fontWeight(.semibold).foregroundStyle(Color.primary.opacity(0.75))) · \(on.count(store, project: project))")
            .font(.caption)
            .foregroundStyle(.secondary)
            // At the larger text sizes it wraps, so the next one's title shows past how many wait.
            .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 6)
            // Closer to the box than what's over it is: it's the box's.
            .padding(.top, -3)
    }
}

/// What's left under a box at the foot of the screen, with `GoOnLine` under it or not. The line goes
/// down into the strip iOS keeps for its home indicator, stopping short of the indicator, so the box
/// moves up by less than the line takes. A phone with a home button, or on its side, has no room
/// there.
struct UnderBox: ViewModifier {
    let line: Bool
    @Environment(\.homeStrip) private var strip

    func body(content: Content) -> some View {
        content.padding(.bottom, line && strip >= 30 ? -9 : 6)
    }
}

extension EnvironmentValues {
    /// How tall the strip iOS keeps for its home indicator is, the keyboard up or not.
    @Entry var homeStrip: CGFloat = 0
}

/// Measures that strip at the app's root. A page can't ask its window for it as it's drawn: working
/// out the insets has UIKit ask SwiftUI whether the status bar shows, which waits on the page being
/// drawn, and the app hung.
struct MeasuresHomeStrip: ViewModifier {
    @State private var strip: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .environment(\.homeStrip, strip)
            .background {
                Color.clear
                    .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.bottom } action: { strip = $0 }
                    .ignoresSafeArea(.keyboard)
            }
    }
}

/// `GoOnLine` and `GoOnCaret` in one, over the foot of a page with no box to put them by: the end of
/// what waits, and a session that takes nothing from here. The whole bar is one control.
struct GoOnBar<Pick: GoOnPick>: View {
    let on: GoOn<Pick>
    @ScaledMetric(relativeTo: .subheadline) private var symbolWidth: CGFloat = 22
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(Store.self) private var store
    @AppStorage("project") private var project = ""

    var body: some View {
        GoOnControl(on: on) { pill(menu: $0) }
            .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 22))
    }

    private func pill(menu: Bool) -> some View {
        HStack(spacing: 12) {
            Image(systemName: on.going.symbol)
                .font(.subheadline.weight(.semibold))
                .frame(width: symbolWidth)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(on.going.words)
                    .font(.subheadline.weight(.semibold))
                // On a line, as the Mac's strip has it; at the larger text sizes it wraps, so the
                // next one's title shows past how many wait.
                Text(on.count(store, project: project))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 8)
            // Up, where the menu opens; on, where a tap goes on.
            Image(systemName: menu ? "chevron.up" : "chevron.forward")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .contentShape(.rect(cornerRadius: 22))
    }
}
