import AppIntents
import SwiftUI
import WidgetKit

/// The way into the Watch app: on a watch face and in the Smart Stack, in Control Center and on the
/// Action button. What waits on you is on the iPhone's Live Activity, which the Smart Stack shows.
@main
struct CodealongWatchWidgets: WidgetBundle {
    var body: some Widget {
        TalkWidget()
        TalkControl()
    }
}

struct TalkControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "dev.codealong.watch.talk") {
            ControlWidgetButton(action: OpenTalk()) { Label("Talk to Codealong", systemImage: "mic.fill") }
        }
        .displayName("Talk to Codealong")
        .description("Opens Codealong to talk to a session, a bot or a new session.")
    }
}

/// It says nothing that could go out of date: a tap opens the app, as any on a watch face does.
struct TalkWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "dev.codealong.watch.face", provider: Always()) { _ in TalkFace().containerBackground(.clear, for: .widget) }
            .configurationDisplayName("Talk")
            .description("Opens Codealong to talk to a session, a bot or a new session.")
            .supportedFamilies([.accessoryCircular, .accessoryCorner, .accessoryInline, .accessoryRectangular])
    }
}

private struct Always: TimelineProvider {
    struct Entry: TimelineEntry { let date: Date }
    func placeholder(in context: Context) -> Entry { Entry(date: .now) }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) { completion(Entry(date: .now)) }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) { completion(Timeline(entries: [Entry(date: .now)], policy: .never)) }
}

private struct TalkFace: View {
    @Environment(\.widgetFamily) private var family

    var body: some View {
        switch family {
        case .accessoryInline: Label("Talk to Codealong", systemImage: "mic.fill")
        case .accessoryRectangular:
            HStack(spacing: 8) {
                Image(systemName: "mic.fill").font(.title3).widgetAccentable()
                VStack(alignment: .leading) {
                    Text("Codealong").font(.headline)
                    Text("Talk to a session").font(.footnote).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
        case .accessoryCorner: Image(systemName: "mic.fill").font(.title2).widgetAccentable().widgetLabel("Codealong")
        default:
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "mic.fill").font(.title2).widgetAccentable()
            }
        }
    }
}
