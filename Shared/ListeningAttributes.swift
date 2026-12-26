import ActivityKit
import AppIntents
import Foundation

/// The Live Activity while a session listens through this phone (`Listening`), or you're on a call with
/// one (`Calling`): iOS shows it for as
/// long as the microphone is on behind a locked screen, and it's what says so and stops it, here and
/// on the Watch.
struct ListeningAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// The last thing said.
        var said = ""
        /// Why nothing is heard now.
        var problem: String?
    }

    /// The session's title and emblem (its picture where the extension can read it, by its file name,
    /// as `QueueGlance.Row` has it), and what it does with what it hears ("Taking notes").
    var title: String
    var emoji: String?
    var picture: String?
    var what: String
    var since: Date
    /// It's a call (`Calling`), which its button hangs up. None on a card from before there were any.
    var call: Bool?
}

/// Stops listening, from the lock screen, the Dynamic Island or the Watch: iOS runs it in the app.
struct StopListening: LiveActivityIntent {
    static let title: LocalizedStringResource = "Stop Listening"
    static let description = IntentDescription("Turns the microphone off and has the session finish up.")
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed

    /// When the listening on the card began: one begun since goes on.
    @Parameter(title: "Began") var since: Date?

    init() {}
    init(since: Date) { self.since = since }

    @MainActor func perform() async throws -> some IntentResult {
        await ListeningStopper.run(since)
        return .result()
    }
}
