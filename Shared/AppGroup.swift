import Foundation

/// What the app shares with its extensions, through the App Groups its ID names (project.yml). Each
/// extension can read all of a group it's in, the Keychain's items for it too, so there are two:
/// one with what the widgets draw, and one with what the share sheet connects with, which the
/// widgets aren't in. None in a build signed without them.
struct AppGroup {
    let id: String?
    let folder: URL?

    /// The app, the widgets and the share sheet.
    static let shown = AppGroup("CodealongAppGroup")
    /// The app and the share sheet.
    static let share = AppGroup("CodealongShareGroup")

    private init(_ key: String) {
        id = Bundle.main.object(forInfoDictionaryKey: key) as? String
        folder = id.flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }
    }

    /// Read behind a locked screen, once the phone has been unlocked since it started.
    static let writing: Data.WritingOptions = [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
}
