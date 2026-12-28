import SwiftUI

/// Draws what it's given as a view of its own, rather than while the page it's on is being drawn.
///
/// The main thread of an iPhone has 1 MB of stack, and SwiftUI can draw a page again right where
/// something it shows changes, on top of all that led to the change: a snooze picked from a menu
/// slides the page away, say. A big part of a page drawn within the page's own `body` adds what both
/// take, and the session's page with its menu ran out there, which ends the app. (The simulator
/// gives it 8 MB unless told otherwise: `STACK=1` in scripts/build.sh.)
struct Apart<Content: View>: View {
    @ViewBuilder let content: () -> Content

    var body: some View { content() }
}
