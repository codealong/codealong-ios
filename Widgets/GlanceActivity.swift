import ActivityKit
import SwiftUI
import WidgetKit

@main
struct CodealongWidgets: WidgetBundle {
    var body: some Widget {
        GlanceActivity()
    }
}

/// Your sessions on the lock screen and in the Dynamic Island: how many need you, whose turn is
/// yours and how many work, over the first few by name. A tap on one opens it.
struct GlanceActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: GlanceAttributes.self) { context in
            LockScreen(state: context.state, stale: context.isStale || context.state.letGo)
                .padding(.horizontal, 16)
                .padding(.vertical, 14)
        } dynamicIsland: { context in
            let s = context.state
            return DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) {
                    LockScreen(state: s, stale: context.isStale || s.letGo)
                        .padding(.horizontal, 4)
                }
            } compactLeading: {
                let lead = s.lead
                Lamp(color: lead.color, size: 9).padding(.leading, 4)
            } compactTrailing: {
                let lead = s.lead
                Text("\(lead.count)")
                    .font(.system(.body, design: .rounded, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(lead.color)
                    .contentTransition(.numericText(value: Double(lead.count)))
                    .padding(.trailing, 4)
            } minimal: {
                let lead = s.lead
                Text("\(lead.count)")
                    .font(.system(.body, design: .rounded, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(lead.color)
            }
            .keylineTint(s.lead.color)
        }
    }
}

private struct LockScreen: View {
    let state: GlanceAttributes.ContentState
    let stale: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 14) {
                Count(count: state.needs, words: state.needs == 1 ? "needs you" : "need you", color: .orange)
                Count(count: state.turns, words: "your turn", color: .turn)
                Count(count: state.working, words: "working", color: .blue)
                Spacer(minLength: 0)
            }
            if state.rows.isEmpty {
                Text("Nothing’s running")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                VStack(spacing: 7) {
                    ForEach(state.rows) { row in
                        if let link = row.link {
                            Link(destination: link) { SessionLine(row: row) }
                        } else {
                            SessionLine(row: row)
                        }
                    }
                }
            }
            // No Mac has said anything since: what's above is how it stood then.
            if stale {
                Text("As of \(state.at, style: .time)")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// How many of a kind: its color while there are any, dim at none, so the ones that count stand out
/// and each keeps its place.
private struct Count: View {
    let count: Int
    let words: String
    let color: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            Text("\(count)")
                .font(.system(.title2, design: .rounded, weight: .bold))
                .monospacedDigit()
                .foregroundStyle(count > 0 ? AnyShapeStyle(color) : AnyShapeStyle(.tertiary))
                .contentTransition(.numericText(value: Double(count)))
            Text(words)
                .font(.footnote.weight(.medium))
                .foregroundStyle(count > 0 ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
        }
        .lineLimit(1)
        .fixedSize()
        .accessibilityElement(children: .combine)
    }
}

private struct SessionLine: View {
    let row: GlanceAttributes.Row

    var body: some View {
        HStack(spacing: 7) {
            Lamp(color: row.state.color, size: 7)
            if let picture = row.picture.flatMap(GlancePictures.image) {
                Image(uiImage: picture)
                    .resizable()
                    .interpolation(.high)
                    .scaledToFit()
                    .frame(width: 20, height: 20)
                    .accessibilityHidden(true)
            } else if let emoji = row.emoji {
                Text(emoji)
                    .font(.system(size: 16))
                    .frame(width: 20, height: 20)
                    .accessibilityHidden(true)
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
                .frame(width: 40, alignment: .trailing)
        }
    }
}

private struct Lamp: View {
    let color: Color
    let size: CGFloat

    var body: some View {
        Circle().fill(color).frame(width: size, height: size).accessibilityHidden(true)
    }
}

private extension Color {
    /// The app's accent color as it is in the dark, which the Dynamic Island always is.
    static let turn = Color(red: 0.478, green: 0.6, blue: 1)
}

private extension GlanceAttributes.Row.State {
    var color: Color {
        switch self {
        case .needs: .orange
        case .error: .red
        case .turn: .turn
        case .working: .blue
        }
    }
}

private extension GlanceAttributes.ContentState {
    /// What the Dynamic Island has room for: the most urgent kind there is any of.
    var lead: (count: Int, color: Color) {
        if needs > 0 { return (needs, .orange) }
        if turns > 0 { return (turns, .turn) }
        return (working, working > 0 ? .blue : .secondary)
    }
}
