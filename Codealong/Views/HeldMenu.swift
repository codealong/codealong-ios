import SwiftUI

/// Laid over what's tapped to open it, a menu that stays as it was when it opened. SwiftUI's own
/// redraws while it's open with whatever it's drawn from, and each time goes back to its top: one
/// long enough to scroll couldn't be read while what it lists changed.
struct HeldMenu: UIViewRepresentable {
    /// What's in it, the first at the top: made as it opens.
    let items: () -> [UIMenuElement]

    func makeUIView(context: Context) -> Opener { Opener() }

    func updateUIView(_ opener: Opener, context: Context) { opener.items = items }

    /// As big as what it lies over.
    func sizeThatFits(_ proposal: ProposedViewSize, uiView: Opener, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }

    final class Opener: UIButton {
        var items: () -> [UIMenuElement] = { [] }

        init() {
            super.init(frame: .zero)
            isContextMenuInteractionEnabled = true
            showsMenuAsPrimaryAction = true
        }

        required init?(coder: NSCoder) { fatalError("made in code") }

        override func contextMenuInteraction(_ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
            let menu = UIMenu(children: items())
            let opened = UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { _ in menu }
            // The first at the top, wherever it opens.
            opened.preferredMenuElementOrder = .fixed
            return opened
        }

        /// VoiceOver's double tap opens it too.
        override func accessibilityActivate() -> Bool {
            performPrimaryAction()
            return true
        }
    }
}
