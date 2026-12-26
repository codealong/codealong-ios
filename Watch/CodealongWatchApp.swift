import SwiftUI

/// Codealong on the Watch: talk to a session, a bot or a new session, and see what comes back. The
/// iPhone does the reading and the sending (`Wrist`).
@main
struct CodealongWatchApp: App {
    @State private var wrist = Wrist()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            TalkList().environment(wrist)
        }
        .onChange(of: scenePhase, initial: true) { _, phase in
            if phase == .active { Task { await wrist.refresh() } }
        }
    }
}
