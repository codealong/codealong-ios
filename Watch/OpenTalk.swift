import AppIntents

/// Opens the Watch app from outside it: Control Center, the Action button, Siri.
struct OpenTalk: AppIntent {
    static let title: LocalizedStringResource = "Talk to Codealong"
    static let description = IntentDescription("Opens Codealong to talk to a session, a bot or a new session.")
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult { .result() }
}
