import CryptoKit
import ImageIO
import UIKit

/// The files sessions handed you (`Item.files`), read whole from their Macs, a part at a time, to
/// show and open here. Each is kept as it was first read, on disk in Caches, which iOS may clear:
/// an agent often hands over one from a scratch folder that's gone by the time you look again.
@MainActor
@Observable
final class SentFiles {
    /// The biggest picture read without your asking for it: what its Mac's prompts may carry, and
    /// past what any screenshot is.
    static let unasked: UInt64 = 20 << 20
    /// The most kept on disk, the one read longest ago going first.
    private static let kept = 512 << 20

    /// How much of each file being read has come, from 0 to 1, by its `place`.
    private(set) var come: [String: Double] = [:]
    /// Reads under way, so two views of one file ask its Mac once.
    @ObservationIgnored private var reading: [String: Task<URL, Error>] = [:]
    /// The last of the pictures waiting to be read: a conversation asks for all of its own at once,
    /// and a Mac cuts off a device that asks too much of it at a time. What you tapped waits for
    /// none of them.
    @ObservationIgnored private var line: Task<Void, Never>?
    @ObservationIgnored private let pictures = NSCache<NSString, UIImage>()
    @ObservationIgnored private let folder = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("sent", isDirectory: true)

    /// A picture too big to read without your asking.
    struct TooBig: Error {
        let size: UInt64
    }

    /// A file as it's known here: one name for each a session hands you, fit for a folder's.
    static func place(_ file: SentFile, of key: String) -> String {
        let said = "\(key) \(file.cursor) \(file.n) \(file.index) \(file.name)"
        return SHA256.hash(data: Data(said.utf8)).prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    /// Where a file is on the phone, read from its Mac with `read` (from a byte on) unless it has
    /// been already. `asked` for one you tapped, which is read whatever its size.
    func file(_ file: SentFile, of key: String, asked: Bool, read: @escaping @Sendable (UInt64) async throws -> SentPart) async throws -> URL {
        let place = Self.place(file, of: key)
        let url = folder.appendingPathComponent(place, isDirectory: true).appendingPathComponent(Self.fileName(file.name))
        if FileManager.default.fileExists(atPath: url.path) {
            // Looked at now, so it's among the last to go.
            try? FileManager.default.setAttributes([.modificationDate: Date.now], ofItemAtPath: url.path)
            return url
        }
        if let task = reading[place] {
            do { return try await task.value } catch is TooBig where asked {}
        }
        let before = asked ? nil : line
        let task = Task {
            defer {
                reading[place] = nil
                come[place] = nil
            }
            await before?.value
            return try await fetch(to: url, place: place, most: asked ? nil : Self.unasked, read: read)
        }
        reading[place] = task
        if !asked { line = Task { _ = try? await task.value } }
        return try await task.value
    }

    private func fetch(to url: URL, place: String, most: UInt64?, read: (UInt64) async throws -> SentPart) async throws -> URL {
        let files = FileManager.default
        let home = url.deletingLastPathComponent()
        try files.createDirectory(at: home, withIntermediateDirectories: true)
        let coming = home.appendingPathComponent(".coming-\(UUID().uuidString)")
        defer { try? files.removeItem(at: coming) }
        // One that changes while it's read is read again from the start, a few times.
        for _ in 0..<3 where try await fetchOnce(to: coming, place: place, most: most, read: read) {
            try? files.removeItem(at: url)
            try files.moveItem(at: coming, to: url)
            letGo(besides: url)
            return url
        }
        throw CoreError.Failed(message: "\(url.lastPathComponent) kept changing while it was read. Try it again in a moment.")
    }

    /// Reads a file into `coming`; false when it changed on its Mac before all of it came.
    private func fetchOnce(to coming: URL, place: String, most: UInt64?, read: (UInt64) async throws -> SentPart) async throws -> Bool {
        FileManager.default.createFile(atPath: coming.path, contents: nil)
        let out = try FileHandle(forWritingTo: coming)
        defer { try? out.close() }
        var at: UInt64 = 0
        var first: SentPart?
        while true {
            let part = try await read(at)
            if let first, first.changed != part.changed || first.size != part.size { return false }
            first = first ?? part
            if let most, part.size > most { throw TooBig(size: part.size) }
            try out.write(contentsOf: part.bytes)
            at += UInt64(part.bytes.count)
            if at >= part.size { return true }
            if part.bytes.isEmpty { return false }
            come[place] = Double(at) / Double(part.size)
        }
    }

    /// A picture read here, at no more than `ImageCache.shown` pixels on a side: opened, it's shown
    /// from its file, whole. Nil for one the phone can't draw.
    func picture(_ url: URL) async -> UIImage? {
        if let image = pictures.object(forKey: url.path as NSString) { return image }
        let side = ImageCache.shown
        guard let image = await Task.detached(operation: { Self.drawn(url, side: side) }).value else { return nil }
        pictures.setObject(image, forKey: url.path as NSString)
        return image
    }

    nonisolated private static func drawn(_ url: URL, side: Int) -> UIImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: side,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map { UIImage(cgImage: $0) }
    }

    /// What a file is called here: its own name, which is what opens it as what it is, unless
    /// that isn't one a folder can hold.
    private static func fileName(_ name: String) -> String {
        name.isEmpty || name.hasPrefix(".") || name.contains("/") ? "file-\(name.replacingOccurrences(of: "/", with: "-"))" : name
    }

    /// Lets go of the files looked at longest ago, until what's kept is no more than `kept`.
    private func letGo(besides url: URL) {
        let keys: Set<URLResourceKey> = [.fileSizeKey, .contentModificationDateKey]
        let homes = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        var all = homes.compactMap { home -> (home: URL, size: Int, at: Date)? in
            guard let file = (try? FileManager.default.contentsOfDirectory(at: home, includingPropertiesForKeys: Array(keys)))?.first(where: { !$0.lastPathComponent.hasPrefix(".coming") }),
                  let values = try? file.resourceValues(forKeys: keys) else { return nil }
            return (home, values.fileSize ?? 0, values.contentModificationDate ?? .distantPast)
        }
        all.sort { $0.at < $1.at }
        var total = all.reduce(0) { $0 + $1.size }
        for old in all where total > Self.kept && old.home.lastPathComponent != url.deletingLastPathComponent().lastPathComponent {
            try? FileManager.default.removeItem(at: old.home)
            total -= old.size
        }
    }
}
