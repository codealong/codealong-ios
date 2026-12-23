import ActivityKit
import UIKit

/// Keeps your sessions at a glance on the lock screen and in the Dynamic Island (the Live Activity
/// `GlanceAttributes`, drawn by the widget extension). The app starts it when it's opened, as iOS
/// has it, and changes it for as long as it's connected; after that it says when it was last so.
@MainActor
final class LiveStatus {
    /// Where the Macs sheet keeps whether it's on.
    static let key = "liveStatus"
    static var on: Bool { UserDefaults.standard.object(forKey: key) as? Bool ?? true }

    /// iOS ends one after eight hours: one this old is replaced the next time the app is open.
    private static let replaceAfter: TimeInterval = 4 * 60 * 60
    /// Changes closer together than this go as one.
    private static let gather: Duration = .seconds(1)
    /// A picture its Mac didn't send is asked for again no sooner than this.
    private static let askAgainAfter: TimeInterval = 30

    private var shown: SessionsGlance?
    /// The pictures of its emblems that were there to show with it.
    private var shownPictures: Set<String> = []
    /// When each picture not there yet was asked for.
    private var askedAt: [String: Date] = [:]
    /// When a Mac was last known to stand by what's shown.
    private var saidAt = Date.now
    private var gathering: Task<Void, Never>?
    /// The last change on its way to iOS: each waits for the one before it.
    private var sending: Task<Void, Never>?

    /// Something may have changed: shows what `read` says in a moment, starting it if there's none
    /// up and the app is in front (`canStart`), as iOS asks. `read` says nothing while no Mac is
    /// connected: what the app saved last time isn't how your sessions are now. `picture` reads one
    /// from the Mac that keeps it.
    func changed(canStart: @escaping @MainActor () -> Bool, read: @escaping @MainActor () -> SessionsGlance?, picture: @escaping @MainActor (_ mac: String, _ path: String) async -> UIImage?) {
        guard gathering == nil else { return }
        gathering = Task { [weak self] in
            try? await Task.sleep(for: Self.gather)
            guard let self, !Task.isCancelled else { return }
            gathering = nil
            guard Self.on else { return end() }
            guard let glance = read() else { return }
            show(glance, canStart: canStart())
            // It shows without the pictures it hasn't got, and again with each that comes.
            for row in glance.rows {
                guard let path = row.emblem?.picture, let name = Self.picture(row), !GlancePictures.has(name) else { continue }
                if let asked = askedAt[name], Date.now.timeIntervalSince(asked) < Self.askAgainAfter { continue }
                askedAt[name] = .now
                Task { [weak self] in
                    guard let image = await picture(row.device, path), GlancePictures.put(image, as: name) else { return }
                    self?.changed(canStart: canStart, read: read, picture: picture)
                }
            }
        }
    }

    /// The file name of a session's picture, which its Mac keeps under `images/`.
    private static func picture(_ row: GlanceRow) -> String? {
        row.emblem?.picture.map { ($0 as NSString).lastPathComponent }
    }

    private func show(_ glance: SessionsGlance, canStart: Bool) {
        saidAt = .now
        let up = Activity<GlanceAttributes>.activities.filter { $0.activityState == .active || $0.activityState == .stale }
        let content = ActivityContent(state: state(glance), staleDate: nil)
        let pictures = Set(glance.rows.compactMap(Self.picture))
        let there = pictures.filter(GlancePictures.has)
        if let one = up.first, !canStart || Date.now.timeIntervalSince(one.attributes.started) < Self.replaceAfter {
            guard glance != shown || there != shownPictures else { return }
            (shown, shownPictures) = (glance, there)
            send { await Self.update(content) }
            return
        }
        guard canStart, ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        (shown, shownPictures) = (glance, there)
        send {
            await Self.endAll()
            // Nothing up shows the ones from before any more.
            GlancePictures.keepOnly(pictures)
            _ = try? Activity.request(attributes: GlanceAttributes(started: .now), content: content)
        }
    }

    /// The Macs are about to be let go: what's up says from when it is, until the app is back. Done
    /// once iOS has it. With one still connected (`online`), that's now.
    func leave(online: Bool) async {
        gathering?.cancel()
        gathering = nil
        guard let shown else { return }
        // Back, it's told anew even if nothing changed, so it no longer says from when it was.
        self.shown = nil
        askedAt = [:]
        if online { saidAt = .now }
        var state = state(shown)
        state.letGo = true
        let content = ActivityContent(state: state, staleDate: nil)
        send { await Self.update(content) }
        await sending?.value
    }

    /// Takes it down: it was turned off.
    func end() {
        shown = nil
        askedAt = [:]
        send {
            await Self.endAll()
            GlancePictures.keepOnly([])
        }
    }

    // There's only ever one up, bar one left from a launch before: each does for them all.

    nonisolated private static func update(_ content: ActivityContent<GlanceAttributes.ContentState>) async {
        for one in Activity<GlanceAttributes>.activities { await one.update(content) }
    }

    nonisolated private static func endAll() async {
        for one in Activity<GlanceAttributes>.activities { await one.end(nil, dismissalPolicy: .immediate) }
    }

    private func send(_ work: @escaping @Sendable () async -> Void) {
        let before = sending
        sending = Task.detached {
            await before?.value
            await work()
        }
    }

    private func state(_ glance: SessionsGlance) -> GlanceAttributes.ContentState {
        .init(needs: Int(glance.needs), turns: Int(glance.turns), working: Int(glance.working), rows: glance.rows.map { row in
            .init(key: row.key, title: row.title, picture: Self.picture(row).flatMap { GlancePictures.has($0) ? $0 : nil }, emoji: row.emblem?.emoji, state: Self.state(row.state), since: Date(timeIntervalSince1970: Double(row.since) / 1000))
        }, at: saidAt)
    }

    private static func state(_ state: GlanceState) -> GlanceAttributes.Row.State {
        switch state {
        case .needs: .needs
        case .error: .error
        case .turn: .turn
        case .working: .working
        }
    }
}
