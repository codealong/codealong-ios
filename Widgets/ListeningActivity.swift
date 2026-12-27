import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

/// A session listening through this phone, or a talk with one or with the queue, for as long as it does:
/// what it's doing, for how long, the last thing said, and Stop; or what a talk is about to do, and
/// Cancel. On the Watch too, at the top of its Smart Stack.
struct ListeningActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: ListeningAttributes.self) { context in
            ListeningCard(context: context)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) { ListeningFace(attributes: context.attributes, side: 38).padding(.leading, 4) }
                DynamicIslandExpandedRegion(.center) { ListeningWords(attributes: context.attributes) }
                DynamicIslandExpandedRegion(.trailing) { StopListeningButton(attributes: context.attributes, side: 38).padding(.trailing, 4) }
                DynamicIslandExpandedRegion(.bottom) { ListeningSaid(state: context.state, since: context.attributes.since).padding(.horizontal, 8) }
            } compactLeading: {
                Image(systemName: context.attributes.symbol).foregroundStyle(.red).accessibilityLabel(context.attributes.what)
            } compactTrailing: {
                ListeningClock(since: context.attributes.since).frame(width: 44)
            } minimal: {
                Image(systemName: context.attributes.symbol).foregroundStyle(.red).accessibilityLabel(context.attributes.what)
            }
            .keylineTint(.red)
        }
        .supplementalActivityFamilies([.small])
    }
}

/// Run in the app alone (LiveStatus.swift has its own), where iOS runs `StopListening`.
enum ListeningStopper {
    @MainActor static func run(_ since: Date?) async {}
    @MainActor static func stop(act: String, since: Date) {}
}

private struct ListeningCard: View {
    let context: ActivityViewContext<ListeningAttributes>
    @Environment(\.activityFamily) private var family

    var body: some View {
        if family == .small {
            HStack(spacing: 8) {
                if let act = context.state.acts?.first {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(act.label).font(.system(size: 13, weight: .semibold)).lineLimit(2)
                        ActBar(act: act)
                    }
                    Spacer(minLength: 0)
                    StopActButton(act: act, since: context.attributes.since)
                } else {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(context.attributes.what).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                        Text(context.state.problem ?? context.attributes.title).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                        ListeningClock(since: context.attributes.since).font(.system(size: 13, weight: .semibold, design: .rounded))
                    }
                    Spacer(minLength: 0)
                    StopListeningButton(attributes: context.attributes, side: 34)
                }
            }
            .padding(.horizontal, 12)
        } else {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 11) {
                    ListeningFace(attributes: context.attributes, side: 40)
                    ListeningWords(attributes: context.attributes)
                    // A clock that counts asks for all the room there is.
                    ListeningClock(since: context.attributes.since).font(.system(.title3, design: .rounded, weight: .semibold)).frame(width: 74, alignment: .trailing)
                    StopListeningButton(attributes: context.attributes, side: 40)
                }
                ListeningSaid(state: context.state, since: context.attributes.since)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 13)
            .modifier(OnGlass())
        }
    }
}

private struct ListeningFace: View {
    let attributes: ListeningAttributes
    let side: CGFloat

    var body: some View {
        Group {
            if let picture = attributes.picture.flatMap(GlancePictures.image) {
                Image(uiImage: picture).resizable().scaledToFit().frame(width: side * 0.58, height: side * 0.58)
            } else if let emoji = attributes.emoji { Text(emoji).font(.system(size: side * 0.5)) } else { Image(systemName: attributes.symbol).font(.system(size: side * 0.42, weight: .semibold)).foregroundStyle(.red) }
        }
        .frame(width: side, height: side)
        .background(.red.opacity(0.18), in: .circle)
        .overlay { Circle().strokeBorder(.red, lineWidth: 2) }
        .accessibilityHidden(true)
    }
}

private struct ListeningWords: View {
    let attributes: ListeningAttributes

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(attributes.what).font(.headline).lineLimit(1)
            Text(attributes.title).font(.subheadline).foregroundStyle(Lesser()).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct ListeningSaid: View {
    let state: ListeningAttributes.ContentState
    let since: Date

    var body: some View {
        if let acts = state.acts, !acts.isEmpty {
            // iOS cuts the card off past 160 points: two have a line each.
            VStack(spacing: 6) {
                ForEach(acts, id: \.id) { act in
                    HStack(spacing: 11) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(act.label).font(.subheadline.weight(.semibold)).lineLimit(acts.count > 1 ? 1 : 2)
                            ActBar(act: act)
                        }
                        StopActButton(act: act, since: since)
                    }
                }
            }
        } else if let problem = state.problem {
            Label(problem, systemImage: "microphone.slash").font(.subheadline).foregroundStyle(.orange).lineLimit(2)
        } else if !state.said.isEmpty {
            Text(state.said).font(.subheadline).foregroundStyle(Lesser()).lineLimit(2).frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// The time you have to stop an act, filling by itself; still while you speak.
private struct ActBar: View {
    let act: ListeningAttributes.Act

    var body: some View {
        Group {
            if let held = act.held {
                ProgressView(value: min(1, max(0, held)))
            } else {
                ProgressView(timerInterval: act.began...max(act.began.addingTimeInterval(0.1), act.ends), countsDown: false) { EmptyView() } currentValueLabel: { EmptyView() }
            }
        }
        .progressViewStyle(.linear)
        .tint(.orange)
        .accessibilityLabel("Time left to cancel")
    }
}

private struct StopActButton: View {
    let act: ListeningAttributes.Act
    let since: Date

    var body: some View {
        Button(intent: StopAct(act: act.id, since: since)) {
            Text("Cancel").font(.subheadline.weight(.semibold)).padding(.horizontal, 14).padding(.vertical, 6).background(.orange.opacity(0.3), in: .capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Cancel: \(act.label)")
    }
}

/// Counts up by itself, with nothing sent.
private struct ListeningClock: View {
    let since: Date

    var body: some View {
        Text(timerInterval: since...since.addingTimeInterval(8 * 60 * 60), countsDown: false)
            .monospacedDigit()
            .foregroundStyle(.red)
            .lineLimit(1)
            .multilineTextAlignment(.trailing)
            .accessibilityLabel("Listening for")
    }
}

private extension ListeningAttributes {
    var symbol: String { call == true ? "waveform" : "mic.fill" }
}

private struct StopListeningButton: View {
    let attributes: ListeningAttributes
    let side: CGFloat

    var body: some View {
        Button(intent: StopListening(since: attributes.since)) {
            Image(systemName: attributes.call == true ? "xmark" : "stop.fill")
                .font(.system(size: side * 0.36, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: side, height: side)
                .background(.red, in: .circle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(attributes.call == true ? "End talk" : "Stop listening")
    }
}
