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
/// Live Activities besides (the Watch, CarPlay): how much waits in Queue by kind, and how many
/// work, over the first few by name. A tap opens Queue.
struct GlanceActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: GlanceAttributes.self) { context in
            ActivityView(glance: context.state, stale: context.isStale || context.state.letGo)
                .widgetURL(Links.queue)
        } dynamicIsland: { context in
            let lead = context.state.lead
            return DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) {
                    LockScreen(glance: context.state, stale: context.isStale || context.state.letGo)
                        .padding(.horizontal, 4)
                }
            } compactLeading: {
                Image(systemName: lead.symbol)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(lead.color)
                    .padding(.leading, 3)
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
            LockScreen(glance: glance, stale: stale)
                .padding(.horizontal, 16)
                .padding(.vertical, 14)
        }
    }
}

private struct LockScreen: View {
    let glance: QueueGlance
    let stale: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Counts(glance: glance)
            if !glance.rows.isEmpty {
                VStack(spacing: 7) { ForEach(glance.rows.prefix(GlanceAttributes.rows)) { GlanceLine(row: $0) } }
            }
            // No Mac has said anything since: what's above is how it stood then.
            if stale { AsOf(at: glance.at) }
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
