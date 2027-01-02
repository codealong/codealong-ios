import SwiftUI
import UIKit

/// What agents write, in Markdown, as the Mac's conversation draws it: headings, lists, quotes,
/// code blocks, tables, rules and paragraphs. The core reads the blocks and settles the links (its
/// `markdown`, the Mac's Markdown.tsx rules); each block's text is inline Markdown, which
/// SwiftUI's Text draws with its emphasis, code spans and links. What's indented under a list's
/// item is indented under it here, as deep as lists nest.
struct MarkdownText: View {
    let text: String
    /// A prompt of yours (`PromptText`), kept as you typed it: its lines stay lines (the core's
    /// `prompt_markdown`), a blank line between blocks is a line's height, as it was before prompts
    /// were drawn as Markdown, and it's only as wide as it needs to be, in its bubble. Code and
    /// tables stand on the page's color there, the bubble's tint being theirs elsewhere.
    var written = false
    /// Local files linked in this message (`Item.files`), so matching file links become clickable
    /// `codealong://sent/…` links the phone can download and open in Quick Look.
    var files: [SentFile] = []
    /// How many cards it's in (`DirectiveCard`).
    var cards = 0
    /// Its blocks, where the core has read them already (a review's comment).
    var read: [MdPart]?
    /// In a table's cell, which is as wide as its column: its words, or a list and the words around
    /// it, close together.
    var inCell = false
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 20
    @Environment(\.repoHere) private var here

    var body: some View {
        VStack(alignment: .leading, spacing: written ? lineHeight : inCell ? 4 : 8) {
            ForEach(Array((read ?? MarkdownCache.parts(text, written: written, files: files, here: here)).enumerated()), id: \.offset) { _, part in
                block(part.block, depth: Int(part.depth))
                    .padding(.leading, CGFloat(part.depth) * 18)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: written || inCell ? nil : .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func block(_ block: MdBlock, depth: Int) -> some View {
        switch block {
        case .heading(let level, let s):
            // With more room over it than between paragraphs, so it stands apart from words in bold,
            // which lead a paragraph as often, and heads what's under it.
            Text(Self.inline(s))
                .font(level == 1 ? .title2.weight(.semibold) : level == 2 ? .title3.weight(.semibold) : .headline)
                .padding(.top, 8)
                .accessibilityAddTraits(.isHeader)
        case .paragraph(let s):
            Text(Self.inline(s))
        case .list(let ordered, let start, let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { i, s in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        // Verbatim, as written: a localized number would read 1,244.
                        Text(verbatim: ordered ? "\(Int(start) + i)." : depth == 0 ? "•" : depth == 1 ? "◦" : "▪").foregroundStyle(.secondary).monospacedDigit()
                        Text(Self.inline(s))
                    }
                }
            }
        case .quote(let s):
            Text(Self.inline(s))
                .foregroundStyle(.secondary)
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    Capsule().fill(.quaternary).frame(width: 3)
                }
        case .code(let s, let run):
            // A prompt's blocks are yours, not commands its agent wrote for you to run.
            CodeView(text: s, run: written ? .no : run, onPage: written)
        case .table(let align, let head, let rows):
            TableView(align: align, head: head, rows: rows, onPage: written)
        case .rule:
            Divider().padding(.vertical, 4)
        case .carousel(let slides):
            CarouselView(slides: slides, written: written, files: files, cards: cards)
        case .picture(let file, let alt):
            // Read from its Mac and shown in its place, as a picture an agent sends you is.
            // Its own view for each picture, so a slide's in a carousel isn't the last one's.
            SentFilesView(files: [file], caption: nil, label: alt.isEmpty ? nil : alt)
                .id("\(file.cursor) \(file.n) \(file.index) \(file.changed)")
        case .card(let kind, let label, let fields, let versions):
            DirectiveCard(kind: kind, label: label, fields: fields, versions: versions, written: written, files: files, cards: cards)
        case .comment(let title, let place, let text):
            CodeCommentCard(title: title, place: place, text: text)
        case .review(let verdict, let count, let comments):
            ReviewCard(verdict: verdict, count: count, comments: comments, files: files, cards: cards)
        case .asked(let count, let questions):
            SuggestedAnswersCard(count: count, questions: questions, files: files, cards: cards)
        case .step(let icon, let text, let detail):
            StepLine(icon: icon, text: text, detail: detail)
        }
    }

    /// Inline Markdown as a button draws it: its links are only their words, since a tap on one is
    /// a tap on the button.
    static func label(_ s: String) -> AttributedString {
        var words = inline(s)
        words.link = nil
        return words
    }

    static func inline(_ s: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard var words = try? AttributedString(markdown: s, options: options) else { return AttributedString(s) }
        // A commit by its hash is quieter than a link its writer made, as the Mac draws one: a reply
        // can name one a line.
        for run in words.runs {
            guard let link = run.link, namesCommit(words: String(words[run.range].characters), url: link.absoluteString) else { continue }
            words[run.range].foregroundColor = .secondary
            words[run.range].underlineStyle = .init(pattern: .dot)
        }
        return words
    }
}

/// Slides to go through one at a time, as an Antigravity artifact writes them (light and dark
/// mocks, a walkthrough's steps) and the Mac's Markdown.tsx `Carousel` shows them: which slide of
/// how many, with arrows to the one before and after, over the slide, each its own Markdown.
private struct CarouselView: View {
    let slides: [String]
    /// In a prompt of yours, each slide is drawn as your prompt is (`MarkdownText.written`).
    var written = false
    var files: [SentFile] = []
    var cards = 0
    @State private var at = 0

    var body: some View {
        let index = min(at, max(slides.count - 1, 0))
        VStack(alignment: .leading, spacing: 8) {
            if slides.count > 1 {
                HStack(spacing: 14) {
                    Text(verbatim: "Slide \(index + 1) of \(slides.count)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                    Spacer()
                    Button("Previous slide", systemImage: "chevron.left") { at = max(0, index - 1) }
                        .disabled(index == 0)
                    Button("Next slide", systemImage: "chevron.right") { at = min(slides.count - 1, index + 1) }
                        .disabled(index >= slides.count - 1)
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
            }
            if slides.indices.contains(index) {
                MarkdownText(text: slides[index], written: written, files: files, cards: cards)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.quaternary))
    }
}

/// The blocks of each text drawn lately, so a conversation that redraws doesn't read its messages
/// again. A reply being written goes in afresh with every piece, so it's cleared now and then.
@MainActor
private enum MarkdownCache {
    private static var read: [String: [MdPart]] = [:]
    private static var withFiles: [String: [MdPart]] = [:]
    private static var prompts: [String: [MdPart]] = [:]
    /// The repos they were read in, by the number that starts their keys: another's PRs and commits
    /// are others, and a page slid in beside this one can be about another.
    private static var repos: [RepoHere?] = []

    static func parts(_ text: String, written: Bool, files: [SentFile] = [], here: RepoHere?) -> [MdPart] {
        let repo = repos.firstIndex(of: here) ?? {
            // A Mac's PRs change as the day goes, so what was read by the ones before goes in time.
            if repos.count >= 8 {
                repos.removeAll()
                read.removeAll()
                withFiles.removeAll()
                prompts.removeAll()
            }
            repos.append(here)
            return repos.count - 1
        }()
        let place = "\(repo)\0\(text)"
        if written {
            if let parts = prompts[place] { return parts }
            let parts = promptMarkdown(text: text, here: here)
            if prompts.count > 400 { prompts.removeAll() }
            prompts[place] = parts
            return parts
        }
        if !files.isEmpty {
            let key = "\(files.map { "\($0.cursor):\($0.n):\($0.index):\($0.changed):\($0.path)" }.joined(separator: "\n"))\0\(place)"
            if let parts = withFiles[key] { return parts }
            let parts = markdownWithFiles(text: text, files: files, here: here)
            if withFiles.count > 400 { withFiles.removeAll() }
            withFiles[key] = parts
            return parts
        }
        if let parts = read[place] { return parts }
        let parts = markdownWithFiles(text: text, files: [], here: here)
        if read.count > 400 { read.removeAll() }
        read[place] = parts
        return parts
    }
}

/// A fenced code block: as written, scrolling sideways, with a button that copies it, and one
/// that runs it on the session's Mac when it's shell commands and the page says where they run
/// (`RunPlace`), as the Mac's Run beside a shell block does.
struct CodeView: View {
    let text: String
    var run: CodeRun = .no
    /// On the page's color, in a prompt's tinted bubble.
    var onPage = false
    @Environment(\.runPlace) private var place

    var body: some View {
        let runs = place.map { offersRun(in: $0) } ?? false
        ScrollView(.horizontal) {
            Text(text)
                .font(.caption.monospaced())
                .padding(8)
                .padding(.trailing, runs ? 56 : 28)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(onPage ? AnyShapeStyle(.background) : AnyShapeStyle(.background.secondary), in: .rect(cornerRadius: 8))
        .overlay(alignment: .topTrailing) {
            HStack(spacing: 0) {
                if runs, let place {
                    // A block led by `!` runs as `!` in the box does; any other without its comments.
                    RunButton(text: text, block: run != .typed, place: place)
                }
                CopyButton(text: text)
            }
        }
    }

    /// One with no language runs only when each of its lines starts with a command its Mac has,
    /// once the Mac has said which it has.
    private func offersRun(in place: RunPlace) -> Bool {
        switch run {
        case .block, .typed: true
        case .ifCommands: place.commandsKnown && place.conversation.isCommandBlock(text: text)
        case .no: false
        }
    }
}

/// A table. One of a few columns fits the screen, its cells wrapping; a wider one keeps its cells
/// to a width a phone can read and scrolls sideways, as the Mac's scrolls when its words can't fit.
private struct TableView: View {
    let align: [MdAlign]
    let head: [[MdPart]]
    let rows: [[[MdPart]]]
    /// On the page's color, in a prompt's tinted bubble.
    var onPage = false
    /// Columns that fit a phone's width with their cells wrapping.
    private let fits = 4
    /// In a table that scrolls, a cell wraps past this, so one long cell doesn't make a column a
    /// screen wide.
    private let widest: CGFloat = 200

    var body: some View {
        Group {
            if head.count <= fits {
                grid.padding(10)
            } else {
                ScrollView(.horizontal) { grid.padding(10) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(onPage ? AnyShapeStyle(.background) : AnyShapeStyle(.background.secondary), in: .rect(cornerRadius: 8))
    }

    private var grid: some View {
            // A row's cells start at its top, as the Mac's do, however long one of them is. The header's
            // stay in the middle: SwiftUI can leave it a line more than it needs.
            Grid(alignment: .topLeading, horizontalSpacing: 14, verticalSpacing: 6) {
                GridRow(alignment: .center) {
                    ForEach(head.indices, id: \.self) { j in
                        cell(head[j], column: j)
                            .fontWeight(.semibold)
                            .gridColumnAlignment(alignment(j))
                    }
                }
                Divider()
                ForEach(rows.indices, id: \.self) { k in
                    GridRow {
                        ForEach(rows[k].indices, id: \.self) { j in
                            cell(rows[k][j], column: j)
                        }
                    }
                    if k < rows.count - 1 { Divider().opacity(0.5) }
                }
            }
            .font(.subheadline)
    }

    private func cell(_ parts: [MdPart], column j: Int) -> some View {
        MarkdownText(text: "", read: parts, inCell: true)
            .multilineTextAlignment(textAlignment(j))
            .frame(maxWidth: head.count <= fits ? nil : widest, alignment: Alignment(horizontal: alignment(j), vertical: .center))
            .fixedSize(horizontal: false, vertical: true)
    }

    private func alignment(_ j: Int) -> HorizontalAlignment {
        switch align.indices.contains(j) ? align[j] : .plain {
        case .center: .center
        case .right: .trailing
        case .left, .plain: .leading
        }
    }

    private func textAlignment(_ j: Int) -> TextAlignment {
        switch alignment(j) {
        case .center: .center
        case .trailing: .trailing
        default: .leading
        }
    }
}

/// Copies text, and says so for a moment.
struct CopyButton: View {
    let text: String
    @State private var copied = false

    var body: some View {
        Button {
            UIPasteboard.general.string = text
            copied = true
            Task {
                try? await Task.sleep(for: .seconds(1.5))
                copied = false
            }
        } label: {
            Image(systemName: copied ? "checkmark" : "doc.on.doc")
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(width: 28, height: 28)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(copied ? "Copied" : "Copy")
    }
}
