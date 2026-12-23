import SwiftUI
import WidgetKit

/// The kinds of what's at a glance, in Queue's order, then what works.
struct GlanceKind: Identifiable {
    let count: Int
    let words: String
    let color: Color

    var id: String { words }

    static func all(_ g: QueueGlance) -> [GlanceKind] {
        [
            GlanceKind(count: g.needs, words: g.needs == 1 ? "needs you" : "need you", color: .orange),
            GlanceKind(count: g.reviews, words: g.reviews == 1 ? "review" : "reviews", color: .mint),
            GlanceKind(count: g.turns, words: "your turn", color: .turn),
            GlanceKind(count: g.working, words: "working", color: .blue),
        ].filter { $0.count > 0 }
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

    var body: some View {
        HStack(spacing: 7) {
            Lamp(color: row.state.color, size: 7)
            if let picture = row.picture.flatMap(GlancePictures.image) {
                Image(uiImage: picture)
                    .resizable()
                    .interpolation(.high)
                    .widgetAccentedRenderingMode(.fullColor)
                    .scaledToFit()
                    .frame(width: 20, height: 20)
                    .accessibilityHidden(true)
            } else if let emoji = row.emoji {
                Text(emoji)
                    .font(.system(size: 16))
                    .frame(width: 20, height: 20)
                    .accessibilityHidden(true)
            } else if row.state == .review {
                Image(systemName: "arrow.triangle.pull")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: 20, height: 20)
                    .accessibilityLabel("PR")
            }
            Text(row.title)
                .font(.subheadline)
                .lineLimit(1)
            Spacer(minLength: 8)
            // Counts up by itself, with nothing sent: 4m, 3h, 2d, as the list has it.
            Text(.durationOffset(to: row.since), format: .units(allowed: [.days, .hours, .minutes], width: .narrow, maximumUnitCount: 1, fractionalPart: .hide(rounded: .down)))
                .font(.footnote)
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .multilineTextAlignment(.trailing)
                .frame(width: 34, alignment: .trailing)
        }
    }
}

/// When it was so, once nothing keeps it up to date.
struct AsOf: View {
    let at: Date

    var body: some View {
        Text(Calendar.current.isDateInToday(at) ? "As of \(at, style: .time)" : "As of \(at, format: .dateTime.weekday().hour().minute())")
            .font(.caption2)
            .foregroundStyle(.secondary)
    }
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
        case .turn: .turn
        case .working: .blue
        }
    }
}

extension QueueGlance {
    /// What there's room for in a small place: how many wait in Queue, in the color of the most
    /// urgent, or how many work when none do.
    var lead: (count: Int, words: String, symbol: String, color: Color) {
        if waiting > 0 { return (waiting, "waiting", "tray.full.fill", needs > 0 ? .orange : reviews > 0 ? .mint : .turn) }
        return (working, "working", working > 0 ? "bolt.fill" : "tray.fill", working > 0 ? .blue : .secondary)
    }
}
