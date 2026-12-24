import ActivityKit
import SwiftUI
import WidgetKit

@main
struct CodealongWidgets: WidgetBundle {
    var body: some Widget {
        GlanceActivity()
        QueueWidget()
        QueueControl()
        HandsFreeControl()
    }
}

/// Your sessions on the lock screen and in the Dynamic Island, and where iOS shows the phone's
/// Live Activities besides (the Watch, CarPlay): what waits in Queue in a line (`QueueLine`), and
/// what works behind it, over the first few by name. A tap opens Queue.
struct GlanceActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: GlanceAttributes.self) { context in
            ActivityView(glance: context.state, stale: context.isStale || context.state.letGo)
                .widgetURL(Links.queue)
        } dynamicIsland: { context in
            let lead = context.state.lead
            return DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) {
                    // The camera takes a row's height from it.
                    LockScreen(glance: context.state, stale: context.isStale || context.state.letGo, rows: 2)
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
    let stale: Bool
    @Environment(\.activityFamily) private var family

    var body: some View {
        if family == .small {
            Small(glance: glance, stale: stale).padding(10)
        } else {
            LockScreen(glance: glance, stale: stale, rows: GlanceAttributes.rows)
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .modifier(OnGlass())
        }
    }
}

private struct LockScreen: View {
    let glance: QueueGlance
    /// No Mac has said anything since: it's how things stood then, and says when.
    let stale: Bool
    /// How many it names, at the usual size of text.
    let rows: Int
    @Environment(\.dynamicTypeSize) private var type

    /// iOS cuts it off past 160 points: larger text has room for fewer.
    private var fit: Int { type.isAccessibilitySize ? 1 : type > .large ? min(rows, 2) : rows }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let line = glance.line {
                QueueLine(glance: glance, groups: line, stale: stale)
            } else {
                // One started by a build before the line.
                Counts(glance: glance)
            }
            if !glance.rows.isEmpty {
                VStack(spacing: 6) { ForEach(glance.rows.prefix(fit)) { GlanceLine(row: $0) } }
            }
            // The line says it itself.
            if stale, glance.line == nil { AsOf(at: glance.at) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// On the Watch and in CarPlay: how much waits, and what's first.
private struct Small: View {
    let glance: QueueGlance
    let stale: Bool

    var body: some View {
        let lead = glance.lead
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 5) {
                Text("\(lead.count)")
                    .font(.system(.title2, design: .rounded, weight: .bold))
                    .monospacedDigit()
                    .foregroundStyle(lead.color)
                Text(lead.words).font(.footnote.weight(.medium))
                Spacer(minLength: 0)
            }
            if stale {
                AsOf(at: glance.at)
            } else if let first = glance.rows.first {
                Text(first.title).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }
}

/// iOS's own glass, with your wallpaper through it: iOS lays it under a card whose background lets
/// some through, and near black (or white) under one that has none of its own. (`glassEffect` in a
/// Live Activity leaves the card blank.) It's shaded, and the lesser words on it are stronger
/// (`Lesser`), to read over any wallpaper.
private struct OnGlass: ViewModifier {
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
