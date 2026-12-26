import SwiftUI
import WidgetKit

/// The kinds of what's at a glance, in the order Queue has them, then what works.
struct GlanceKind: Identifiable {
    let count: Int
    let words: String
    let color: Color
    /// Queue's heading of it; none for what works.
    var kind: QueueGlance.Group.Kind?

    var id: String { words }

    static func all(_ g: QueueGlance) -> [GlanceKind] {
        // The reviews that go first are counted with the rest, where the first of them are.
        let order = (g.line ?? []).map { $0.kind == .firstReviews ? .reviews : $0.kind }
        let place = { (k: GlanceKind) in k.kind.map { order.firstIndex(of: $0) ?? order.count } ?? .max }
        return [
            GlanceKind(count: g.needs, words: g.needs == 1 ? "needs you" : "need you", color: .orange, kind: .needs),
            GlanceKind(count: g.reviews, words: g.reviews == 1 ? "review" : "reviews", color: .mint, kind: .reviews),
            GlanceKind(count: g.merges ?? 0, words: "to merge", color: .green, kind: .merges),
            GlanceKind(count: g.due ?? 0, words: "due", color: .pink, kind: .due),
            GlanceKind(count: g.turns, words: "your turn", color: .turn, kind: .turns),
            GlanceKind(count: g.working, words: "working", color: .blue),
        ].filter { $0.count > 0 }.enumerated().sorted { (place($0.element), $0.offset) < (place($1.element), $1.offset) }.map(\.element)
    }
}

/// How many of each kind, as many as fit: what works goes first where there's no room.
struct Counts: View {
    let glance: QueueGlance

    var body: some View {
        let kinds = GlanceKind.all(glance)
        if glance.waiting == 0 {
            HStack(spacing: 14) {
                Text("Nothing waits on you").font(.subheadline.weight(.semibold))
                ForEach(kinds) { Count(kind: $0) }
            }
            .lineLimit(1)
        } else {
            ViewThatFits(in: .horizontal) {
                row(kinds)
                row(kinds.filter { $0.words != "working" })
                row(Array(kinds.prefix(2)))
            }
        }
    }

    private func row(_ kinds: [GlanceKind]) -> some View {
        HStack(spacing: 14) { ForEach(kinds) { Count(kind: $0) } }
    }
}

struct Count: View {
    let kind: GlanceKind

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            Text("\(kind.count)")
                .font(.system(.title2, design: .rounded, weight: .bold))
                .monospacedDigit()
                .foregroundStyle(kind.color)
                .contentTransition(.numericText(value: Double(kind.count)))
                .widgetAccentable()
            Text(kind.words)
                .font(.footnote.weight(.medium))
        }
        .lineLimit(1)
        .fixedSize()
        .accessibilityElement(children: .combine)
    }
}

/// A session or a PR by name, and how long it has waited or worked.
struct GlanceLine: View {
    let row: QueueGlance.Row
    /// Room for the longest time (59m), which would take the whole line if it were let.
    @ScaledMetric(relativeTo: .footnote) private var time: CGFloat = 34

    var body: some View {
        HStack(spacing: 7) {
            Lamp(color: row.state.color, size: 7)
            if let emblem = GlanceEmblem(picture: row.picture, emoji: row.emoji, side: 20) {
                emblem
            } else if let sign = row.state.sign {
                Image(systemName: sign.symbol)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Lesser())
                    .frame(width: 20, height: 20)
                    .accessibilityLabel(sign.words)
            }
            Text(row.title)
                .font(.subheadline)
                .lineLimit(1)
            Spacer(minLength: 8)
            // Counts up by itself, with nothing sent: 4m, 3h, 2d, as the list has it.
            Text(.durationOffset(to: row.since), format: .units(allowed: [.days, .hours, .minutes], width: .narrow, maximumUnitCount: 1, fractionalPart: .hide(rounded: .down)))
                .font(.footnote)
                .monospacedDigit()
                .foregroundStyle(Lesser())
                .lineLimit(1)
                .multilineTextAlignment(.trailing)
                .frame(width: time, alignment: .trailing)
        }
    }
}

/// A session's emblem, where it has one: its picture once it's here, and until then its emoji.
struct GlanceEmblem: View {
    private let picture: UIImage?
    private let emoji: String?
    private let side: CGFloat

    init?(picture: String?, emoji: String?, side: CGFloat) {
        (self.picture, self.emoji, self.side) = (picture.flatMap(GlancePictures.image), emoji, side)
        if self.picture == nil && emoji == nil { return nil }
    }

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture)
                    .resizable()
                    .interpolation(.high)
                    .widgetAccentedRenderingMode(.fullColor)
                    .scaledToFit()
            } else if let emoji {
                Text(emoji).font(.system(size: side * 0.8))
            }
        }
        .frame(width: side, height: side)
        .accessibilityHidden(true)
    }
}

/// When it was so, once nothing keeps it up to date.
struct AsOf: View {
    let at: Date
    var font: Font = .caption2

    static func words(_ at: Date) -> String {
        "As of \(Calendar.current.isDateInToday(at) ? at.formatted(date: .omitted, time: .shortened) : at.formatted(.dateTime.weekday().hour().minute()))"
    }

    /// The time alone, or once that isn't today, the day.
    static func time(_ at: Date) -> String {
        Calendar.current.isDateInToday(at) ? at.formatted(.dateTime.hour(.defaultDigits(amPM: .omitted)).minute()) : at.formatted(.dateTime.weekday())
    }

    var body: some View {
        Text(Self.words(at))
            .font(font)
            .foregroundStyle(Lesser())
    }
}

/// What's said beside the rest: gray as ever, and stronger on glass, where what's behind it would
/// take it away.
struct Lesser: ShapeStyle {
    func resolve(in environment: EnvironmentValues) -> AnyShapeStyle {
        guard environment.onGlass else { return AnyShapeStyle(.secondary) }
        return AnyShapeStyle((environment.colorScheme == .dark ? Color.white : .black).opacity(0.78))
    }
}

extension EnvironmentValues {
    /// Drawn on the lock screen's glass (`OnGlass`).
    @Entry var onGlass = false
}

struct Lamp: View {
    let color: Color
    let size: CGFloat

    var body: some View {
        Circle().fill(color).frame(width: size, height: size).accessibilityHidden(true)
    }
}

extension Color {
    /// The app's accent color, light and dark (its AccentColor), for a turn that ended.
    static let turn = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? UIColor(red: 0.478, green: 0.6, blue: 1, alpha: 1) : UIColor(red: 0.31, green: 0.435, blue: 0.922, alpha: 1) })
}

extension QueueGlance.Row.State {
    var color: Color {
        switch self {
        case .needs: .orange
        case .error: .red
        case .review: .mint
        case .merge: .green
        case .due: .pink
        case .turn: .turn
        case .working: .blue
        }
    }

    /// What's drawn for something that isn't a session, which has no emblem.
    var sign: (symbol: String, words: String)? {
        switch self {
        case .review: ("arrow.triangle.pull", "PR")
        case .merge: ("arrow.triangle.merge", "PR to merge")
        case .due: ("calendar", "Todo")
        case .needs, .error, .turn, .working: nil
        }
    }
}

extension QueueGlance {
    /// What there's room for in a small place: how many wait in Queue, in the color of the most
    /// urgent, or how many work when none do.
    var lead: (count: Int, words: String, symbol: String, color: Color) {
        if waiting > 0 { return (waiting, "waiting", "tray.full.fill", needs > 0 ? .orange : GlanceKind.all(self).first?.color ?? .turn) }
        return (working, "working", working > 0 ? "bolt.fill" : "tray.fill", working > 0 ? .blue : .secondary)
    }
}
