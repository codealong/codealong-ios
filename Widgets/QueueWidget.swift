import AppIntents
import SwiftUI
import WidgetKit

/// What waits in Queue on the Home Screen, in StandBy and among the lock screen's widgets: the
/// last glance the app had, saying when that was, since a widget is told nothing while the app is
/// closed.
struct QueueWidget: Widget {
    /// The app asks for this kind to be drawn again (`LiveStatus`).
    static let kind = "queue"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: Self.kind, provider: QueueTimeline()) { entry in
            QueueWidgetView(glance: entry.glance)
                .containerBackground(.background, for: .widget)
                .widgetURL(Links.queue)
        }
        .configurationDisplayName("Queue")
        .description("What waits on you, and what’s working.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .accessoryCircular, .accessoryRectangular, .accessoryInline])
    }
}

struct QueueEntry: TimelineEntry {
    let date: Date
    /// None until the app has been opened with a Mac linked.
    let glance: QueueGlance?
}

struct QueueTimeline: TimelineProvider {
    func placeholder(in context: Context) -> QueueEntry { QueueEntry(date: .now, glance: .sample) }

    func getSnapshot(in context: Context, completion: @escaping (QueueEntry) -> Void) {
        completion(QueueEntry(date: .now, glance: KeptGlance.read() ?? (context.isPreview ? .sample : nil)))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<QueueEntry>) -> Void) {
        completion(Timeline(entries: [QueueEntry(date: .now, glance: KeptGlance.read())], policy: .never))
    }
}

private struct QueueWidgetView: View {
    let glance: QueueGlance?
    @Environment(\.widgetFamily) private var family

    var body: some View {
        if let glance {
            switch family {
            case .accessoryCircular: Circular(glance: glance)
            case .accessoryRectangular: Rectangular(glance: glance)
            case .accessoryInline: Inline(glance: glance)
            case .systemSmall: SmallSquare(glance: glance)
            default: Listed(glance: glance, rows: family == .systemLarge ? 8 : 3)
            }
        } else {
            Text(family == .accessoryInline || family == .accessoryCircular ? "Codealong" : "Open Codealong to see your queue here")
                .font(.footnote)
                .multilineTextAlignment(.center)
        }
    }
}

private struct SmallSquare: View {
    let glance: QueueGlance

    var body: some View {
        let lead = glance.lead
        VStack(alignment: .leading, spacing: 0) {
            Text("\(lead.count)")
                .font(.system(size: 46, weight: .bold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(lead.color)
                .minimumScaleFactor(0.6)
                .widgetAccentable()
            Text(lead.words).font(.subheadline.weight(.semibold))
            Spacer(minLength: 6)
            // Which kinds they are, where there's more than one to tell apart.
            HStack(spacing: 8) {
                ForEach(GlanceKind.all(glance)) { kind in
                    HStack(spacing: 3) {
                        Lamp(color: kind.color, size: 7)
                        Text("\(kind.count)").font(.caption.weight(.medium)).monospacedDigit()
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("\(kind.count) \(kind.words)")
                }
            }
            .padding(.bottom, 3)
            AsOf(at: glance.at)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }
}

/// The counts over the first of them by name, each opening its page.
private struct Listed: View {
    let glance: QueueGlance
    let rows: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            Counts(glance: glance)
            VStack(spacing: 8) {
                ForEach(glance.rows.prefix(rows)) { row in
                    if let link = row.link {
                        Link(destination: link) { GlanceLine(row: row) }
                    } else {
                        GlanceLine(row: row)
                    }
                }
            }
            Spacer(minLength: 0)
            AsOf(at: glance.at)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }
}

private struct Circular: View {
    let glance: QueueGlance

    var body: some View {
        ZStack {
            AccessoryWidgetBackground()
            VStack(spacing: -1) {
                Image(systemName: glance.lead.symbol).font(.system(size: 12, weight: .semibold))
                Text("\(glance.lead.count)")
                    .font(.system(size: 22, weight: .bold, design: .rounded))
                    .monospacedDigit()
                    .minimumScaleFactor(0.6)
            }
            .widgetAccentable()
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(glance.lead.count) \(glance.lead.words)")
    }
}

private struct Rectangular: View {
    let glance: QueueGlance

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Label("\(glance.lead.count) \(glance.lead.words)", systemImage: glance.lead.symbol)
                .font(.headline)
                .widgetAccentable()
            if let first = glance.rows.first {
                Text(first.title).font(.subheadline).lineLimit(1)
            }
            AsOf(at: glance.at)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct Inline: View {
    let glance: QueueGlance

    var body: some View {
        Label("\(glance.lead.count) \(glance.lead.words)", systemImage: glance.lead.symbol)
    }
}

/// Opens Queue from Control Center, the lock screen's corners or the Action button.
struct QueueControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "queue.open") {
            ControlWidgetButton(action: OpenQueue()) {
                Label("Queue", systemImage: "tray.full.fill")
            }
        }
        .displayName("Queue")
        .description("Opens Codealong on what waits on you.")
    }
}

/// Talks with the queue from the same places.
struct TalkControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        // By the name it had as Hands-free, so one you've put somewhere stays there.
        StaticControlConfiguration(kind: "queue.handsfree") {
            ControlWidgetButton(action: TalkWithQueue()) {
                Label("Talk", systemImage: "waveform")
            }
        }
        .displayName("Talk with your queue")
        .description("Goes through what waits on you out loud, and does what you say.")
    }
}

private extension QueueGlance {
    /// What the widget gallery shows before there's a glance of yours.
    static let sample = QueueGlance(needs: 2, turns: 1, working: 3, rows: [
        Row(key: "a", title: "Offline maps", emoji: "🗺️", state: .needs, since: .now.addingTimeInterval(-12 * 60)),
        Row(key: "b", title: "Trip sharing", emoji: "🎒", state: .needs, since: .now.addingTimeInterval(-4 * 60)),
        Row(key: "c", title: "Search index", emoji: "🔎", state: .turn, since: .now.addingTimeInterval(-26 * 60)),
    ], at: .now)
}
