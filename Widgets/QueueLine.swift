import SwiftUI
import WidgetKit

/// Queue as a line coming toward you: the one Queue opens on first and largest, the rest behind it
/// under Queue's own headings, each by its emblem in the color of what it waits as, and what's
/// still working as lights further back. What there's no room to draw is counted, and how many
/// there are of each is said under it.
struct QueueLine: View {
    let glance: QueueGlance
    let groups: [QueueGlance.Group]
    /// As things were, it says when, in place of how many work, which their lights still show.
    let stands: Stands
    var size = LineSize.card
    @ScaledMetric(relativeTo: .caption2) private var caption: CGFloat = 11
    /// The Always On display, where nothing glows.
    @Environment(\.isLuminanceReduced) private var dimmed

    /// The size of its words: any larger leaves no room for them side by side.
    private var type: CGFloat { min(size == .wrist ? caption + 1 : caption, 13) }

    /// How far down the line runs: the middle of the largest.
    private var middle: CGFloat { size.front / 2 }

    var body: some View {
        let under = size.front + 3
        GeometryReader { room in
            let laid = Laid.fitting(groups, in: room.size.width, size: size, type: type, working: glance.working, nothing: nothing, tail: tailWidth)
            ZStack(alignment: .topLeading) {
                Track(laid: laid, working: glance.working, middle: middle)
                ForEach(Array(laid.marks.enumerated()), id: \.element.id) { i, mark in
                    Group {
                        switch mark.shows {
                        case .bead(let bead): LineBead(bead: bead, size: mark.size, glows: i == 0 && !dimmed)
                        case .more(let n): LineMore(count: n, color: mark.color, size: mark.size)
                        }
                    }
                    .position(x: mark.x, y: middle)
                    // Each in front of the one behind it, and all of the line.
                    .zIndex(Double(laid.marks.count - i))
                    // They come up the line from behind, and leave where they stood.
                    .transition(.asymmetric(insertion: .offset(x: 40).combined(with: .opacity), removal: .scale(scale: 0.5).combined(with: .opacity)))
                }
                ForEach(laid.words) { said($0.count, $0.words, $0.color, laid.type).offset(x: $0.x, y: under) }
                if groups.isEmpty {
                    Text(nothing).font(.system(size: laid.type + 1, weight: .semibold)).offset(y: under)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(spoken)
            tail(laid)
                .lineLimit(1)
                .fixedSize()
                .frame(width: room.size.width, height: under + Laid.height(laid.type), alignment: .bottomTrailing)
        }
        .frame(height: under + Laid.height(type))
    }

    private var nothing: String { size == .wrist ? "Nothing waits" : "Nothing waits on you" }

    /// What goes at its end: how many work, or when it was so and Refresh.
    @ViewBuilder private func tail(_ laid: Laid) -> some View {
        let words = tailWords(laid.tail)
        switch stands {
        case .now: if glance.working > 0 { said(glance.working, words, .blue, laid.type).accessibilityHidden(true) }
        case .before: Again(at: glance.at, words: words, type: laid.type)
        case .asking, .noAnswer:
            Group {
                if words.isEmpty { Image(systemName: Self.noAnswer) } else { Text(words) }
            }
            .font(.system(size: laid.type, weight: .medium))
            .foregroundStyle(Lesser())
            .accessibilityLabel(stands == .asking ? "Asking your Macs" : "No Mac answered")
        }
    }

    /// Says no Mac answered where there's no room for words.
    private static let noAnswer = "wifi.slash"

    /// Its words, fewer where there's less room. The arrow beside a time says as much as "As of".
    private func tailWords(_ tail: Laid.Tail) -> String {
        let whole = tail == .whole && size == .card
        return switch stands {
        case .now: tail == .whole || size == .card ? "working" : ""
        case .before: whole ? AsOf.words(glance.at) : tail == .least ? "" : AsOf.time(glance.at)
        case .asking: whole ? "Asking your Macs…" : tail == .least ? "…" : "Asking…"
        case .noAnswer: whole ? "No Mac answered" : tail == .least ? "" : "No answer"
        }
    }

    /// How wide that is, in letters of a size, for the line to leave room.
    private func tailWidth(_ tail: Laid.Tail, _ type: CGFloat) -> CGFloat {
        let words = tailWords(tail)
        return switch stands {
        case .now: glance.working > 0 ? Laid.width(glance.working, words, type) : 0
        case .before: Laid.width(words, type) + Again.beside(type)
        case .asking, .noAnswer: words.isEmpty ? type * 1.5 : Laid.width(words, type)
        }
    }

    private func said(_ count: Int, _ words: String, _ color: Color, _ size: CGFloat) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Laid.space) {
            Text("\(count)")
                .font(.system(size: size + 1, weight: .bold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(color)
                .contentTransition(.numericText(value: Double(count)))
            if !words.isEmpty { Text(words).font(.system(size: size, weight: .medium)).foregroundStyle(Lesser()) }
        }
        .lineLimit(1)
        .fixedSize()
    }

    private var spoken: String {
        var says = groups.isEmpty ? ["Nothing waits on you"] : groups.map { "\($0.count) \($0.words)" }
        if glance.working > 0 { says.append("\(glance.working) working") }
        return says.joined(separator: ", ")
    }
}

/// When it was so, and a press that asks the Macs again (`RefreshGlance`): over the lights above it
/// too, for a finger to find.
private struct Again: View {
    let at: Date
    let words: String
    let type: CGFloat

    private static let gap: CGFloat = 3, side: CGFloat = 7

    /// How much wider it is than its words.
    static func beside(_ type: CGFloat) -> CGFloat { type + gap + 2 * side }

    var body: some View {
        Button(intent: RefreshGlance()) {
            HStack(spacing: Self.gap) {
                if !words.isEmpty { Text(words).font(.system(size: type, weight: .medium)) }
                Image(systemName: "arrow.clockwise").font(.system(size: type - 1, weight: .bold)).frame(width: type)
            }
            .foregroundStyle(Lesser())
            .padding(.horizontal, Self.side)
            .background { Capsule().fill(.primary.opacity(0.14)).padding(.vertical, -3) }
            .padding(.top, 28)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Refresh")
        .accessibilityValue(AsOf.words(at))
    }
}

/// How large the line is: on the phone, and on the Watch, where there's half the room.
struct LineSize: Equatable {
    /// The first of them.
    let front: CGFloat
    /// The rest that need you, or were moved to the top, and any others: how large, and how far
    /// apart where there's room.
    let near: (size: CGFloat, apart: CGFloat), far: (size: CGFloat, apart: CGFloat)
    /// Between one kind and the next, and how far one may go behind the other where there's no room.
    let gap: CGFloat, behind: CGFloat
    /// The fewest drawn of a kind that has more. With two, the second says how many more; the
    /// count under them does too.
    let least: Int
    /// The least the lights are given.
    let lights: CGFloat

    static let card = LineSize(front: 36, near: (31, 39), far: (26, 31), gap: 9, behind: 0, least: 2, lights: 54)
    static let wrist = LineSize(front: 34, near: (27, 33), far: (24, 28), gap: 5, behind: 9, least: 1, lights: 26)

    /// The card's, with more kinds than it has room for.
    fileprivate static let crowded = LineSize(front: 36, near: (31, 39), far: (26, 31), gap: 6, behind: 9, least: 1, lights: 40)

    static func == (a: LineSize, b: LineSize) -> Bool { a.front == b.front }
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
            } else if let sign = bead.state.sign {
                Image(systemName: sign.symbol).font(.system(size: size * 0.42, weight: .semibold))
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

    /// How far apart a count is from its word.
    static let space: CGFloat = 3

    /// Which of the kinds are named, and not only counted.
    enum Named { case all, first, none }
    /// How much of what goes at the end is said.
    enum Tail { case whole, short, least }

    private(set) var marks: [Mark] = []
    private(set) var words: [Words] = []
    /// Where the last of them ends, and the last of the words.
    private(set) var end: CGFloat = 0
    private var wordsEnd: CGFloat = 0
    let type: CGFloat
    private(set) var tail = Tail.whole

    static func font(_ size: CGFloat) -> UIFont { .systemFont(ofSize: size + 1, weight: .bold) }
    static func height(_ type: CGFloat) -> CGFloat { ceil(font(type).lineHeight) }

    static func fitting(_ groups: [QueueGlance.Group], in room: CGFloat, size: LineSize, type: CGFloat, working: Int, nothing: String, tail: (Tail, CGFloat) -> CGFloat) -> Laid {
        var last = Laid(type: type)
        for (size, type, named, end) in ways(size, type) {
            let ending = tail(end, type)
            var places = groups.map(\.first.count)
            while true {
                for close in stride(from: 0.0, through: 1, by: 0.125) {
                    last = Laid(groups, places: places, named: named, size: size, type: type, close: close)
                    last.tail = end
                    if groups.isEmpty { last.wordsEnd = width(nothing, type) + size.gap }
                    if last.end + (working > 0 ? size.lights : 0) <= room, last.wordsEnd + ending <= room { return last }
                }
                // One fewer of the kind that has the most, the last of them first.
                guard let most = places.max(), most > size.least, let at = places.lastIndex(of: most) else { break }
                places[at] -= 1
            }
        }
        // More kinds than the smallest Watch has room for: the last, the least urgent, go undrawn.
        return groups.count > 1 ? fitting(Array(groups.dropLast()), in: room, size: size, type: type, working: working, nothing: nothing, tail: tail) : last
    }

    /// The words get smaller only once nothing else is left to give, and then, in the narrowest of
    /// places, there's only how many. The Watch is one to begin with: there the first kind keeps
    /// its name, rather than all of them in letters too small to read at the wrist.
    /// On the phone, with more kinds than it has room for, it goes as on the Watch: one of each, and
    /// closer.
    private static func ways(_ size: LineSize, _ type: CGFloat) -> [(LineSize, CGFloat, Named, Tail)] {
        let crowded: [(CGFloat, Named, Tail)] = [(type, .first, .short), (type, .none, .short), (type - 2, .none, .short), (type - 2, .none, .least)]
        if size == .wrist {
            return [(type, .all, .whole), (type, .first, .short), (type - 1, .first, .short), (type, .none, .short), (type - 1, .none, .short), (type - 2, .none, .short), (type, .none, .least), (type - 2, .none, .least)].map { (size, $0, $1, $2) }
        }
        let smaller = Array(stride(from: type, to: 8.5, by: -0.7))
        return (smaller.map { ($0, .all, .whole) } + smaller.map { ($0, .all, .short) } + [(type, .none, .whole)]).map { (size, $0, $1, $2) } + crowded.map { (.crowded, $0, $1, $2) }
    }

    /// How wide a count and its word are, or the count alone.
    static func width(_ count: Int, _ words: String, _ type: CGFloat) -> CGFloat {
        width(words.isEmpty ? "\(count)" : "\(count) \(words)", type)
    }

    static func width(_ words: String, _ type: CGFloat) -> CGFloat {
        ceil((words as NSString).size(withAttributes: [.font: font(type)]).width)
    }

    private init(type: CGFloat) { self.type = type }

    private init(_ groups: [QueueGlance.Group], places: [Int], named: Named, size: LineSize, type: CGFloat, close: Double) {
        self.type = type
        for (group, places) in zip(groups, places) where places > 0 {
            let start = max(end, wordsEnd)
            let drawn = group.count > places && places > 1 ? places - 1 : places
            let (side, apart) = group.kind == .top || group.kind == .needs ? size.near : size.far
            for i in 0 ..< places {
                let mine = marks.isEmpty ? size.front : side
                let x = i == 0 ? start + mine / 2 : marks[marks.count - 1].x + (marks[marks.count - 1].size - side) / 2 + apart * (1 - 0.42 * close) + (i == drawn ? 7 * close : 0)
                let color = group.color ?? group.first[min(i, group.first.count - 1)].state.color
                marks.append(i < drawn ? Mark(id: group.first[i].id, shows: .bead(group.first[i]), color: color, size: mine, x: x) : Mark(id: "more \(group.kind.rawValue)", shows: .more(group.count - drawn), color: color, size: mine, x: x))
                end = x + mine / 2 + size.gap - size.behind * close
            }
            let name = named == .all || (named == .first && words.isEmpty) ? group.words : ""
            words.append(Words(id: group.kind.rawValue, count: group.count, words: name, color: group.color ?? .primary, track: group.color ?? group.first[0].state.color, x: start + 1))
            wordsEnd = start + 1 + Self.width(group.count, name, type) + size.gap
        }
    }
}

private extension QueueGlance.Group {
    var words: String {
        switch kind {
        case .top: "at top"
        case .needs: count == 1 ? "needs you" : "need you"
        case .reviews, .firstReviews: count == 1 ? "review" : "reviews"
        case .merges: "to merge"
        case .due: "due"
        case .turns: "your turn"
        }
    }

    /// None for the ones moved to the top, which wait as anything.
    var color: Color? {
        switch kind {
        case .top: nil
        case .needs: .orange
        case .reviews, .firstReviews: .mint
        case .merges: .green
        case .due: .pink
        case .turns: .turn
        }
    }
}
