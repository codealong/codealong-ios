import SwiftUI

/// The end of what waits on you: going on from the last of it comes here, by a swipe, Finish over
/// the box, ⌘] or Send and finish, as the Mac's waiting window says nothing waits once you're
/// through. It says how the last one went, as the screen gone on to always does, and how many
/// sessions are at work. It isn't the end for long: what comes to wait on you while it's open is
/// offered over its foot, and a swipe or a tap goes on to it, as on any page. The one you went on
/// from to it isn't offered straight back (`Store.atEnd`): marked seen, it still waits until its
/// Mac has that, and skipped, it would come round at once. Swiping back goes to it.
struct EndView: View {
    /// Its key in the list's path, which no session's (`@<Mac>:<key>`) or PR's (`pr:`) can be.
    nonisolated static let key = "end"
    /// Shows another page in this one's place.
    var go: (String) -> Void = { _ in }
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// The inbox's project: what's offered stays in it.
    @AppStorage("project") private var project = ""
    /// How the page gone on from went, and what a swipe did to it once its Mac answered: said until
    /// something waits again, as the Mac's queue says it at the end, since nothing else here reads
    /// as the one it's about.
    @State private var outcomes: [Outcome] = []
    @State private var swipe = Swipe()
    /// The check has drawn in: it draws as the page takes the swipe's place.
    @State private var drawn = false

    /// The page you went on from to this one, or before it, while it's still listed.
    private var before: Waiting? { store.previous(of: Self.key) }
    /// What's come to wait on you since, the next first.
    private var offer: [Waiting] { store.atEnd(project: project) }

    var body: some View {
        Paged(swipe: swipe, key: Self.key, next: offer.first.map(Onward.to), back: before, leaves: false, ready: true) {
            EndMessage(nothing: offer.isEmpty, drawn: drawn) { dismiss() }
                .contentShape(.rect)
                .gesture(QueueSwipe(back: before != nil, moved: { swipe.moved($0) }, ended: swiped))
                .safeAreaInset(edge: .bottom) {
                    EndFoot(offer: offer, outcomes: $outcomes) { goOn(to: $0) }
                }
        }
        // What's come in is a swipe away; on a keyboard, ⌘] as on the Mac.
        .background {
            if let next = offer.first {
                // Unseen, at no size: one that takes no touches takes no keys either.
                Button("Next") { goOn(to: next) }
                    .keyboardShortcut("]", modifiers: .command)
                    .frame(width: 0, height: 0)
                    .opacity(0)
                    .accessibilityHidden(true)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                TitleBlock(key: swipe.to?.key ?? Self.key)
            }
            ToolbarItem(placement: .topBarTrailing) {
                ImproveButton()
            }
        }
        .onAppear {
            store.showing = Self.key
            if let outcome = store.outcome {
                outcomes = [outcome]
                store.outcome = nil
            }
            takeLateOutcome()
        }
        // After its first frame, which the glance it takes the place of drew without the check.
        .task {
            try? await Task.sleep(for: .milliseconds(120))
            drawn = true
        }
        .onDisappear {
            if store.showing == Self.key { store.showing = nil }
        }
        .onChange(of: store.lateOutcomes) { _, _ in takeLateOutcome() }
        // You're through: felt as the check draws, not when something new is what's here.
        .sensoryFeedback(.success, trigger: drawn) { _, now in now && offer.isEmpty }
    }

    /// A swipe let go: far or fast enough toward what's that way, it slides there; otherwise the
    /// page settles back.
    private func swiped(_ distance: CGFloat, _ speed: CGFloat) {
        let ahead = distance < 0
        let target = ahead ? offer.first : distance > 0 ? before : nil
        guard swipe.letGo(distance, speed, toward: target != nil), let target else { return }
        if ahead {
            goOn(to: target, speed: speed)
        } else {
            store.outcome = nil
            slide(to: target.key, back: true, speed: speed) { store.back(to: target.key) }
        }
    }

    /// Goes on to what's come in, as from any page: there's nothing here to mark or pass over,
    /// and it's left off the trail, so swiping back from there goes to what you were on before.
    private func goOn(to next: Waiting, speed: CGFloat = 0) {
        guard swipe.to == nil else { return }
        store.outcome = nil
        slide(to: next.key, back: false, speed: speed)
    }

    /// Slides this page away and `target`'s in after it, then does `then` and shows `target` in
    /// its place, starting as it was drawn sliding in.
    private func slide(to target: String, back: Bool, speed: CGFloat = 0, then: @escaping () -> Void = {}) {
        if !target.hasPrefix(PrView.prefix) {
            store.slidIn = (target, Opening(kept: swipe.kept[target] ?? Kept(), outcome: nil))
        }
        swipe.slide(to: target, back: back, speed: speed, reduceMotion: reduceMotion, go: go, then: then)
    }

    /// Says how what a swipe did to what was gone on from went, once its Mac has answered, unless
    /// this page is sliding away: the one sliding in says it.
    private func takeLateOutcome() {
        guard !store.lateOutcomes.isEmpty, store.showing == Self.key, swipe.to == nil else { return }
        outcomes = store.lateOutcomes
        store.lateOutcomes = []
    }
}

/// The end of what waits beside the page shown, as a swipe brings it in: drawn as its page first
/// draws it, the check not yet drawn in, leaving out the page it's gone on to from as the page will.
struct EndGlance: View {
    /// How the page gone on from went, as this one will say it.
    let outcome: Outcome?
    /// The page a swipe goes on from to this one, which it doesn't offer.
    let from: String?
    @Environment(Store.self) private var store
    @AppStorage("project") private var project = ""

    var body: some View {
        let offer = store.queue(after: EndView.key, project: project).filter { $0.key != from }
        EndMessage(nothing: offer.isEmpty, drawn: false) {}
            .safeAreaInset(edge: .bottom) {
                EndFoot(offer: offer, outcomes: .constant(outcome.map { [$0] } ?? [])) { _ in }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// What the end of what waits says: nothing else waits, with how many sessions are at work and
/// what shows up here; or that something new does, which its foot offers.
private struct EndMessage: View {
    let nothing: Bool
    let drawn: Bool
    let back: () -> Void
    @Environment(Store.self) private var store
    @AppStorage("project") private var project = ""

    var body: some View {
        ContentUnavailableView {
            Label {
                Text(!nothing ? "Something new waits on you" : due == 0 ? "Nothing else waits on you" : due == 1 ? "A todo is due" : "\(due) todos are due")
            } icon: {
                Image(systemName: nothing ? "checkmark.circle" : "tray.and.arrow.down")
                    .symbolEffect(.drawOn, isActive: nothing && !drawn)
                    .padding(nothing ? 44 : 0)
                    .background {
                        if nothing { EndOrbits(working: Int(store.workingCount(project: project))) }
                    }
            }
        } description: {
            if let words {
                Text(words)
            }
        } actions: {
            Button("Back to the list", action: back)
                .buttonStyle(.glass)
        }
    }

    /// The todos due in Queue, which open from its list rather than on a page of their own.
    private var due: Int { store.dueCount(project: project) }

    /// How many sessions are at work (the core's count, as the list's note has it), and with
    /// nothing waiting, that what does will show up here.
    private var words: String? {
        let working = store.workingCount(project: project)
        let atWork: String? = switch working {
        case 0: nil
        case 1: "1 session is working."
        default: "\(working) sessions are working."
        }
        let comes = nothing ? "What waits on you next shows up here as it comes." : nil
        let both = [atWork, comes].compactMap { $0 }
        return both.isEmpty ? nil : both.joined(separator: " ")
    }
}

/// Round the end's check, a light for each session at work, going round it with a trail, as the Mac's end
/// of what waits has them (QueueEnd.tsx `Orbits`): up to twelve, which is what its three rings have room
/// for, the words under it saying how many there are. Bare rings with none at work, and still for one who
/// has motion reduced.
private struct EndOrbits: View {
    let working: Int
    @Environment(\.accessibilityReduceMotion) private var still

    /// How many lights each ring has room for, the nearest first.
    private static let room = [3, 4, 5]

    /// How many go round on each ring: the next on the ring it leaves the most room on, so they're spread
    /// out however many there are.
    private static func rings(_ working: Int) -> [Int] {
        var on = room.map { _ in 0 }
        for _ in 0..<min(working, room.reduce(0, +)) {
            let next = room.indices.min { Double(on[$0] + 1) / Double(room[$0]) < Double(on[$1] + 1) / Double(room[$1]) } ?? 0
            on[next] += 1
        }
        return on
    }

    var body: some View {
        let on = Self.rings(working)
        TimelineView(.animation(minimumInterval: 1 / 30, paused: still || working == 0)) { context in
            let now = still ? 0 : context.date.timeIntervalSinceReferenceDate
            Canvas { drawing, size in
                let middle = CGPoint(x: size.width / 2, y: size.height / 2)
                for (ring, lights) in on.enumerated() {
                    // The farther out, the slower, each having set out from somewhere else.
                    let radius = min(size.width, size.height) / 2 * [0.54, 0.74, 0.94][ring]
                    let turned = Angle.degrees((now / (26 + Double(ring) * 14) + Double(ring) * 0.37).truncatingRemainder(dividingBy: 1) * 360)
                    let line = Path(ellipseIn: CGRect(x: middle.x - radius, y: middle.y - radius, width: radius * 2, height: radius * 2))
                    drawing.stroke(line, with: .color(.secondary.opacity(0.28 - Double(ring) * 0.07)), lineWidth: 1)
                    for light in 0..<lights {
                        let at = turned + .degrees(360 / Double(lights) * Double(light))
                        // Its trail: the last eighth of the ring up to it, fainter the farther back.
                        for step in 0..<12 {
                            var trail = Path()
                            trail.addArc(center: middle, radius: radius, startAngle: at - .degrees(Double(step + 1) * 4), endAngle: at - .degrees(Double(step) * 4), clockwise: false)
                            drawing.stroke(trail, with: .color(.green.opacity(0.7 * (1 - Double(step) / 12))), lineWidth: 2)
                        }
                        let dot = CGPoint(x: middle.x + radius * cos(at.radians), y: middle.y + radius * sin(at.radians))
                        drawing.fill(Path(ellipseIn: CGRect(x: dot.x - 3.5, y: dot.y - 3.5, width: 7, height: 7)), with: .color(.green))
                    }
                }
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }
}

/// Over the end page's foot: how the page gone on from went, as any page gone on to says it, and
/// what's come to wait on you since, to go on to.
private struct EndFoot: View {
    let offer: [Waiting]
    @Binding var outcomes: [Outcome]
    let goOn: (Waiting) -> Void

    var body: some View {
        VStack(spacing: 8) {
            OutcomeLines(outcomes: $outcomes, fading: false)
            if let next = offer.first {
                GoOnBar(on: GoOn<SwipeOn>(next: .to(next), left: offer.count, going: .on) { _ in goOn(next) })
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.horizontal)
        .padding(.bottom, 6)
        .animation(.snappy, value: offer.first?.key)
    }
}
