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
    /// The most kept on disk besides the one just read, the one looked at longest ago going first.
    private static let kept = 512 << 20
    /// One this big goes before any other, so a film doesn't push out everything else.
    private static let big = kept / 4
    /// How big a picture shown beside others is read, in pixels on its longer side.
    static let small = 600

    /// How much of each file being read has come, from 0 to 1, by its `place`.
    private(set) var come: [String: Double] = [:]
    /// Reads under way, so two views of one file ask its Mac once.
    @ObservationIgnored private var reading: [String: Reading] = [:]
    /// The last of the pictures waiting to be read from each Mac: a conversation asks for all of
    /// its own at once, and a Mac cuts off a device that asks too much of it at a time. What you
    /// tapped waits for none of them.
    @ObservationIgnored private var lines: [String: Task<Void, Never>] = [:]
    /// The presenting view can go away without dismissing the preview first.
    @ObservationIgnored weak var preview: FilePreview?
    var open: URL? { preview?.url }
    @ObservationIgnored private let pictures = NSCache<NSString, UIImage>()
    @ObservationIgnored private let folder = SentFiles.caches("sent")
    /// Where a file is until all of it has come.
    @ObservationIgnored private let coming = SentFiles.caches("sent-coming")

    /// A picture too big to read without your asking.
    struct TooBig: Error {
        let size: UInt64
    }

    /// A read under way.
    @MainActor
    private final class Reading {
        var task: Task<URL, Error>?
        /// How many views have asked for it, less those that have gone since.
        var wanted = 0
    }

    init() {
        // What was still coming when the app last ended.
        try? FileManager.default.removeItem(at: coming)
    }

    private static func caches(_ name: String) -> URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent(name, isDirectory: true)
    }

    /// A file as it's known here: one name for each a session hands you, fit for a folder's. One in
    /// its list or in a folder is a version of it, as its Mac said when it last changed: those are
    /// written again as the work goes on.
    static func place(_ file: SentFile, of key: String) -> String {
        // Its place in its folder changes as files are added there.
        let index = file.entry.isEmpty ? file.index : 0
        var said = "\(key) \(file.cursor) \(file.n) \(index) \(file.name)"
        // One a reply only names has its place among those found so far, which another can take.
        if !file.entry.isEmpty || !file.written.isEmpty || file.changed != 0 { said += " \(file.path) \(file.entry) \(file.changed)" }
        return SHA256.hash(data: Data(said.utf8)).prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    /// Where a file is on the phone, read from `mac` with `read` (from a byte on) unless it has
    /// been already. `asked` for one you tapped, which is read whatever its size.
    func file(_ file: SentFile, of key: String, on mac: String, asked: Bool, read: @escaping @Sendable (UInt64) async throws -> SentPart) async throws -> URL {
        let place = Self.place(file, of: key)
        let url = folder.appendingPathComponent(place, isDirectory: true).appendingPathComponent(Self.fileName(file.name))
        if FileManager.default.fileExists(atPath: url.path) {
            // Looked at now, so it's among the last to go.
            try? FileManager.default.setAttributes([.modificationDate: Date.now], ofItemAtPath: url.path)
            return url
        }
        if let already = reading[place] {
            do { return try await wait(for: already, at: place) } catch is TooBig where asked {}
        }
        let before = asked ? nil : lines[mac]
        let mine = Reading()
        let task = Task {
            defer { ended(mine, at: place) }
            await before?.value
            try Task.checkCancellation()
            return try await fetch(to: url, place: place, most: asked ? nil : Self.unasked, read: read)
        }
        mine.task = task
        reading[place] = mine
        if !asked { lines[mac] = Task { _ = try? await task.value } }
        return try await wait(for: mine, at: place)
    }

    /// Waits for a read, which stops once every view that asked for it has gone: a conversation
    /// you've left doesn't keep the next one's pictures waiting.
    private func wait(for read: Reading, at place: String) async throws -> URL {
        guard let task = read.task else { throw CancellationError() }
        read.wanted += 1
        return try await withTaskCancellationHandler {
            try await task.value
        } onCancel: {
            Task { @MainActor in
                read.wanted -= 1
                guard read.wanted == 0 else { return }
                task.cancel()
                ended(read, at: place)
            }
        }
    }

    /// A read that's over, unless another of the same file has begun since.
    private func ended(_ read: Reading, at place: String) {
        guard reading[place] === read else { return }
        reading[place] = nil
        come[place] = nil
    }

    private func fetch(to url: URL, place: String, most: UInt64?, read: (UInt64) async throws -> SentPart) async throws -> URL {
        let files = FileManager.default
        try files.createDirectory(at: coming, withIntermediateDirectories: true)
        let part = coming.appendingPathComponent(UUID().uuidString)
        defer { try? files.removeItem(at: part) }
        // One that changes while it's read is read again from the start, a few times.
        for _ in 0..<3 where try await fetchOnce(to: part, place: place, most: most, read: read) {
            try files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? files.removeItem(at: url)
            try files.moveItem(at: part, to: url)
            // One read before can have changed on its Mac since.
            for side in [ImageCache.shown, Self.small] { pictures.removeObject(forKey: Self.drawing(url, side)) }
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
            try Task.checkCancellation()
            if let first, first.changed != part.changed || first.size != part.size { return false }
            first = first ?? part
            if let most, part.size > most { throw TooBig(size: part.size) }
            try out.write(contentsOf: part.bytes)
            at += UInt64(part.bytes.count)
            if at == part.size { return true }
            // More came than it says it holds: it grew as it was read.
            if at > part.size || part.bytes.isEmpty { return false }
            come[place] = Double(at) / Double(part.size)
        }
    }

    /// A picture read here, at no more than `side` pixels on a side: opened, it's shown from its
    /// file, whole. Nil for one the phone can't draw.
    func picture(_ url: URL, side: Int) async -> UIImage? {
        let name = Self.drawing(url, side)
        if let image = pictures.object(forKey: name) { return image }
        guard let image = await Task.detached(operation: { Self.drawn(url, side: side) }).value else { return nil }
        pictures.setObject(image, forKey: name)
        return image
    }

    private static func drawing(_ url: URL, _ side: Int) -> NSString {
        "\(side) \(url.path)" as NSString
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

    /// Lets go of files until those kept besides `url` and the one that's open are no more than
    /// `kept`: the big ones, then the ones looked at longest ago.
    private func letGo(besides url: URL) {
        let files = FileManager.default
        let keys: Set<URLResourceKey> = [.fileSizeKey, .contentModificationDateKey]
        let homes = (try? files.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        let stay = [url, open].compactMap { $0?.deletingLastPathComponent().lastPathComponent }
        var others = homes.filter { !stay.contains($0.lastPathComponent) }.compactMap { home -> (home: URL, size: Int, at: Date)? in
            guard let file = (try? files.contentsOfDirectory(at: home, includingPropertiesForKeys: Array(keys)))?.first,
                  let values = try? file.resourceValues(forKeys: keys) else { return nil }
            return (home, values.fileSize ?? 0, values.contentModificationDate ?? .distantPast)
        }
        others.sort { ($0.size > Self.big ? 0 : 1, $0.at) < ($1.size > Self.big ? 0 : 1, $1.at) }
        var total = others.reduce(0) { $0 + $1.size }
        for old in others where total > Self.kept {
            try? files.removeItem(at: old.home)
            total -= old.size
        }
    }
}
