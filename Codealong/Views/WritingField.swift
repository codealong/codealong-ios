import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A field of up to a few lines that takes a copied image as well as words, as Messages' does:
/// Paste in its menu, or ⌘V, attaches what was copied when it's an image. SwiftUI's TextField
/// offers no Paste for an image alone, hence UIKit's text view under it. Pasting from the menu
/// or the keyboard is yours, so iOS doesn't ask whether the app may.
struct WritingField: View {
    @Binding var text: String
    /// It has the keyboard: set to give it, cleared to put it away.
    @Binding var focused: Bool
    /// What VoiceOver calls it; the placeholder is the caller's, drawn behind it.
    let label: String
    var style: UIFont.TextStyle = .body
    var lines = 6
    var editable = true
    /// Takes each image pasted, in order, or nil for one that couldn't be read; nil where none
    /// can go, when Paste takes only words.
    var pasted: ((Data?) -> Void)?
    /// Images pasted and still being read, counted in with the caller's photos so what's sent
    /// waits for them: one copied on a Mac comes over the network.
    var reading: Binding<Int> = .constant(0)
    /// Told where the cursor is (in UTF-16, as UIKit counts), and in what words, as you write or move it.
    var cursor: ((Int, String) -> Void)?
    /// Where the cursor is to go in the words as they are now, set to put it there: nil once it has.
    var cursorTo: Binding<Int?> = .constant(nil)
    /// The session it writes to, whose conversation's words iOS isn't to change (`Corrections`).
    var session: String?
    /// ⌘⏎ on a keyboard.
    var commandReturn: (() -> Void)?
    /// ⌥⌘⏎ on a keyboard.
    var optionCommandReturn: (() -> Void)?
    @Environment(\.dynamicTypeSize) private var size
    @Environment(Store.self) private var store

    var body: some View {
        let font = font
        let baseline = font.ascender
        Words(field: self, font: font, store: store)
            // Its first line's baseline, as a TextField reports it, for what sits beside it.
            .alignmentGuide(.firstTextBaseline) { _ in baseline }
    }

    private var font: UIFont {
        UIFont.preferredFont(forTextStyle: style, compatibleWith: UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(size)))
    }
}

private struct Words: UIViewRepresentable {
    let field: WritingField
    let font: UIFont
    let store: Store

    func makeUIView(context: Context) -> FieldView {
        let view = FieldView()
        view.delegate = context.coordinator
        view.backgroundColor = .clear
        view.tintColor = UIColor(Color.accentColor)
        // Its words start where SwiftUI's would, with no margin of their own.
        view.textContainerInset = .zero
        view.textContainer.lineFragmentPadding = 0
        view.isScrollEnabled = false
        // What's written here goes to an agent as it was typed: iOS would make the two dashes of
        // --force one long one, and curl the quotes in a command.
        view.smartDashesType = .no
        view.smartQuotesType = .no
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return view
    }

    func updateUIView(_ view: FieldView, context: Context) {
        context.coordinator.field = field
        // Each only when it changed: setting one restyles the words, and would end what's being
        // composed (marked text) too.
        if view.font != font { view.font = font }
        let color: UIColor = field.editable ? .label : .secondaryLabel
        if view.textColor != color { view.textColor = color }
        view.accessibilityLabel = field.label
        view.pasted = field.pasted
        view.reading = field.reading
        view.commandReturn = field.commandReturn
        view.optionCommandReturn = field.optionCommandReturn
        // By what's written, so a prediction showing after it isn't taken away at each update.
        if view.written != field.text {
            context.coordinator.setting = true
            view.text = field.text
            context.coordinator.setting = false
            context.coordinator.corrections.startAgain()
        }
        if let at = field.cursorTo.wrappedValue {
            context.coordinator.setting = true
            view.selectedRange = NSRange(location: min(at, (view.text as NSString).length), length: 0)
            context.coordinator.setting = false
            let to = field.cursorTo
            Task { @MainActor in to.wrappedValue = nil }
        }
        view.wantsFocus = field.focused
        view.wantsEditing = field.editable
        // After this update: giving or taking the keyboard tells the coordinator at once, and has
        // UIKit ask SwiftUI's own views whether they'd take it, which they're being worked out to
        // say. That cycle froze the app as a message went, and a field that can't be written in
        // any more puts the keyboard away by itself, so that waits too.
        if (field.focused && field.editable) != view.isFirstResponder || field.editable != view.isEditable {
            Task { @MainActor in view.follow() }
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView view: FieldView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite else { return nil }
        let fits = view.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let most = (font.lineHeight * CGFloat(field.lines)).rounded(.up)
        // Past its lines it scrolls; under them it's as tall as its words, so it never scrolls.
        view.isScrollEnabled = fits > most
        return CGSize(width: width, height: min(fits, most))
    }

    func makeCoordinator() -> Coordinator { Coordinator(field: field, store: store) }

    final class Coordinator: NSObject, UITextViewDelegate {
        var field: WritingField

        private let store: Store
        let corrections = Corrections()
        /// Its words are being set from outside, which moves the cursor within SwiftUI's update: not
        /// told, since that would change what it's drawing.
        var setting = false
        /// When the words its corrections go by were last read, and the session they're for.
        private var read: (at: Date, session: String?)?

        init(field: WritingField, store: Store) {
            self.field = field
            self.store = store
            corrections.keep = { store.keepWord($0) }
        }

        func textViewDidChange(_ view: UITextView) {
            let written = (view as? FieldView)?.written ?? view.text ?? ""
            field.text = written
            corrections.changed(written, undoing: view.undoManager?.isUndoing == true, language: view.textInputMode?.primaryLanguage)
            readWords()
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            guard !setting, let cursor = field.cursor else { return }
            cursor(NSMaxRange(view.selectedRange), (view as? FieldView)?.written ?? view.text ?? "")
        }

        func textViewDidBeginEditing(_ view: UITextView) {
            if !field.focused { field.focused = true }
            readWords()
        }

        /// Reads the words its corrections go by, again as you go on writing: the agent may have
        /// said more since.
        private func readWords() {
            if let read, read.session == field.session, read.at.timeIntervalSinceNow > -20 { return }
            let session = field.session
            if read?.session != session { corrections.vocabulary = nil }
            read = (.now, session)
            Task {
                let words = await store.vocabulary(session)
                if field.session == session { corrections.vocabulary = words }
            }
        }

        func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
            let language = view.textInputMode?.primaryLanguage
            // iOS replacing a word by itself, or with one you picked over the keyboard. What's
            // selected is replaced by what you type or paste, and dictation, Writing Tools and
            // text being composed go over their own words as they work them out.
            guard range.length > 0, !text.isEmpty, view.selectedRange.length == 0, language != "dictation", !view.isWritingToolsActive,
                  view.markedTextRange == nil || (view as? FieldView)?.written != view.text,
                  let typed = (view.text as NSString?)?.substring(with: range),
                  let instead = corrections.instead(of: text, for: typed, at: range.location, language: language) else { return true }
            if instead != typed, let start = view.position(from: view.beginningOfDocument, offset: range.location),
               let end = view.position(from: start, offset: range.length), let words = view.textRange(from: start, to: end) {
                view.replace(words, withText: instead)
            }
            return false
        }

        func textViewDidEndEditing(_ view: UITextView) {
            if field.focused { field.focused = false }
        }
    }

    final class FieldView: UITextView {
        var pasted: ((Data?) -> Void)?
        var reading: Binding<Int> = .constant(0)
        var commandReturn: (() -> Void)?
        var optionCommandReturn: (() -> Void)?
        /// Whether it should have the keyboard, kept for when it's in a window to take it.
        var wantsFocus = false
        /// Whether it can be written in, which it's made after the update that says so (`follow`).
        var wantsEditing = true

        /// The marked text is what iOS predicts you'll write next, not what you're composing.
        private var predicting = false

        /// The words iOS predicts you'll write next, while they show: it puts them in the text
        /// itself, after the cursor, as marked text, before you take them with a space.
        private var predicted: UITextRange? { predicting ? markedTextRange : nil }

        /// iOS gives a prediction here in its grey, with the cursor before it. Text being composed
        /// (Japanese, say) is marked too, and the cursor can be before that as well, but it's
        /// yours and not grey: taking it for a prediction would lose what you wrote.
        override func setAttributedMarkedText(_ marked: NSAttributedString?, selectedRange: NSRange) {
            predicting = if let marked, marked.length > 0, selectedRange == NSRange(location: 0, length: 0) {
                marked.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? UIColor == .systemGray
            } else {
                false
            }
            super.setAttributedMarkedText(marked, selectedRange: selectedRange)
        }

        override func setMarkedText(_ marked: String?, selectedRange: NSRange) {
            predicting = false
            super.setMarkedText(marked, selectedRange: selectedRange)
        }

        /// What's been written in it, without what's predicted: sending that too would send words
        /// you never wrote.
        var written: String {
            guard let predicted else { return text }
            let range = NSRange(location: offset(from: beginningOfDocument, to: predicted.start), length: offset(from: predicted.start, to: predicted.end))
            return (text as NSString).replacingCharacters(in: range, with: "")
        }

        /// Putting the keyboard away would take what's predicted as if you had, so it goes first.
        override func resignFirstResponder() -> Bool {
            if predicted != nil { setMarkedText("", selectedRange: NSRange(location: 0, length: 0)) }
            return super.resignFirstResponder()
        }

        /// Can be written in or not as `wantsEditing` says, and takes the keyboard or puts it away
        /// as `wantsFocus` does; one that can't be written in doesn't keep it, as a disabled
        /// TextField doesn't. Not for `updateUIView` to call, which is within SwiftUI's update.
        func follow() {
            let focus = wantsFocus && wantsEditing
            if !focus, isFirstResponder { _ = resignFirstResponder() }
            if isEditable != wantsEditing {
                isEditable = wantsEditing
                isUserInteractionEnabled = wantsEditing
            }
            if focus, !isFirstResponder, window != nil { _ = becomeFirstResponder() }
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            follow()
        }

        /// Swiping back to a page whose field had the keyboard, UIKit gives it back as the swipe
        /// begins, but SwiftUI makes no room for a keyboard that comes while the page is still
        /// sliding in, nor once it's in: the quick search's start bar stayed under it. So the
        /// field takes it once the page is in, where SwiftUI does: only on the page it ends on,
        /// so a swipe let go, or a sheet dragged down and let go, gives the keyboard to nothing
        /// under it (a sheet's page is still in the window).
        override func becomeFirstResponder() -> Bool {
            // Asked for here, it wants it already; and nothing can be tapped while a page slides.
            if !wantsFocus, let coordinator = controller?.transitionCoordinator {
                coordinator.animate(alongsideTransition: nil) { [weak self] context in
                    guard let shown = context.viewController(forKey: context.isCancelled ? .from : .to) else { return }
                    Task { @MainActor in
                        guard let self, self.window != nil, !self.isFirstResponder, self.isOn(shown) else { return }
                        _ = self.becomeFirstResponder()
                    }
                }
                return false
            }
            return super.becomeFirstResponder()
        }

        /// The view controller it's in, whose transition (a swipe back, say) is under way.
        private var controller: UIViewController? {
            var responder = next
            while let r = responder {
                if let controller = r as? UIViewController { return controller }
                responder = r.next
            }
            return nil
        }

        /// Whether it's on that page: in its view controller or one inside it.
        private func isOn(_ page: UIViewController) -> Bool {
            var inside = controller
            while let c = inside {
                if c === page { return true }
                inside = c.parent
            }
            return false
        }

        /// Copied words paste as words; an image alone attaches.
        private var pastesImages: Bool {
            let board = UIPasteboard.general
            return pasted != nil && board.hasImages && !board.hasStrings
        }

        override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
            if action == #selector(paste(_:)) && pastesImages { return true }
            if action == #selector(commandReturned) { return commandReturn != nil }
            if action == #selector(optionCommandReturned) { return optionCommandReturn != nil }
            return super.canPerformAction(action, withSender: sender)
        }

        override func paste(_ sender: Any?) {
            guard pastesImages, let pasted else { return super.paste(sender) }
            let images = UIPasteboard.general.itemProviders.filter { $0.hasItemConformingToTypeIdentifier(UTType.image.identifier) }
            let reading = reading
            reading.wrappedValue += images.count
            Task { @MainActor in
                for image in images {
                    let data = await Self.data(of: image)
                    reading.wrappedValue -= 1
                    pasted(data)
                }
            }
        }

        private static func data(of image: NSItemProvider) async -> Data? {
            await withCheckedContinuation { done in
                _ = image.loadDataRepresentation(for: .image) { @Sendable data, _ in done.resume(returning: data) }
            }
        }

        override var keyCommands: [UIKeyCommand]? {
            let send = UIKeyCommand(input: "\r", modifierFlags: .command, action: #selector(commandReturned))
            let sendDone = UIKeyCommand(input: "\r", modifierFlags: [.command, .alternate], action: #selector(optionCommandReturned))
            send.wantsPriorityOverSystemBehavior = true
            sendDone.wantsPriorityOverSystemBehavior = true
            return (super.keyCommands ?? []) + [send, sendDone]
        }

        @objc private func commandReturned() {
            commandReturn?()
        }

        @objc private func optionCommandReturned() {
            optionCommandReturn?()
        }
    }
}
