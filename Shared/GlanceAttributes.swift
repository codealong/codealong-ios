import ActivityKit
import Foundation

/// The Live Activity's data, which the app writes and the widget extension draws: your sessions at
/// a glance, as the core sums them up (`SessionsGlance`). The extension has no core, so these are plain
/// values, and their names are the JSON a push would carry.
struct GlanceAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var needs = 0
        var turns = 0
        var working = 0
        var rows: [Row] = []
        /// When a Mac last said so.
        var at: Date
        /// Nothing is keeping it up to date now, so it says when it was so. The activity's own
        /// stale date can say it too, but iOS doesn't always draw it again for one just past.
        var letGo = false
    }

    struct Row: Codable, Hashable, Identifiable {
        enum State: String, Codable { case needs, error, turn, working }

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

        /// Opens the session (`Store.open`), by its key as it is: the core reads one no other way.
        var link: URL? { URL(string: "codealong://session/\(key)") }
    }

    /// When it started: iOS ends one after eight hours, so the app starts another before then.
    var started: Date
}
