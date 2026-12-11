import SwiftUI

/// An alert that comes up over whatever is showing: the list, a session or a PR, or a sheet over
/// them, without closing any of it. SwiftUI's own couldn't: on the list it waited while a page
/// covered the list, and on the stack or a page it closed the sheet or alert open there to show
/// itself. While another alert or dialog is up, it waits its turn.
struct OnTopAlert {
    /// What it's about: a change with the same id changes the one up in place.
    let id: String
    let title: String
    var message: String?
    var actions: [Action]

    struct Action {
        let title: String
        var style: UIAlertAction.Style = .default
        let run: @MainActor () -> Void
    }
}

/// Shows `alert` while it isn't nil, from the window it's in, and takes it away once it is.
struct AlertOnTop: UIViewRepresentable {
    let alert: OnTopAlert?

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.view = view
        context.coordinator.want(alert)
    }

    func makeCoordinator() -> Shower { Shower() }

    @MainActor final class Shower {
        weak var view: UIView?
        private var wanted: OnTopAlert?
        private var shown: (controller: UIAlertController, id: String)?
        private var watching: Task<Void, Never>?

        func want(_ alert: OnTopAlert?) {
            wanted = alert
            show()
            // Looked at again until it's answered: what's on top changes with nothing here to say
            // so (another alert closes, or the sheet it was over closes and takes it with it).
            guard alert != nil, watching == nil else { return }
            watching = Task { [weak self] in
                while true {
                    try? await Task.sleep(for: .milliseconds(400))
                    guard let self, self.wanted != nil else { break }
                    self.show()
                }
                self?.watching = nil
            }
        }

        private func show() {
            if let s = shown, s.controller.presentingViewController == nil, !s.controller.isBeingPresented {
                shown = nil
            }
            guard let wanted else {
                if let s = shown, !s.controller.isBeingDismissed { s.controller.dismiss(animated: true) }
                shown = nil
                return
            }
            if let s = shown {
                guard !s.controller.isBeingDismissed else { return }
                if s.id == wanted.id {
                    s.controller.title = wanted.title
                    s.controller.message = wanted.message
                } else {
                    // Something else is asked now: this one goes first, and it comes up after.
                    s.controller.dismiss(animated: true)
                    shown = nil
                }
                return
            }
            guard let top = freeTop() else { return }
            let controller = UIAlertController(title: wanted.title, message: wanted.message, preferredStyle: .alert)
            for action in wanted.actions {
                controller.addAction(UIAlertAction(title: action.title, style: action.style) { _ in action.run() })
            }
            top.present(controller, animated: true)
            shown = (controller, wanted.id)
        }

        /// What's on top of the window, where nothing is coming or going and no other alert or
        /// dialog is up.
        private func freeTop() -> UIViewController? {
            guard var top = view?.window?.rootViewController else { return nil }
            while let next = top.presentedViewController { top = next }
            if top is UIAlertController || top.isBeingPresented || top.isBeingDismissed { return nil }
            return top
        }
    }
}
