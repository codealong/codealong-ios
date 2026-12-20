import SwiftUI

/// Done after turn: a session its Mac marks done once the turn it's taking finishes with nothing
/// left for you, as its row, its page and their menus have it (the core's done_after.rs).
extension DoneAfterNote {
    var symbol: String { armed ? "checkmark.circle" : "exclamationmark.circle" }
    var tint: Color { armed ? .green : .orange }
}

/// A menu's Done after this turn, or calling it off while it's on, as the Mac's menu has them.
struct DoneAfterButton: View {
    let note: DoneAfterNote?
    /// Asks for it on (true) or off.
    let set: (Bool) -> Void

    var body: some View {
        let armed = note?.armed == true
        Button(armed ? "Cancel done after turn" : "Done after this turn", systemImage: armed ? "xmark.circle" : "clock.badge.checkmark") { set(!armed) }
    }
}

/// On a session's page, above its box: that it's marked done once this turn finishes, with Cancel
/// beside it where this phone can act on it there, as a click on the Mac's chip calls it off; or
/// why it wasn't after all.
struct DoneAfterLine: View {
    let note: DoneAfterNote
    /// Calls it off; none where it can't be from here, or it isn't on.
    let cancel: (() -> Void)?
    /// It's being asked of its Mac.
    var asking = false

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            SessionNote(words: note.says, symbol: note.symbol, tint: note.tint)
            if note.armed, let cancel {
                Button("Cancel", action: cancel)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(asking)
                    .accessibilityLabel("Cancel done after turn")
            }
        }
    }
}
