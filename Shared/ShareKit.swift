import Foundation

/// What the share sheet needs of the app to send something to a Mac by itself: the links and the
/// last feeds the app had (its core reads them as its own), and where you last started a session.
/// The share sheet's core works in a copy of its own, so neither writes over the other's.
enum ShareKit {
    private static let folder = AppGroup.share.folder?.appending(path: "share", directoryHint: .isDirectory)
    /// The core's files it copies: the Macs this phone is linked with, and what each last sent.
    private static let files = ["devices.json", "device-feeds.json"]

    /// Where you last started a session, as the app keeps it.
    struct Last: Codable {
        var device = ""
        var account = ""
        var place = ""
        var project = ""
    }

    /// The app's, once its core has written them.
    static func hand(from core: URL, last: Last) {
        guard let folder else { return }
        let manager = FileManager.default
        try? manager.createDirectory(at: folder, withIntermediateDirectories: true)
        for name in files {
            let to = folder.appending(path: name)
            do {
                try Data(contentsOf: core.appending(path: name), options: .mappedIfSafe).write(to: to, options: AppGroup.writing)
            } catch {
                // None, rather than what they were before.
                try? manager.removeItem(at: to)
            }
        }
        if let data = try? PropertyListEncoder().encode(last) { try? data.write(to: folder.appending(path: "last.plist"), options: AppGroup.writing) }
    }

    /// The share sheet's: a folder of its own with copies of them, for its core.
    static func take() throws -> (core: URL, last: Last) {
        let manager = FileManager.default
        let core = manager.temporaryDirectory.appending(path: "core-\(UUID().uuidString)", directoryHint: .isDirectory)
        try manager.createDirectory(at: core, withIntermediateDirectories: true)
        for name in files {
            if let from = folder?.appending(path: name), manager.fileExists(atPath: from.path) { try manager.copyItem(at: from, to: core.appending(path: name)) }
        }
        let last = folder.flatMap { try? Data(contentsOf: $0.appending(path: "last.plist")) }.flatMap { try? PropertyListDecoder().decode(Last.self, from: $0) }
        return (core, last ?? Last())
    }

    /// What the app and the share sheet tell each other. A Mac keeps one connection from this
    /// phone, the newest, and each dials again when it loses its own, so the app lets go of its
    /// connection while the share sheet has one, and connects again after.
    enum Word: String {
        /// The share sheet's: it's about to connect, or is still at it, said again well within
        /// each `lease`.
        case connecting
        /// The app's: it's opening, about to connect. A share sheet at it says so at once
        /// (`connecting`), for an app that wasn't running to hear it before.
        case opening
        /// The app's: it's running, and letting go.
        case hearing
        /// The app's: it has, and what the share sheet needs is there (`hand`).
        case letGo
        /// The share sheet's: it has disconnected.
        case done

        /// Its name on this phone, where every app hears every one: this build's own.
        fileprivate var name: String { "\(AppGroup.share.id ?? "codealong").\(rawValue)" }
    }

    /// How long the app stays off the Macs after last hearing from the share sheet, which can be
    /// ended without a word.
    static let lease: Duration = .seconds(60)

    static func say(_ word: Word) {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(word.name as CFString), nil, nil, true)
    }

    @MainActor private static var hears: [Word: () -> Void] = [:]

    @MainActor static func when(_ word: Word, _ act: @escaping () -> Void) {
        if hears[word] == nil { hook(word) }
        hears[word] = act
    }

    // Called on whatever thread, so its closure belongs to no actor.
    nonisolated private static func hook(_ word: Word) {
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, name, _, _ in
            guard let said = name?.rawValue as String?, let word = said.split(separator: ".").last.flatMap({ Word(rawValue: String($0)) }) else { return }
            Task { @MainActor in ShareKit.hears[word]?() }
        }, word.name as CFString, nil, .deliverImmediately)
    }
}
