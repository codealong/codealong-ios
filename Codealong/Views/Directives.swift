import SwiftUI

/// A block Codex wraps in a reply (the core's `MdBlock.card`), as the Mac's card draws it: what it
/// is along the top with Copy, which copies the writing alone, a piece's versions to pick between,
/// and an email's recipients and subject over its body.
struct DirectiveCard: View {
    let kind: CardKind
    let label: String
    let fields: [CardField]
    let versions: [CardVersion]
    /// In a prompt of yours, drawn as the rest of it is (`MarkdownText.written`).
    var written = false
    var files: [SentFile] = []
    /// How many cards it's in. Past a few, what it holds shows as it's written: one never closed
    /// holds the rest of the reply, so a reply of nothing else would nest without end.
    var cards = 0
    private static let deepest = 3
    @State private var picked = 0

    var body: some View {
        // One still being written can have fewer than when it was picked.
        let at = min(picked, max(versions.count - 1, 0))
        let text = versions.indices.contains(at) ? versions[at].text : ""
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: kind.symbol).accessibilityHidden(true)
                Text(verbatim: label).lineLimit(1)
                Spacer(minLength: 0)
                if versions.count > 1 {
                    Menu {
                        Picker("Version", selection: Binding(get: { at }, set: { picked = $0 })) {
                            ForEach(Array(versions.enumerated()), id: \.offset) { i, v in
                                Text(verbatim: v.label).tag(i)
                            }
                        }
                    } label: {
                        HStack(spacing: 3) {
                            Text(verbatim: versions[at].label).lineLimit(1)
                            Image(systemName: "chevron.up.chevron.down").imageScale(.small)
                        }
                    }
                    .accessibilityLabel("Version: \(versions[at].label), \(at + 1) of \(versions.count)")
                }
                if !text.isEmpty { CopyButton(text: text) }
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .frame(minHeight: 28)
            if !fields.isEmpty {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 2) {
                    ForEach(fields, id: \.name) { f in
                        GridRow {
                            Text(verbatim: f.name).foregroundStyle(.secondary)
                            Text(verbatim: f.value)
                        }
                    }
                }
                .font(.subheadline)
                Divider()
            }
            if !text.isEmpty {
                if cards < Self.deepest {
                    MarkdownText(text: text, written: written, files: files, cards: cards + 1)
                } else {
                    Text(verbatim: text)
                }
            }
        }
        .modifier(CardBox())
    }
}

/// A comment Codex attached to lines of a file (the core's `MdBlock.comment`): its title, where,
/// and what it says.
struct CodeCommentCard: View {
    let title: String
    let place: String?
    let text: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Label {
                Text(MarkdownText.inline(title)).font(.subheadline.weight(.semibold))
            } icon: {
                Image(systemName: "text.bubble").font(.caption).foregroundStyle(.secondary)
            }
            if let place {
                Text(verbatim: place).font(.caption.monospaced()).foregroundStyle(.secondary)
            }
            if let text { Text(MarkdownText.inline(text)) }
        }
        .modifier(CardBox())
    }
}

/// What Codex says it did, on a line of its own (the core's `MdBlock.step`): its steps in git as
/// one, whose branch and PR it names, an inbox item over its summary, a chat it started.
struct StepLine: View {
    let icon: StepKind
    let text: String
    let detail: String?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: icon.symbol).font(.caption).foregroundStyle(.secondary).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(MarkdownText.inline(text)).font(.subheadline)
                if let detail {
                    Text(verbatim: detail).font(.footnote).foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A card's edge, as a carousel of slides has it.
private struct CardBox: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.quaternary))
    }
}

private extension CardKind {
    var symbol: String {
        switch self {
        case .email: "envelope"
        case .message: "message"
        case .post: "bubble.left"
        case .document: "doc.text"
        case .slides: "rectangle.on.rectangle"
        case .writing: "pencil"
        case .other: "note.text"
        }
    }
}

private extension StepKind {
    var symbol: String {
        switch self {
        case .staged: "checkmark"
        case .committed: "smallcircle.filled.circle"
        case .branched: "arrow.triangle.branch"
        case .pushed: "arrow.up"
        case .opened, .drafted: "arrow.triangle.pull"
        case .inbox: "tray"
        case .chat: "bubble.left"
        case .browser: "globe"
        case .archived: "archivebox"
        case .other: "bolt"
        }
    }
}

/// A review an agent wrote for Codealong, as the Mac's conversation draws it (Markdown.tsx `Review`):
/// its verdict and how many comments it has along the top, then each comment under the file and line
/// it's about, rather than the JSON it was asked for.
struct ReviewCard: View {
    let verdict: ReviewVerdict?
    let count: String
    let comments: [ReviewComment]
    var files: [SentFile] = []
    var cards = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                if let verdict {
                    Label(verdict.words, systemImage: verdict.symbol)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(verdict.color)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(verdict.color.opacity(0.14), in: .capsule)
                }
                Text(count).font(.caption).foregroundStyle(.secondary)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .accessibilityElement(children: .combine)
            ForEach(Array(comments.enumerated()), id: \.offset) { _, comment in
                Divider()
                VStack(alignment: .leading, spacing: 5) {
                    // The folders give way first: the file's name and the line are what it's about.
                    Text("\(Text(comment.dir).foregroundStyle(.tertiary))\(comment.name)")
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.head)
                        .textSelection(.enabled)
                    MarkdownText(text: "", files: files, cards: cards, read: comment.says)
                        .font(.subheadline)
                }
                .padding(.horizontal, 12)
                .padding(.top, 9)
                .padding(.bottom, 11)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: .rect(cornerRadius: 12))
    }
}

/// What the PR an agent reviewed asks you, as it passes it on (Markdown.tsx `SuggestedAnswers`): each
/// question with the answer it would pick. You answer over the PR's box (`PrAskedCard`).
struct SuggestedAnswersCard: View {
    let count: String
    let questions: [SuggestedAnswer]
    var files: [SentFile] = []
    var cards = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Label(count, systemImage: "questionmark.bubble")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 9)
            ForEach(Array(questions.enumerated()), id: \.offset) { _, asked in
                Divider()
                VStack(alignment: .leading, spacing: 5) {
                    MarkdownText(text: "", files: files, cards: cards, read: asked.question)
                        .font(.subheadline)
                    if let answer = asked.answer {
                        Text("Suggests: \(answer)").font(.caption).foregroundStyle(.secondary)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 9)
                .padding(.bottom, 11)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: .rect(cornerRadius: 12))
    }
}

private extension ReviewVerdict {
    var words: String {
        switch self {
        case .approve: "Approve"
        case .comment: "Comment"
        case .requestChanges: "Request changes"
        }
    }

    var symbol: String {
        switch self {
        case .approve: "checkmark"
        case .comment: "text.bubble"
        case .requestChanges: "plus.forwardslash.minus"
        }
    }

    var color: Color {
        switch self {
        case .approve: .green
        case .comment: .secondary
        case .requestChanges: .red
        }
    }
}
