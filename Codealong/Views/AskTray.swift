import SwiftUI

/// Which of a bot's open asks shows over a box, and whether they're folded (`Store.askTrays`), as
/// the Mac's tray keeps it (botConversation.ts `BotAskUi`).
struct AskTray: Equatable {
    /// The ask picked to show, by its key; the oldest without one, or once it's closed.
    var selected: String?
    /// Folded to a line, to read the conversation or write in the box.
    var folded = false
}

extension BotAskOver {
    /// The one that shows: the one picked, or the oldest without one or once it's closed.
    func shown(_ tray: AskTray?) -> BotAskView? {
        asks.first { $0.key == tray?.selected } ?? asks.first
    }
}

/// What you do with a bot's ask, each by a button of its own on its card.
enum BotAskAct {
    /// Its questions' answers, a choice or words of your own for each.
    case answer([BotPick])
    /// It closes, and the bot is told quietly to drop it.
    case dismiss
    /// The sessions of its offer left checked, by their keys, archived.
    case archive([String])
    /// The PR it offers merged, at the commit the card shows.
    case merge(head: String)

    /// Has the bot's Mac do it, and says what came of it; throws why it didn't.
    func settle(_ ask: BotAskView, with talk: BotTalk) throws -> String {
        switch self {
        case .answer(let picks): try talk.answer(ask: ask.key, at: ask.at, picks: picks).message
        case .dismiss: try talk.dismiss(ask: ask.key, at: ask.at)
        case .archive(let keys): try talk.archive(ask: ask.key, keys: keys)
        case .merge(let head): try talk.merge(ask: ask.key, head: head)
        }
    }
}

/// A bot's open asks over a box, its session's or its own page's, as the Mac docks them over its
/// composer (BotAsk.tsx `BotAskOver`): one of them to answer, the oldest until another's picked,
/// and each of the others a line under it that a tap brings up in its place. However much is said
/// after it asks, they stay at the foot of the page rather than where they were asked. They fold to
/// a line, so the conversation can be read above them, and what they don't fit beside folds them as it
/// opens (`crowded`): the box's keyboard, or another card over the box. Opening them, here or in
/// another window, closes that (`opened`).
struct BotAskTray: View {
    let over: BotAskOver
    /// The box under it has the keyboard, or another card there is open.
    var crowded = false
    /// Words of your own for an ask have the keyboard: the page's, which leaves the bar to the next
    /// out meanwhile.
    var writingOwn: Binding<Bool> = .constant(false)
    /// They were opened, or one was picked: the page puts away what crowds them.
    var opened: () -> Void = {}
    /// Does what's been tapped with an ask: throws why it didn't go, for the ask to say.
    let settle: (BotAskView, BotAskAct) async throws -> Void
    @Environment(Store.self) private var store
    /// Every other ask is listed, past `most`.
    @State private var allListed = false

    @Environment(\.verticalSizeClass) private var tall
    @Environment(\.dynamicTypeSize) private var typeSize

    /// There's hardly the height for the open one: a phone on its side, or the largest text.
    private var cramped: Bool { tall == .compact || typeSize.isAccessibilitySize }
    /// How many of the others are listed before the rest are counted.
    private var most: Int { cramped ? 0 : 2 }

    private var tray: AskTray { store.askTrays[over.key] ?? AskTray() }

    var body: some View {
        if let shown = over.shown(tray) {
            let others = over.asks.filter { $0.key != shown.key }
            VStack(alignment: .leading, spacing: 10) {
                if tray.folded {
                    folded(shown, others: others.count)
                } else {
                    AskCard(name: over.name, draftKey: draftKey(shown), ask: shown, whyNot: BotView.whyNot(device: over.device, store: store), writing: writingOwn, fold: {
                        withAnimation(.snappy) { store.foldAsks(of: over.key) }
                    }) { act in try await settle(shown, act) }
                    .id(shown.key)
                    // With the keyboard up for your answer, the room is the question's.
                    if !others.isEmpty, !writingOwn.wrappedValue { queue(others) }
                }
            }
            .modifier(WaitingCard())
            // Its pictures, its merge and what it takes from here are its Mac's, whatever page this is on.
            .environment(\.imageMac, over.device)
            .onChange(of: crowded, initial: true) { _, now in
                if now { withAnimation(.snappy) { store.foldAsks(of: over.key) } }
            }
            // As kept, not as `tray` has it: once the last is closed, on its Mac say, nothing's kept, and
            // that opens none.
            .onChange(of: store.askTrays[over.key]?.folded) { _, now in
                if now == false, crowded { opened() }
            }
        }
    }

    private func draftKey(_ ask: BotAskView) -> String { AskDraft.key(bot: over.key, ask: ask.key) }

    /// The line they fold to: what the one showing asks, and how many more there are.
    private func folded(_ ask: BotAskView, others: Int) -> some View {
        Button {
            opened()
            withAnimation(.snappy) { store.foldAsks(of: over.key, false) }
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange)
                Text(Self.headline(ask)).font(.subheadline).lineLimit(1)
                Spacer(minLength: 8)
                if others > 0, store.askFailed[draftKey(ask)] == nil {
                    Text("+\(others) more").font(.caption).foregroundStyle(.secondary).fixedSize()
                } else {
                    stands(ask)
                }
                Image(systemName: "chevron.up")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(over.name) asks you: \(String(Self.headline(ask).characters))\(others > 0 ? ", and \(others) more" : "")")
        .accessibilityValue(under(ask) ?? "")
        .accessibilityHint("Opens it, to answer")
    }

    /// The others, the oldest first: a couple, and past that how many more, which lists them all, to
    /// scroll through where there are many, since a bot can have any number open.
    private func queue(_ others: [BotAskView]) -> some View {
        // One more than that is listed too: the line counting it would take the room it does.
        let listed = allListed || others.count <= most + 1 ? others : Array(others.prefix(most))
        return VStack(alignment: .leading, spacing: 0) {
            Divider().padding(.bottom, 4)
            UpTo(most: 144) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(listed, id: \.key) { line($0) }
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
                .modifier(FadesWhereCut())
            }
            if listed.count < others.count {
                Button("+\(others.count - listed.count) more asks") { withAnimation(.snappy) { allListed = true } }
                    .font(.footnote)
                    .buttonStyle(.borderless)
                    .frame(minHeight: 32)
            }
        }
    }

    /// One of the others, which a tap brings up.
    private func line(_ ask: BotAskView) -> some View {
        Button {
            opened()
            withAnimation(.snappy) { store.showAsk(ask.key, of: over.key) }
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "questionmark.bubble").foregroundStyle(.orange)
                Text(Self.headline(ask)).lineLimit(1)
                Spacer(minLength: 8)
                stands(ask)
            }
            .font(.subheadline)
            .frame(minHeight: 32)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Shows it here, to answer")
    }

    /// How far you are with an ask: its answer didn't go or is on its way, or you've begun one, and
    /// how many of its questions have theirs where it has several, as the Mac's rows say it.
    private func under(_ ask: BotAskView) -> String? {
        let key = draftKey(ask)
        if store.askFailed[key] != nil { return "Didn't go" }
        if store.askSending.contains(key) { return "Sending…" }
        guard let draft = store.askDrafts[key], !draft.isEmpty else { return nil }
        guard ask.questions.count > 1 else { return "Draft saved" }
        return "\(draft.answered(of: ask).count { $0 }) of \(ask.questions.count) answered"
    }

    /// What an ask's line says at its end: how far you are with it, or how many questions it has where
    /// that's more than one; else how long it's waited.
    private func stands(_ ask: BotAskView) -> some View {
        Group {
            if let under = under(ask) {
                Text(under).foregroundStyle(store.askFailed[draftKey(ask)] != nil ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            } else if ask.questions.count > 1 {
                Text("\(ask.questions.count) questions")
            } else {
                Ago(at: ask.at)
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .fixedSize()
    }

    /// What it asks, on a line: its bold and code kept, its links only words, as the line's a button.
    static func headline(_ ask: BotAskView) -> AttributedString {
        MarkdownText.label(markdownLineMarked(text: ask.headline))
    }
}

/// Fades the foot of a scroll view while there's more under it: cut off just under a choice, it
/// looked like all of them.
struct FadesWhereCut: ViewModifier {
    @State private var more = false

    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: Bool.self) { $0.contentSize.height - $0.visibleRect.maxY > 4 } action: { _, now in more = now }
            .mask {
                VStack(spacing: 0) {
                    Rectangle()
                    LinearGradient(colors: [.black, more ? .clear : .black], startPoint: .top, endPoint: .bottom).frame(height: 28)
                }
            }
    }
}

/// An ask still open, in its place in its bot's conversation: a line that brings it up over the box,
/// where it's answered (BotAsk.tsx `BotAskInline`), rather than a second form of it up here.
struct OpenAskLine: View {
    let ask: BotAskView
    let bringUp: () -> Void

    var body: some View {
        Button(action: bringUp) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 2) {
                    Text(BotAskTray.headline(ask)).font(.subheadline).multilineTextAlignment(.leading)
                    HStack(spacing: 4) {
                        Text("Asks you")
                        Text(verbatim: "·")
                        Text("Answer below").foregroundStyle(.tint)
                        Image(systemName: "arrow.down").imageScale(.small).foregroundStyle(.tint)
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                Ago(at: ask.at).font(.caption).foregroundStyle(.secondary).fixedSize()
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityHint("Shows it over the box, to answer")
    }
}
