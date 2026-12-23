import UIKit

/// The pictures drawn for sessions' emblems that the lock screen shows, in the folder the app's
/// App Group shares with the widget extension: the extension can't ask a Mac for one, so the app
/// leaves them there. Each goes by the file name its Mac gave it, which is the hash of its bytes,
/// so one never changes.
enum GlancePictures {
    /// Their longest side in pixels, as Macs keep a session's emblem. A bot's face comes bigger.
    private static let side: CGFloat = 64

    /// None in a build signed without the group: its emblems show as emoji only.
    private static let folder: URL? = {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "CodealongAppGroup") as? String else { return nil }
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appending(path: "emblems", directoryHint: .isDirectory)
    }()

    static func has(_ name: String) -> Bool {
        file(name).map { FileManager.default.fileExists(atPath: $0.path) } ?? false
    }

    static func image(_ name: String) -> UIImage? {
        file(name).flatMap { try? Data(contentsOf: $0) }.flatMap(UIImage.init(data:))
    }

    /// Whether it's there now.
    static func put(_ image: UIImage, as name: String) -> Bool {
        guard let folder, let file = file(name) else { return false }
        let longest = max(image.size.width, image.size.height) * image.scale
        let small = longest > side ? image.preparingThumbnail(of: CGSize(width: side * image.size.width * image.scale / longest, height: side * image.size.height * image.scale / longest)) : image
        guard let png = small?.pngData() else { return false }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // Read behind a locked screen, once the phone has been unlocked since it started.
        return (try? png.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])) != nil
    }

    /// Lets go of all but these.
    static func keepOnly(_ names: Set<String>) {
        guard let folder, let all = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil) else { return }
        for file in all where !names.contains(file.lastPathComponent) { try? FileManager.default.removeItem(at: file) }
    }

    private static func file(_ name: String) -> URL? {
        guard !name.isEmpty, !name.hasPrefix("."), !name.contains("/") else { return nil }
        return folder?.appending(path: name, directoryHint: .notDirectory)
    }
}
