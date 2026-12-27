import AppIntents

/// What a button or a phrase outside the app asks it to open (Control Center, the Action button,
/// Siri). It isn't a link, which any web page could open: talking turns the microphone on.
enum Asked: Equatable {
    case queue, talk

    /// The app takes it (`Store.init`). Asked before it's up, it waits here.
    @MainActor static var take: ((Asked) -> Void)? {
        didSet {
            guard let take, let waiting else { return }
            self.waiting = nil
            take(waiting)
        }
    }
    @MainActor private static var waiting: Asked?

    @MainActor static func open(_ what: Asked) {
        if let take { take(what) } else { waiting = what }
    }
}

struct OpenQueue: AppIntent {
    static let title: LocalizedStringResource = "Open Queue"
    static let description = IntentDescription("Opens Codealong on what waits on you.")
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Asked.open(.queue)
        return .result()
    }
}

struct TalkWithQueue: AppIntent {
    /// What it was called as it went through Queue one by one, which shortcuts made then know it by.
    static let persistentIdentifier = "GoHandsFree"
    static let title: LocalizedStringResource = "Talk With Queue"
    static let description = IntentDescription("Goes through what waits on you out loud, and does what you say.")
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Asked.open(.talk)
        return .result()
    }
}
