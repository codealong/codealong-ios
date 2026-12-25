import AppIntents

/// Refresh on the Live Activity, on the phone or the Watch: iOS runs the app behind for it, opening
/// nothing, and the app asks the Macs how things stand. It only reads, so it runs with the phone
/// locked too, in a pocket while the Watch asks.
struct RefreshGlance: LiveActivityIntent {
    static let title: LocalizedStringResource = "Refresh Queue"
    static let description = IntentDescription("Asks your Macs how your sessions stand, for the lock screen and the Watch.")
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed

    @MainActor func perform() async throws -> some IntentResult {
        await GlanceRefresher.run()
        return .result()
    }
}
