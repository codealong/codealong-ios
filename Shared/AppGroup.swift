import Foundation

/// The folder and settings the app shares with its extensions, through the App Group its ID names
/// (project.yml). None in a build signed without the group.
enum AppGroup {
    static let id = Bundle.main.object(forInfoDictionaryKey: "CodealongAppGroup") as? String
    static let folder: URL? = id.flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }

    /// Read behind a locked screen, once the phone has been unlocked since it started.
    static let writing: Data.WritingOptions = [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
}
