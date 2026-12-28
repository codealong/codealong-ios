import SwiftUI

extension EnvironmentValues {
    /// What a card or a chip lies on: a step from the page's own ground, and in the details pulled
    /// down over it (`PulledDown`), which are a step up from the page in dark, one from theirs.
    @Entry var cardGround = CardGround.page
}

/// The two grounds there are, each made once: a new one each time the details are drawn as they're
/// dragged would have every card in them drawn again.
enum CardGround {
    static let page = AnyShapeStyle(.background.secondary)
    static let raised = AnyShapeStyle(Color(.tertiarySystemBackground))
}

/// The details pulled down from a page's title, over the page: a drag down on the title draws them
/// out under the finger, and a tap on it opens them. A drag back up, a tap on the page under them or
/// on the title puts them away. Kept apart from what's drawn, as a swipe across the page is
/// (`Swipe`): it changes every frame, and only the details and the title should redraw.
@MainActor @Observable final class DetailsPull {
    /// They're drawn: open, or on their way in or out.
    private(set) var showing = false
    /// How tall what they show is, and the most the screen has room for.
    var tall: CGFloat = 0
    var most: CGFloat = .infinity
    private var open = false
    /// Where a drag has their foot, below the bar, while there's one.
    private var drag: CGFloat?
    /// Where their foot was as the drag began, and where the finger was heading when last seen.
    private var from: CGFloat = 0
    private var heading: CGFloat = 0
    /// This drag began sideways: it's a swipe's, iOS's way back among them, however it goes on.
    private var sideways = false

    /// As far down as they open. What doesn't fit scrolls.
    var full: CGFloat { min(tall, most) }
    var scrolls: Bool { tall > most }

    /// How far below the bar their foot is. Past where they open, they give only a little.
    var height: CGFloat {
        guard let drag else { return open ? full : 0 }
        return full > 0 && drag > full ? full + (drag - full) * 0.15 : max(drag, 0)
    }

    /// How open they are, from 0 to 1.
    var share: CGFloat { full > 0 ? min(height / full, 1) : 0 }

    /// How much of the bar's title still shows: it goes as they come out, which say it in full.
    var title: CGFloat { showing ? 1 - min(height / 80, 1) : 1 }

    func moved(_ by: CGSize, heading: CGSize) {
        guard !sideways else { return }
        if drag == nil {
            if abs(by.width) > abs(by.height) {
                sideways = true
                return
            }
            // Up on the title of a page whose details are away: nothing to do.
            guard showing || by.height > 0 else { return }
            from = open ? full : 0
            showing = true
        }
        drag = from + by.height
        self.heading = from + heading.height
    }

    /// Let go, or the drag was taken away: open or shut, whichever the finger was heading for.
    func letGo() {
        sideways = false
        guard drag != nil else { return }
        let enough = min(full * 0.3, 120)
        settle(open ? heading > full - enough : heading > enough)
    }

    func toggle() {
        if open { close() } else { show() }
    }

    func show() {
        showing = true
        Task {
            // They're laid out first, to know how far to open.
            for _ in 0..<20 where tall == 0 { try? await Task.sleep(for: .milliseconds(16)) }
            settle(true)
        }
    }

    func close() { settle(false) }

    /// The page went, or slides to another: they go with it.
    func drop() {
        (showing, open, drag) = (false, false, nil)
    }

    private func settle(_ on: Bool) {
        withAnimation(.snappy(duration: 0.3)) {
            drag = nil
            open = on
        } completion: { [self] in
            if !open && drag == nil { showing = false }
        }
    }
}

/// A drag up or down that pulls the details.
private struct Pulls: ViewModifier {
    let pull: DetailsPull
    var on = true
    /// A drag iOS takes away (a call coming in, say) ends without saying so, but this goes back.
    @GestureState private var held = false

    func body(content: Content) -> some View {
        content
            .simultaneousGesture(
                DragGesture(minimumDistance: 8, coordinateSpace: .global)
                    .updating($held) { _, held, _ in held = true }
                    .onChanged { pull.moved($0.translation, heading: $0.predictedEndTranslation) },
                isEnabled: on
            )
            .onChange(of: held) { _, now in
                if !now { pull.letGo() }
            }
    }
}

/// A page's title in its bar, which pulls its details down: the handle under it says so.
struct PullTitle<Title: View>: View {
    let pull: DetailsPull
    @ViewBuilder let title: Title
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        title
            .opacity(pull.title)
            .padding(.horizontal, 6)
            .frame(minWidth: 120, minHeight: 44)
            .overlay(alignment: .bottom) {
                // The bar's no taller for the largest text sizes, whose title takes this room too.
                Capsule()
                    .fill(.tertiary)
                    .frame(width: 30, height: 4)
                    .opacity(typeSize.isAccessibilitySize ? 0 : pull.title)
                    .offset(y: 3)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
            .onTapGesture { pull.toggle() }
            .modifier(Pulls(pull: pull))
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityHint(pull.showing ? "Puts its details away" : "Shows its details")
            .accessibilityAction { pull.toggle() }
    }
}

/// The details over the page, from the top of the screen down under the bar's buttons, which stay
/// where they are. The page shows under them, dimmed.
struct PulledDown<Details: View>: View {
    let pull: DetailsPull
    @ViewBuilder let details: Details
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        if pull.showing {
            GeometryReader { geo in
                let bar = geo.safeAreaInsets.top
                ZStack(alignment: .top) {
                    Color.black.opacity((scheme == .dark ? 0.5 : 0.2) * pull.share)
                        .contentShape(.rect)
                        .onTapGesture { pull.close() }
                        .modifier(Pulls(pull: pull))
                        .accessibilityLabel("Put the details away")
                        .accessibilityAddTraits(.isButton)
                    sheet(under: bar)
                }
                .frame(width: geo.size.width, height: geo.size.height + bar + geo.safeAreaInsets.bottom, alignment: .top)
                .offset(y: -bar)
                // Some of the page stays in sight, its box among it.
                .onChange(of: geo.size.height, initial: true) { _, height in pull.most = max(height - 100, 160) }
            }
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape) { pull.close() }
        }
    }

    private func sheet(under bar: CGFloat) -> some View {
        // Laid out as they open, whole, from the first: what's drawn out is more of them, their top
        // first, rather than all of them squeezed.
        VStack(spacing: 0) {
            Color.clear.frame(height: bar)
            ScrollView {
                details
                    .environment(\.cardGround, scheme == .dark ? CardGround.raised : CardGround.page)
                    .padding(.horizontal)
                    .padding(.top, 2)
                    .padding(.bottom, 30)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { pull.tall = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(height: max(pull.full, 1))
        }
        .frame(height: bar + pull.height, alignment: .top)
        .frame(maxWidth: .infinity)
        .background(scheme == .dark ? AnyShapeStyle(Color(.secondarySystemBackground)) : AnyShapeStyle(.background))
        // Where they scroll, a drag on them does that: their foot still puts them away.
        .modifier(Pulls(pull: pull, on: !pull.scrolls))
        .overlay(alignment: .bottom) {
            Capsule()
                .fill(.tertiary)
                .frame(width: 36, height: 5)
                .frame(maxWidth: .infinity)
                .frame(height: 24)
                .contentShape(.rect)
                .modifier(Pulls(pull: pull, on: pull.scrolls))
                .accessibilityHidden(true)
        }
        .clipShape(.rect(bottomLeadingRadius: 30, bottomTrailingRadius: 30))
        .shadow(color: .black.opacity(0.16 * pull.share), radius: 20, y: 8)
    }
}
