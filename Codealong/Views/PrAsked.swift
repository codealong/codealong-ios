import SwiftUI

/// What you've done here with what a PR asks you (`Store.prAsks`), kept as you go between its page and
/// others.
struct PrAskState: Equatable {
    /// Folded to a line, to read the page or write in the box.
    var folded = false
    /// You chose to see the questions as they came while a bot of yours has them to put to you.
    var seen = false
    /// The questions answered or put away here (`PrAsked.settling`): gone at once, before the feed brings the
    /// PR without them, and back should that fail.
    var settled: Set<String> = []
}

extension PrAsked {
    /// What one of its questions is kept by once it's settled here: its words, and whose card it's on,
    /// so that one a teammate's agent asks anew in the same words is asked.
    func settling(_ question: String) -> String { from.map { "\($0.id)\n\(question)" } ?? question }
}

/// What a PR asks you as its page has it now (`Store.asking`): one card at a time, as over the Mac's box
/// (PrAsked.tsx `usePrAsked`).
struct PrAsking {
    let asked: PrAsked
    /// The cards about it of the bot of yours that asks you.
    let bot: BotAskOver?
    /// The questions that show, the reviewer's or a teammate's agent's.
    let card: BotAskView?
    /// That a bot has them to put to you, while they don't.
    let preparing: String?
    /// What your picks say on the PR, once every question has one.
    let reply: String?

    /// The same, where a verdict takes it along ahead of what's written.
    var riding: String? { asked.rides ? reply : nil }

    /// A card waits, and comes before a verdict.
    var first: Bool { bot != nil || card != nil }

    /// Where the picks for `pr`'s questions are kept (`Store.askDrafts`): each teammate's agent's card
    /// has its own, so what you picked on one isn't on another that asks in the same words, whose
    /// answers can say something else.
    static func draftKey(_ pr: PrRow) -> String { AskDraft.key(bot: "pr", ask: [pr.key.lowercased(), pr.asked?.from?.id].compactMap { $0 }.joined(separator: " ")) }

    /// What holds `pr`'s answers while they're on their way (`Store.askSending`): one at a time,
    /// whoever's they answer.
    static func sendingKey(_ pr: PrRow) -> String { AskDraft.key(bot: "pr", ask: pr.key.lowercased()) }
}

/// What a PR asks you, over the box you review it in: a bot's tray, with only its cards about this PR,
/// answered here as there; else those a teammate's agent sent you about it, or its reviewer found, with
/// the answers they suggest (`PrAskedCard`); or a line saying which bot has them, with them a tap away.
struct PrAskedOver: View {
    let pr: PrRow
    let asking: PrAsking
    /// The box has the keyboard, or words of yours in it.
    let crowded: Bool
    let written: Bool
    @Binding var writing: Bool
    /// They were opened, so the box's keyboard goes.
    let opened: () -> Void
    /// Puts your reply in the box, to change before it's posted.
    let edit: (String) -> Void
    /// What came of it, for the page to say.
    let done: (String) -> Void
    @Environment(Store.self) private var store

    var body: some View {
        if let bot = asking.bot {
            BotAskTray(over: bot, crowded: crowded, writingOwn: $writing, opened: opened) { ask, act in try await told(bot, ask, act) }
            // The pictures it shows are asked for by the bot, as on its own page.
            .environment(\.conversationKey, botAddress(bot: bot.key))
        } else if let card = asking.card {
            PrAskedCard(pr: pr, asked: asking.asked, card: card, reply: asking.reply, crowded: crowded, written: written, writing: $writing, opened: opened, edit: edit, done: done)
        } else if let preparing = asking.preparing {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: "ellipsis.bubble")
                Text(preparing)
                    .frame(maxWidth: .infinity, alignment: .leading)
                let from = asking.asked.from
                Button(from == nil ? "See the reviewer’s" : "See them now") { withAnimation(.snappy) { store.seeAsked(pr) } }
                    .fixedSize()
                    .foregroundStyle(.tint)
                    .accessibilityHint(from == nil ? "Shows the answers the agent that reviewed it suggests" : "Shows the questions as they came, with the answers they offer")
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 10)
        }
    }

    /// Has the bot's Mac do `act` with its ask, which goes from here once it's done.
    private func told(_ bot: BotAskOver, _ ask: BotAskView, _ act: BotAskAct) async throws {
        guard let talk = store.botTalk(bot.key) else { return }
        done(try await Task.detached { try act.settle(ask, with: talk) }.value)
        withAnimation(.snappy) { store.closedAsk(ask.key, of: bot.key) }
    }
}

/// The questions a PR's reviewer found in its description and its discussion, or a teammate's agent sent
/// you about it (`PrAsked.from`), which is told of your answer, with the answers it suggests to pick from (PrAsked.tsx `Suggested`), one at a time where there are several. Your picks make
/// one reply, shown as it will be posted: Post reply posts it as your comment, Edit puts it in the box to
/// change first, and Dismiss puts the questions away without a word. A verdict given in the box takes it
/// too. Nothing is posted by picking.
private struct PrAskedCard: View {
    let pr: PrRow
    let asked: PrAsked
    let card: BotAskView
    let reply: String?
    let crowded: Bool
    let written: Bool
    @Binding var writing: Bool
    let opened: () -> Void
    let edit: (String) -> Void
    let done: (String) -> Void
    @Environment(Store.self) private var store
    @State private var posting = false
    @State private var dismissing = false
    @State private var failed: String?
    @FocusState private var ownFocused: String?
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.verticalSizeClass) private var tall

    private var draftKey: String { PrAsking.draftKey(pr) }
    private var draft: AskDraft { store.askDrafts[draftKey] ?? AskDraft() }
    private var folded: Bool { store.prAsks[pr.key]?.folded == true }
    /// Something of yours is on its way to the PR with these answers, from here or as a verdict's text.
    private var busy: Bool { dismissing || store.answeringAsked(pr) }
    /// Why it can't be posted, or put away, from here now.
    private var cannot: PrAskedCannot { store.askedCannot(pr) }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if folded { line } else { open }
        }
        .modifier(WaitingCard())
        .onChange(of: crowded, initial: true) { _, now in
            if now { withAnimation(.snappy) { store.foldAsked(pr) } }
        }
        .onChange(of: folded) { _, now in
            if !now, crowded { opened() }
        }
        .onChange(of: ownFocused) { _, now in
            withAnimation(.snappy) { writing = now != nil }
        }
        .onDisappear { writing = false }
        .onChange(of: card.questions, initial: true) { store.dropUnoffered(pr, card) }
    }

    /// What it folds to.
    private var line: some View {
        Button {
            opened()
            withAnimation(.snappy) { store.foldAsked(pr, false) }
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange)
                Text(asked.title).font(.subheadline).lineLimit(1).layoutPriority(1)
                Spacer(minLength: 8)
                if let under {
                    Text(under).font(.caption).foregroundStyle(failed == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red)).fixedSize()
                }
                Image(systemName: "chevron.up").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Opens the questions, to answer")
    }

    /// How far you are, for its line.
    private var under: String? {
        if failed != nil { return "Didn’t go" }
        if busy { return posting ? "Posting…" : "Sending…" }
        guard !draft.isEmpty else { return nil }
        if reply != nil { return "Reply ready" }
        return "\(draft.answered(of: card).count { $0 }) of \(card.questions.count)"
    }

    @ViewBuilder
    private var open: some View {
        let at = draft.shown(of: card)
        let q = card.questions[at]
        HStack(alignment: .center, spacing: 8) {
            Label(asked.title, systemImage: "questionmark.bubble.fill")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.orange)
                // Whose agent asks can take the line, with the day beside it.
                .lineLimit(asked.from == nil ? 1 : 2)
            Spacer(minLength: 4)
            // The day a teammate's agent needs the answers by.
            if let by = asked.from?.by {
                Text(QuickDueRow.due(by)).font(.caption).foregroundStyle(.secondary).fixedSize()
            }
            Button { withAnimation(.snappy) { store.foldAsked(pr) } } label: {
                Image(systemName: "chevron.down")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 28, minHeight: 28)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Fold it away")
            .accessibilityHint("To read the PR")
        }
        if card.questions.count > 1 {
            QuestionStrip(headers: card.questions.map(\.header), answered: draft.answered(of: card), shown: at, go: step)
        }
        scrolling(most: tall == .compact ? 120 : 270) {
            VStack(alignment: .leading, spacing: 8) {
                // What they have in common, before the first: the rest have the room to themselves.
                if at == 0, let text = asked.from?.text {
                    MarkdownText(text: text).font(.subheadline).foregroundStyle(.secondary)
                }
                MarkdownText(text: q.question)
                if let unchecked = asked.answers[at].unchecked {
                    MarkdownText(text: "Not checked: \(unchecked)").font(.caption).foregroundStyle(.secondary)
                }
                FlowChoices(choices: q.options, picked: draft.picks[q.question] ?? [], busy: busy) { label in
                    var kept = draft
                    kept.pick(label, for: q, in: card)
                    show(kept)
                }
            }
        }
        // Another question starts at its top.
        .id(q.question)
        TextField(q.options.isEmpty ? "Write your answer" : "Or write an answer of your own", text: Binding(get: { draft.own[q.question] ?? "" }, set: { store.askDrafts[draftKey, default: AskDraft()].write($0, for: q) }), axis: .vertical)
            .textFieldStyle(.roundedBorder)
            .lineLimit(1...4)
            .focused($ownFocused, equals: q.question)
            .disabled(busy)
        // With the keyboard up for your answer, the room is the question's.
        if let reply, ownFocused == nil {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: "Your reply on #\(pr.number)").font(.caption).foregroundStyle(.secondary)
                scrolling(most: 110) { MarkdownText(text: reply).font(.subheadline) }
            }
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.background.secondary, in: .rect(cornerRadius: 10, style: .continuous))
        }
        if let failed {
            Text(failed).font(.footnote).foregroundStyle(.red)
        }
        foot
    }

    private var foot: some View {
        let cannot = cannot
        // Why it can't go from here is a sentence, which the buttons leave no room for beside them.
        let row = typeSize.isAccessibilitySize || cannot.post != nil ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        return row {
            Text(note(cannot))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(3)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                Button("Dismiss") { Task { await dismiss() } }
                    .buttonStyle(.bordered)
                    .disabled(busy || cannot.dismiss != nil)
                    .accessibilityHint("Puts the questions away. Nobody is told.")
                // Not into a box whose review goes as another account, whose words aren't yours.
                if let reply, asked.rides, ownFocused == nil {
                    Button("Edit") {
                        // In the box it's yours to change, and the picks it was made of are spent.
                        store.spendAsked(pr, card.questions.map(\.question))
                        withAnimation(.snappy) { store.foldAsked(pr) }
                        edit(reply)
                    }
                    .buttonStyle(.bordered)
                    .disabled(busy)
                    .accessibilityHint("Puts it in the box below, to change before you post it")
                }
                if let next = draft.next(in: card) {
                    Button("Next") { step(next) }
                        .buttonStyle(.borderedProminent)
                        .disabled(busy)
                } else if ownFocused != nil {
                    // The reply shows whole before it can be posted.
                    Button("Done") { ownFocused = nil }.buttonStyle(.borderedProminent)
                } else if written {
                    // Words of yours in the box, which Comment posts, are what's filled then.
                    post(cannot).buttonStyle(.bordered)
                } else {
                    post(cannot).buttonStyle(.borderedProminent)
                }
            }
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .layoutPriority(1)
            .frame(maxWidth: cannot.post == nil ? nil : .infinity, alignment: .trailing)
        }
    }

    private func note(_ cannot: PrAskedCannot) -> String {
        if busy { return posting ? "Posting…" : dismissing ? "Putting them away…" : "Your answers are on their way…" }
        if let why = cannot.post { return why }
        return reply == nil ? "\(asked.agent.map { "Answers by \($0). " } ?? "")Your picks make one reply" : ""
    }

    private func post(_ cannot: PrAskedCannot) -> some View {
        Button("Post reply") { Task { await post() } }
            .disabled(busy || cannot.post != nil || reply == nil)
            .accessibilityHint(reply == nil ? "Answer every question first" : "Posts it on the PR as your comment\(asked.from.map { ", and tells \($0.name)" } ?? "")")
    }

    /// As tall as what's in it, up to `most`, past which it scrolls.
    private func scrolling(most: CGFloat, @ViewBuilder _ content: () -> some View) -> some View {
        let content = content()
        return UpTo(most: most) {
            ScrollView { content.frame(maxWidth: .infinity, alignment: .leading) }
                .scrollBounceBehavior(.basedOnSize)
                .modifier(FadesWhereCut())
        }
    }

    private func step(_ i: Int) {
        var kept = draft
        kept.at = i
        show(kept)
    }

    private func show(_ kept: AskDraft) {
        ownFocused = nil
        withAnimation(.snappy) { store.askDrafts[draftKey] = kept }
    }

    private func post() async {
        guard let reply, !busy, cannot.post == nil else { return }
        posting = true
        defer { posting = false }
        await settle { try await store.whileAnswering(pr) { try await store.answerAsked(pr, questions: card.questions.map(\.question), text: reply) } }
    }

    private func dismiss() async {
        guard !busy, cannot.dismiss == nil else { return }
        dismissing = true
        defer { dismissing = false }
        // Nor does a verdict take the reply along meanwhile.
        await settle { try await store.whileAnswering(pr) { try await store.putAskedAway(pr, questions: card.questions.map(\.question)) } }
    }

    private func settle(_ act: () async throws -> String) async {
        failed = nil
        ownFocused = nil
        do { done(try await act()) } catch { failed = words(error) }
    }
}
