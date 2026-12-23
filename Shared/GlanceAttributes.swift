import ActivityKit
import Foundation

/// The Live Activity's data, which the app writes and the widget extension draws. `QueueGlance`'s names
/// are the JSON a push would carry.
struct GlanceAttributes: ActivityAttributes {
    typealias ContentState = QueueGlance

    /// How many sessions it names: iOS takes 4 KB at most, and the lock screen shows no more.
    static let rows = 3

    /// When it started: iOS ends one after eight hours, so the app starts another before then.
    var started: Date
}
