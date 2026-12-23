import Foundation

/// What the share sheet needs of the app to send something to a Mac by itself: the links and the
/// last feeds the app had (its core reads them as its own), and where you last started a session.
/// The share sheet's core works in a copy of its own, so neither writes over the other's.
enum ShareKit {
    private static let folder = AppGroup.folder?.appending(path: "share", directoryHint: .isDirectory)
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
            if let data = try? Data(contentsOf: core.appending(path: name), options: .mappedIfSafe) {
                try? data.write(to: to, options: AppGroup.writing)
            } else {
                try? manager.removeItem(at: to)
            }
        }
        if let data = try? JSONEncoder().encode(last) { try? data.write(to: folder.appending(path: "last.json"), options: AppGroup.writing) }
    }

    /// The share sheet's: a folder of its own with copies of them, for its core.
    static func take() throws -> (core: URL, last: Last) {
        let manager = FileManager.default
        let core = manager.temporaryDirectory.appending(path: "core-\(UUID().uuidString)", directoryHint: .isDirectory)
        try manager.createDirectory(at: core, withIntermediateDirectories: true)
        for name in files {
            if let from = folder?.appending(path: name), manager.fileExists(atPath: from.path) { try manager.copyItem(at: from, to: core.appending(path: name)) }
        }
        let last = folder.flatMap { try? Data(contentsOf: $0.appending(path: "last.json")) }.flatMap { try? JSONDecoder().decode(Last.self, from: $0) }
        return (core, last ?? Last())
    }

    // A Mac keeps one connection from this phone, the newest, and the app dials again when it loses
    // its own. Behind the share sheet it has nothing to show, so it lets go when told to.

    private static let connecting = "dev.codealong.share.connecting"

    static func sayConnecting() {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(connecting as CFString), nil, nil, true)
    }

    @MainActor private static var onConnecting: (() -> Void)?

    @MainActor static func whenConnecting(_ act: @escaping () -> Void) {
        onConnecting = act
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            Task { @MainActor in ShareKit.onConnecting?() }
        }, connecting as CFString, nil, .deliverImmediately)
    }
}
