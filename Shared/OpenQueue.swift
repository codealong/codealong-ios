import AppIntents

/// What a button or a phrase outside the app asks it to open (Control Center, the Action button,
/// Siri). It isn't a link, which any web page could open: going hands-free turns the microphone on.
enum Asked: Equatable {
    case queue, handsFree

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

struct GoHandsFree: AppIntent {
    static let title: LocalizedStringResource = "Go Through Queue Hands-Free"
    static let description = IntentDescription("Reads what waits on you aloud, and takes your answers by voice.")
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Asked.open(.handsFree)
        return .result()
    }
}
