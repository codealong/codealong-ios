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
    /// PRs ready to merge, and todos due. None from a build before them.
    var merges: Int?
    var due: Int?
    /// The first of them, in Queue's order and then the longest at work.
    var rows: [Row] = []
    /// What waits as the Live Activity draws it (`QueueLine`): Queue's headings in its order. None
    /// from a build before it. The widgets are given its kinds and their counts alone.
    var line: [Group]?
    /// When a Mac last said so.
    var at: Date
    /// Nothing is keeping it up to date now, so it says when it was so. A Live Activity's own
    /// stale date says it too, for an app iOS ended before it could (`LiveStatus.standsFor`), but
    /// a while later.
    var letGo = false
    /// Refresh was pressed (`RefreshGlance`), and no Mac has said how things are yet. None from a
    /// build before it.
    var refreshing: Refreshing?

    enum Refreshing: String, Codable { case asking, noAnswer }

    /// How many wait in Queue.
    var waiting: Int { needs + reviews + turns + (merges ?? 0) + (due ?? 0) }

    struct Row: Codable, Hashable, Identifiable {
        enum State: String, Codable { case needs, error, review, merge, due, turn, working }

        /// Its key in the app's Queue: a session's, `pr:` and a PR's, or `todo:` and a todo's.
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

    /// One of Queue's headings: how many are under it, and the first few of them.
    struct Group: Codable, Hashable {
        enum Kind: String, Codable { case top, firstReviews, needs, reviews, merges, due, turns }

        var kind: Kind
        var count: Int
        var first: [Bead]
    }

    /// A session or a PR by its emblem alone. It's told from the others by an ID far shorter than
    /// its key: iOS takes 4 KB for all of this.
    struct Bead: Codable, Hashable, Identifiable {
        var id: String
        var picture: String?
        var emoji: String?
        /// The first of its title, where it has no emblem or its picture isn't here yet.
        var letter: String?
        var state: Row.State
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
