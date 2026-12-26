import ActivityKit
import SwiftUI
import WidgetKit

@main
struct CodealongWidgets: WidgetBundle {
    var body: some Widget {
        ListeningActivity()
        GlanceActivity()
        QueueWidget()
        QueueControl()
        HandsFreeControl()
    }
}

/// Your sessions on the lock screen and in the Dynamic Island, and where iOS shows the phone's
/// Live Activities besides (the Watch, CarPlay): what waits in Queue in a line (`QueueLine`), and
/// what works behind it, over the first few by name. A tap opens Queue, and once it's as things
/// were a while ago, there's a button that asks the Macs again (`RefreshGlance`).
struct GlanceActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: GlanceAttributes.self) { context in
            ActivityView(glance: context.state, stands: Stands(context))
                .widgetURL(Links.queue)
        } dynamicIsland: { context in
            let lead = context.state.lead
            return DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) {
                    // The camera takes a row's height from it.
                    LockScreen(glance: context.state, stands: Stands(context), rows: 2)
                        // In from its corners, which are rounder than the lock screen's.
                        .padding(.horizontal, 10)
                }
            } compactLeading: {
                // The one Queue opens on, or nothing waits.
                Group {
                    if let first = context.state.line?.first?.first.first {
                        LineBead(bead: first, size: 24)
                    } else {
                        Image(systemName: lead.symbol)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(lead.color)
                            .padding(.leading, 3)
                    }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(lead.words)
            } compactTrailing: {
                LeadCount(glance: context.state).padding(.trailing, 4)
            } minimal: {
                LeadCount(glance: context.state)
            }
            .widgetURL(Links.queue)
            .keylineTint(lead.color)
        }
        .supplementalActivityFamilies([.small])
    }
}

/// How what's shown stands: as things are, or as they were, and then how asking the Macs goes.
enum Stands: Equatable {
    case now, before, asking, noAnswer

    init(_ context: ActivityViewContext<GlanceAttributes>) {
        // Out of date while it asks, the app was ended before it could say how that went.
        self = switch context.state.refreshing {
        case .asking where !context.isStale: .asking
        case .noAnswer where !context.isStale: .noAnswer
        default: context.isStale || context.state.letGo ? .before : .now
        }
    }
}

/// Run in the app alone (LiveStatus.swift has its own), where iOS runs `RefreshGlance`.
enum GlanceRefresher {
    @MainActor static func run() async {}
}

private struct LeadCount: View {
    let glance: QueueGlance

    var body: some View {
        let lead = glance.lead
        Text("\(lead.count)")
            .font(.system(.body, design: .rounded, weight: .semibold))
            .monospacedDigit()
            .foregroundStyle(lead.color)
            .contentTransition(.numericText(value: Double(lead.count)))
    }
}

private struct ActivityView: View {
    let glance: QueueGlance
    let stands: Stands
    @Environment(\.activityFamily) private var family

    var body: some View {
        if family == .small {
            Small(glance: glance, stands: stands)
        } else {
            LockScreen(glance: glance, stands: stands, rows: GlanceAttributes.rows)
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .modifier(OnGlass())
        }
    }
}

private struct LockScreen: View {
    let glance: QueueGlance
    let stands: Stands
    /// How many it names, at the usual size of text.
    let rows: Int
    @Environment(\.dynamicTypeSize) private var type

    /// iOS cuts it off past 160 points: larger text has room for fewer.
    private var fit: Int { type.isAccessibilitySize ? 1 : type > .large ? min(rows, 2) : rows }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let line = glance.line {
                QueueLine(glance: glance, groups: line, stands: stands)
            } else {
                // One started by a build before the line.
                Counts(glance: glance)
            }
            if !glance.rows.isEmpty {
                VStack(spacing: 6) { ForEach(glance.rows.prefix(fit)) { GlanceLine(row: $0) } }
            }
            // The line says it itself.
            if stands != .now, glance.line == nil { AsOf(at: glance.at) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// On the Watch and in CarPlay: the line alone, closer together.
struct Small: View {
    let glance: QueueGlance
    let stands: Stands

    var body: some View {
        if let line = glance.line {
            QueueLine(glance: glance, groups: line, stands: stands, size: .wrist).padding(.horizontal, 12)
        } else {
            // One started by a build before the line.
            let lead = glance.lead
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 5) {
                    Text("\(lead.count)")
                        .font(.system(.title2, design: .rounded, weight: .bold))
                        .monospacedDigit()
                        .foregroundStyle(lead.color)
                    Text(lead.words).font(.footnote.weight(.medium))
                }
                if stands != .now { AsOf(at: glance.at) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
        }
    }
}

/// iOS's own glass, with your wallpaper through it: iOS lays it under a card whose background lets
/// some through, and near black (or white) under one that has none of its own. (`glassEffect` in a
/// Live Activity leaves the card blank.) It's shaded, and the lesser words on it are stronger
/// (`Lesser`), to read over any wallpaper.
struct OnGlass: ViewModifier {
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceTransparency) private var solid
    /// Filling the screen in StandBy, where iOS's own blends into the phone.
    @Environment(\.isActivityFullscreen) private var fullscreen

    func body(content: Content) -> some View {
        // By the scheme it's drawn in, not a color that goes by it: iOS 27 can take such a tint
        // for the light one while what's on it is drawn for the dark.
        let (ink, shade): (Color, Color) = scheme == .dark ? (.white, .black) : (.black, .white)
        if solid || fullscreen {
            content
        } else {
            content
                .environment(\.onGlass, true)
                .activityBackgroundTint(shade.opacity(0.45))
                // What iOS puts on it itself: whether to allow it, and the button that clears it.
                .activitySystemActionForegroundColor(ink)
        }
    }
}
