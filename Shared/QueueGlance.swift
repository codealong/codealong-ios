import Foundation

/// Your sessions at a glance, as the core sums them up (`SessionsGlance`): what the app writes, and
/// the lock screen, the Dynamic Island and the widgets draw. The extension has no core, so these
/// are plain values.
struct QueueGlance: Codable, Hashable {
    /// What waits in Queue, by kind.
    var needs = 0
    var reviews = 0
    var turns = 0
    /// What works, which Queue doesn't list.
    var working = 0
    /// The first of them, in Queue's order and then the longest at work.
    var rows: [Row] = []
    /// When a Mac last said so.
    var at: Date
    /// Nothing is keeping it up to date now, so it says when it was so. A Live Activity's own
    /// stale date says it too, for an app iOS ended before it could (`LiveStatus.standsFor`), but
    /// a while later.
    var letGo = false

    /// How many wait in Queue.
    var waiting: Int { needs + reviews + turns }

    struct Row: Codable, Hashable, Identifiable {
        enum State: String, Codable { case needs, error, review, turn, working }

        /// Its page's key in the app: a session's, or `pr:` and a PR's.
        var key: String
        var title: String
        /// Its emblem: a picture the app has put where the extension can read it
        /// (`GlancePictures`), by its file name, or an emoji, shown while there's no picture.
        var picture: String?
        var emoji: String?
        var state: State
        /// When it began to wait, or to work.
        var since: Date

        var id: String { key }

        /// Opens its page (`Store.open`).
        var link: URL? { Links.page(key) }
    }
}

/// The app's own links, for what's outside it to open.
enum Links {
    static let queue = URL(string: "codealong://queue")!

    /// A page by its key in the app, whose `/`, `#` and `@` the query keeps whole.
    static func page(_ key: String) -> URL? {
        var link = URLComponents()
        (link.scheme, link.host) = ("codealong", "page")
        link.queryItems = [URLQueryItem(name: "key", value: key)]
        return link.url
    }

    static func pageKey(_ url: URL) -> String? {
        URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "key" }?.value
    }
}

/// What the widgets show: the last glance the app had, kept where they read it.
enum KeptGlance {
    private static let file = AppGroup.shown.folder?.appending(path: "glance.plist", directoryHint: .notDirectory)

    static func read() -> QueueGlance? {
        file.flatMap { try? Data(contentsOf: $0) }.flatMap { try? PropertyListDecoder().decode(QueueGlance.self, from: $0) }
    }

    static func write(_ glance: QueueGlance) {
        guard let file, let data = try? PropertyListEncoder().encode(glance) else { return }
        try? data.write(to: file, options: AppGroup.writing)
    }

    static func clear() {
        if let file { try? FileManager.default.removeItem(at: file) }
    }
}
