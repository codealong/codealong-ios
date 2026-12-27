import ActivityKit
import AppIntents
import Foundation

/// The Live Activity while a session listens through this phone (`Listening`), or you're talking with
/// one or with the queue (`Calling`): iOS shows it for as long as the microphone is on behind a locked
/// screen, and it's what says so and stops it, here and on the Watch.
struct ListeningAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// The last thing said.
        var said = ""
        /// Why nothing is heard now.
        var problem: String?
        /// What a talk with the queue is about to do, the first to be done first: as many as the card
        /// has room to stop, the rest coming up as those go.
        var acts: [Act]?

        static let mostActs = 2
        /// The most of an act's words, and of what was said: iOS takes 4 KB of the card in all.
        static let actBytes = 400
        static let saidBytes = 800
    }

    /// Something about to be done as you, which the card has a button to stop.
    struct Act: Codable, Hashable {
        var id: String
        var label: String
        /// The time you have to stop it, over which its bar fills by itself.
        var began: Date
        var ends: Date
        /// How much of that has gone, while it stands still: you're speaking.
        var held: Double?
    }

    /// The session's title and emblem (its picture where the extension can read it, by its file name,
    /// as `QueueGlance.Row` has it), and what it does with what it hears ("Taking notes").
    var title: String
    var emoji: String?
    var picture: String?
    var what: String
    var since: Date
    /// It's a call (`Calling`), which its button ends. None on a card from before there were any.
    var call: Bool?
}

extension String {
    /// Its start, in no more than `most` bytes, none of its letters cut in two.
    func fitting(_ most: Int) -> String {
        guard utf8.count > most else { return self }
        var (kept, bytes) = ("", 0)
        for letter in self {
            bytes += String(letter).utf8.count
            guard bytes <= most - 3 else { break }
            kept.append(letter)
        }
        return kept + "…"
    }
}

/// Stops what a talk with the queue is about to do, from the same places: iOS runs it in the app.
struct StopAct: LiveActivityIntent {
    static let title: LocalizedStringResource = "Cancel"
    static let description = IntentDescription("Stops what Talk is about to do.")
    static let isDiscoverable = false
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed

    @Parameter(title: "Which") var act: String
    /// When the talk on the card began: another begun since has acts of its own by the same names.
    @Parameter(title: "Began") var since: Date

    init() {}
    init(act: String, since: Date) { (self.act, self.since) = (act, since) }

    @MainActor func perform() async throws -> some IntentResult {
        ListeningStopper.stop(act: act, since: since)
        return .result()
    }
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
