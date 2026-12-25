import SwiftUI
import UniformTypeIdentifiers

/// A file of text, opened here rather than in Quick Look, which draws few of the kinds agents work
/// on: a Rust or a TOML file shows as nothing but its name and size there, and a TypeScript one is
/// taken for a film. Told by what's in it, as its name often says little (`Makefile`, `.env`).
struct TextFile: Identifiable {
    let id = UUID()
    let url: URL
    let text: String
    /// The line what named it points at, counted from 1.
    let line: Int?

    /// Past this a phone is slow to lay out a text's lines; Quick Look says what it is.
    private static let most = 4 << 20

    /// Nil for what isn't text, and what Quick Look draws better than as its text: a table, a
    /// formatted document, a picture written as text.
    init?(_ url: URL, at line: UInt32?) {
        let type = UTType(filenameExtension: url.pathExtension)
        let drawn: [UTType] = [.rtf, .html, .commaSeparatedText, .tabSeparatedText, .image, .pdf, .usdz, .vCard, .calendarEvent]
        if let type, drawn.contains(where: type.conforms(to:)) { return nil }
        guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= Self.most,
              let data = try? Data(contentsOf: url), !data.contains(0), let text = String(data: data, encoding: .utf8) else { return nil }
        self.url = url
        self.text = text
        self.line = line.map(Int.init)
    }

    /// Where its line is in it, without the break that ends it; nil where it has none so far along.
    var range: NSRange? {
        guard let line, line > 0 else { return nil }
        let all = text as NSString
        var start = 0
        for _ in 1..<line {
            let next = NSMaxRange(all.lineRange(for: NSRange(location: start, length: 0)))
            guard next < all.length else { return nil }
            start = next
        }
        var end = 0
        all.getLineStart(nil, end: nil, contentsEnd: &end, for: NSRange(location: start, length: 0))
        return NSRange(location: start, length: end - start)
    }
}

/// A file of text over the page it was opened from: to read, select and share.
struct TextPreview: View {
    let file: TextFile
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            TextLines(file: file)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(file.url.lastPathComponent)
                .navigationSubtitle(file.range == nil ? "" : "Line \(file.line ?? 0)")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarLeading) { ShareLink(item: file.url) }
                    ToolbarItem(placement: .confirmationAction) { Button(role: .close) { dismiss() } }
                }
        }
    }
}

/// Its words as written, in one size, long lines wrapping. UIKit's, since SwiftUI's Text lays out all
/// of a long file at once and can't be scrolled to a line of it.
private struct TextLines: UIViewRepresentable {
    let file: TextFile

    func makeUIView(context: Context) -> LinesView {
        let view = LinesView(usingTextLayoutManager: false)
        view.isEditable = false
        view.alwaysBounceVertical = true
        view.backgroundColor = .systemBackground
        view.textContainerInset = UIEdgeInsets(top: 12, left: 12, bottom: 24, right: 12)
        let font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: .monospacedSystemFont(ofSize: 13, weight: .regular))
        let words = NSMutableAttributedString(string: file.text, attributes: [.font: font, .foregroundColor: UIColor.label])
        if let range = file.range {
            words.addAttribute(.backgroundColor, value: UIColor.tintColor.withAlphaComponent(0.18), range: range)
            view.shows = range
        }
        view.attributedText = words
        return view
    }

    func updateUIView(_ view: LinesView, context: Context) {}
}

/// Opens on a line, a third of the way down, once it knows how tall it is.
private final class LinesView: UITextView {
    var shows: NSRange?

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let range = shows, bounds.height > 0, window != nil else { return }
        shows = nil
        layoutManager.ensureLayout(forCharacterRange: NSRange(location: 0, length: NSMaxRange(range)))
        let glyphs = layoutManager.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        let top = layoutManager.boundingRect(forGlyphRange: glyphs, in: textContainer).minY + textContainerInset.top
        let first = -adjustedContentInset.top
        let last = max(first, contentSize.height + adjustedContentInset.bottom - bounds.height)
        contentOffset.y = min(max(top - bounds.height / 3, first), last)
    }
}
