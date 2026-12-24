import SwiftUI
import WidgetKit

/// Queue as a line coming toward you: the one Queue opens on first and largest, the rest behind it
/// under Queue's own headings, each by its emblem in the color of what it waits as, and what's
/// still working as lights further back. What there's no room to draw is counted, and how many
/// there are of each is said under it.
struct QueueLine: View {
    let glance: QueueGlance
    let groups: [QueueGlance.Group]
    /// It says when it was so, in place of how many work, which their lights still show.
    let stale: Bool
    @ScaledMetric(relativeTo: .caption2) private var caption: CGFloat = 11
    /// The Always On display, where nothing glows.
    @Environment(\.isLuminanceReduced) private var dimmed

    /// The size of its words: any larger leaves no room for them side by side.
    private var type: CGFloat { min(caption, 13) }

    /// How far down the line runs: the middle of the largest.
    private static let middle = Laid.front / 2

    var body: some View {
        let height = Laid.front + 3 + ceil(Laid.font(type).lineHeight)
        GeometryReader { room in
            let laid = Laid.fitting(groups, in: room.size.width, type: type, working: glance.working, tail: tail)
            ZStack(alignment: .topLeading) {
                Track(laid: laid, working: glance.working, middle: Self.middle)
                ForEach(Array(laid.marks.enumerated()), id: \.element.id) { i, mark in
                    Group {
                        switch mark.shows {
                        case .bead(let bead): LineBead(bead: bead, size: mark.size, glows: i == 0 && !dimmed)
                        case .more(let n): LineMore(count: n, color: mark.color, size: mark.size)
                        }
                    }
                    .position(x: mark.x, y: Self.middle)
                    // Each in front of the one behind it, and all of the line.
                    .zIndex(Double(laid.marks.count - i))
                    // They come up the line from behind, and leave where they stood.
                    .transition(.asymmetric(insertion: .offset(x: 40).combined(with: .opacity), removal: .scale(scale: 0.5).combined(with: .opacity)))
                }
                ForEach(laid.words) { said($0.count, $0.words, $0.color, laid.type).offset(x: $0.x, y: Laid.front + 3) }
                if groups.isEmpty {
                    Text("Nothing waits on you").font(.system(size: laid.type + 1, weight: .semibold)).offset(y: Laid.front + 3)
                }
                Group {
                    if stale {
                        AsOf(at: glance.at, font: .system(size: laid.type, weight: .medium))
                    } else if glance.working > 0 {
                        said(glance.working, "working", .blue, laid.type)
                    }
                }
                .lineLimit(1)
                .fixedSize()
                .frame(width: room.size.width, alignment: .trailing)
                .offset(y: Laid.front + 3)
            }
        }
        .frame(height: height)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
    }

    private func said(_ count: Int, _ words: String, _ color: Color, _ size: CGFloat) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Laid.space) {
            Text("\(count)")
                .font(.system(size: size + 1, weight: .bold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(color)
                .contentTransition(.numericText(value: Double(count)))
            Text(words).font(.system(size: size, weight: .medium)).foregroundStyle(.secondary)
        }
        .lineLimit(1)
        .fixedSize()
    }

    /// The widest of what goes at its end, for the line to leave room.
    private var tail: String {
        stale ? AsOf.words(glance.at) : glance.working > 0 ? "\(glance.working) working" : ""
    }

    private var spoken: String {
        var says = groups.isEmpty ? ["Nothing waits on you"] : groups.map { "\($0.count) \($0.words)" }
        if glance.working > 0 { says.append("\(glance.working) working") }
        if stale { says.append(AsOf.words(glance.at)) }
        return says.joined(separator: ", ")
    }
}

/// One in the line: its emblem in a ring of the color of what it waits as.
struct LineBead: View {
    let bead: QueueGlance.Bead
    let size: CGFloat
    var glows = false

    var body: some View {
        LineRing(color: bead.state.color, size: size) {
            if let emblem = GlanceEmblem(picture: bead.picture, emoji: bead.emoji, side: size * 0.62) {
                emblem
            } else if bead.state == .review {
                Image(systemName: "arrow.triangle.pull").font(.system(size: size * 0.42, weight: .semibold))
            } else {
                Text(bead.letter ?? "·").font(.system(size: size * 0.46, weight: .bold, design: .rounded))
            }
        }
        .shadow(color: bead.state.color.opacity(glows ? 0.8 : 0), radius: 6)
    }
}

/// How many more there are of a kind than are drawn.
private struct LineMore: View {
    let count: Int
    let color: Color
    let size: CGFloat

    var body: some View {
        LineRing(color: color, size: size) {
            Text("+\(count)")
                .font(.system(size: 11, weight: .bold, design: .rounded))
                .minimumScaleFactor(0.7)
                .lineLimit(1)
                .foregroundStyle(color)
                .padding(.horizontal, 3)
        }
    }
}

/// Filled, so it hides the line and the one behind it.
private struct LineRing<Content: View>: View {
    let color: Color
    let size: CGFloat
    @ViewBuilder let content: Content

    var body: some View {
        content
            .frame(width: size, height: size)
            .background {
                Circle().fill(Color(uiColor: .systemBackground))
                Circle().fill(color.opacity(0.22))
                Circle().strokeBorder(color, lineWidth: max(1.4, size * 0.055))
            }
    }
}

/// The line itself, running from the color of the first to that of what works, and a light on it
/// for each of those.
private struct Track: View {
    let laid: Laid
    let working: Int
    let middle: CGFloat

    var body: some View {
        Canvas { context, size in
            let empty = laid.marks.isEmpty
            var stops = laid.words.map { Gradient.Stop(color: $0.track, location: min(1, $0.x / size.width)) }
            let end: Color = working > 0 ? .blue : (stops.last?.color ?? .gray)
            if empty { stops = [.init(color: end, location: 0)] }
            stops += [.init(color: end, location: min(0.95, laid.end / size.width)), .init(color: end.opacity(0), location: 1)]
            var line = Path()
            line.move(to: CGPoint(x: 1, y: middle))
            line.addLine(to: CGPoint(x: size.width, y: middle))
            context.stroke(line, with: .linearGradient(Gradient(stops: stops), startPoint: .zero, endPoint: CGPoint(x: size.width, y: 0)), style: StrokeStyle(lineWidth: 2.5, lineCap: .round))

            // Abreast where there isn't the room one behind another, and smaller where there are
            // more still, so there's always one for each: once stale, nothing else says how many.
            let start = laid.end + (empty ? 60 : 5), room = size.width - start - 6
            guard working > 0, room > 0 else { return }
            let lanes = room / CGFloat(working) < 7 ? 3 : 1
            let deep = (working + lanes - 1) / lanes
            let apart = min(empty ? 44 : 11, room / CGFloat(deep)), wide = min(5.2, apart * 0.85)
            for i in 0 ..< working {
                let (lane, place) = (i % lanes, i / lanes)
                let at = CGPoint(x: start + CGFloat(place) * apart + (lane == 1 ? apart / 2 : 0), y: middle + (lanes == 1 ? 0 : CGFloat(lane - 1) * 9))
                let near = 1 - 0.55 * Double(place) / Double(deep)
                // The way it came, behind it.
                let from = CGPoint(x: at.x + min(8, apart), y: at.y)
                var way = Path()
                way.move(to: at)
                way.addLine(to: from)
                context.stroke(way, with: .linearGradient(Gradient(colors: [.blue.opacity(0.6 * near), .blue.opacity(0)]), startPoint: at, endPoint: from), lineWidth: wide * 0.6)
                context.fill(Path(ellipseIn: CGRect(x: at.x - wide / 2, y: at.y - wide / 2, width: wide, height: wide)), with: .color(.blue.opacity(near)))
            }
        }
    }
}

/// Where everything in the line goes: apart where there's room, closer where there isn't, and
/// fewer of them drawn, until there's room for the lights and the words at its end.
private struct Laid {
    struct Mark: Identifiable {
        enum Shows { case bead(QueueGlance.Bead), more(Int) }
        let id: String
        let shows: Shows
        let color: Color
        let size: CGFloat
        /// Its middle.
        let x: CGFloat
    }

    struct Words: Identifiable {
        let id: String
        let count: Int
        let words: String
        let color: Color
        /// The line's color from here on.
        let track: Color
        let x: CGFloat
    }

    /// The first of them, and how far apart a count is from its word.
    static let front: CGFloat = 36
    static let space: CGFloat = 3
    private static let gap: CGFloat = 9
    /// The least the lights are given.
    private static let lights: CGFloat = 54

    private(set) var marks: [Mark] = []
    private(set) var words: [Words] = []
    /// Where the last of them ends, and the last of the words.
    private(set) var end: CGFloat = 0
    private var wordsEnd: CGFloat = 0
    let type: CGFloat

    static func font(_ size: CGFloat) -> UIFont { .systemFont(ofSize: size + 1, weight: .bold) }

    static func fitting(_ groups: [QueueGlance.Group], in room: CGFloat, type: CGFloat, working: Int, tail: String) -> Laid {
        var last = Laid(type: type)
        // The words get smaller only once nothing else is left to give, and then, in the narrowest
        // of places, there's only how many.
        for (size, named) in stride(from: type, to: 8.5, by: -0.7).map({ ($0, true) }) + [(type, false)] {
            var places = groups.map(\.first.count)
            while true {
                for close in stride(from: 0.0, through: 1, by: 0.125) {
                    last = Laid(groups, places: places, named: named, type: size, close: close)
                    if last.end + (working > 0 ? lights : 0) <= room, last.wordsEnd + width(tail, size) <= room { return last }
                }
                // One fewer of the kind that has the most, the last of them first. Of a kind with
                // more than one, one is always drawn, beside how many more.
                guard let most = places.max(), most > 2, let at = places.lastIndex(of: most) else { break }
                places[at] -= 1
            }
        }
        return last
    }

    private static func width(_ words: String, _ type: CGFloat) -> CGFloat {
        ceil((words as NSString).size(withAttributes: [.font: font(type)]).width)
    }

    private init(type: CGFloat) { self.type = type }

    private init(_ groups: [QueueGlance.Group], places: [Int], named: Bool, type: CGFloat, close: Double) {
        self.type = type
        for (group, places) in zip(groups, places) where places > 0 {
            let start = max(end, wordsEnd)
            let drawn = group.count > places ? places - 1 : places
            let (size, apart): (CGFloat, CGFloat) = group.kind == .top || group.kind == .needs ? (31, 39) : (26, 31)
            for i in 0 ..< places {
                let mine = marks.isEmpty ? Self.front : size
                let x = i == 0 ? start + mine / 2 : marks[marks.count - 1].x + (marks[marks.count - 1].size - size) / 2 + apart * (1 - 0.42 * close) + (i == drawn ? 7 * close : 0)
                let color = group.color ?? group.first[min(i, group.first.count - 1)].state.color
                marks.append(i < drawn ? Mark(id: group.first[i].id, shows: .bead(group.first[i]), color: color, size: mine, x: x) : Mark(id: "more \(group.kind.rawValue)", shows: .more(group.count - drawn), color: color, size: mine, x: x))
                end = x + mine / 2 + Self.gap
            }
            let name = named ? group.words : ""
            words.append(Words(id: group.kind.rawValue, count: group.count, words: name, color: group.color ?? .primary, track: group.color ?? group.first[0].state.color, x: start + 1))
            wordsEnd = start + 1 + Self.width("\(group.count) \(name)", type) + Self.gap
        }
    }
}

private extension QueueGlance.Group {
    var words: String {
        switch kind {
        case .top: "at top"
        case .needs: count == 1 ? "needs you" : "need you"
        case .reviews: count == 1 ? "review" : "reviews"
        case .turns: "your turn"
        }
    }

    /// None for the ones moved to the top, which wait as anything.
    var color: Color? {
        switch kind {
        case .top: nil
        case .needs: .orange
        case .reviews: .mint
        case .turns: .turn
        }
    }
}
