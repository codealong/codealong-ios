import ActivityKit
import UIKit
import WidgetKit

/// Keeps your sessions at a glance outside the app: on the lock screen and in the Dynamic Island
/// (the Live Activity `GlanceAttributes`), and in the widgets (`KeptGlance`), all drawn by the
/// widget extension. The app starts the Live Activity while it's open, as iOS has it, and changes
/// them for as long as it's connected; after that they say when they were last so. By default the
/// Live Activity is there only while a session needs you (`Shows`).
@MainActor
final class LiveStatus {
    /// When the lock screen has it.
    enum Shows: String, CaseIterable {
        /// Only while there's a reason to (the core's `SessionsGlance.wanted`).
        case needed
        case always, never
    }

    /// Where the Macs sheet keeps which.
    static let key = "liveStatus.shows"
    static var shows: Shows {
        let defaults = UserDefaults.standard
        if let kept = defaults.string(forKey: key).flatMap(Shows.init) { return kept }
        // Builds before had only on and off.
        return defaults.object(forKey: "liveStatus") as? Bool == false ? .never : .needed
    }

    /// What says whether it's there, and of what, besides the sessions themselves.
    @MainActor private struct Chosen: Equatable {
        var shows = LiveStatus.shows
        /// The projects a Focus narrows Queue to.
        var projects = QueueFocus.on
    }

    private static func isUp(_ read: SessionsGlance) -> Bool {
        switch shows {
        case .needed: read.wanted
        case .always: true
        case .never: false
        }
    }

    /// iOS ends one after eight hours: one this old is replaced the next time the app is open.
    private static let replaceAfter: TimeInterval = 4 * 60 * 60
    /// Changes closer together than this go as one.
    private static let gather: Duration = .seconds(1)
    /// What's up is good for this long, and told again this often while a Mac is connected. The
    /// app says itself when it lets the Macs go, but iOS may end it first, and then draws what's
    /// up as out of date once that's over.
    private static let standsFor: TimeInterval = 90
    private static let renewEvery: Duration = .seconds(40)
    /// How long it says no Mac answered, before it's back to when things were so.
    private static let saysNoAnswer: Duration = .seconds(4)
    /// It says it's asking, or that none answered, no longer than this: iOS may end the app first.
    private static let asksFor: TimeInterval = 30
    /// A picture its Mac didn't send is asked for again no sooner than this.
    private static let askAgainAfter: TimeInterval = 30

    /// What the app says of itself and its sessions as a change is shown.
    struct Source {
        /// It's in front, where iOS lets it start a Live Activity.
        var inFront: @MainActor () -> Bool
        var read: @MainActor () -> Read?
        /// A picture from the Mac that keeps it, by its path there.
        var picture: @MainActor (_ mac: String, _ path: String) async -> UIImage?
    }

    enum Read {
        /// As they are now: a Mac is connected.
        case live(SessionsGlance)
        /// As the Macs last sent them, and when one was last heard, as the core saved it.
        case saved(SessionsGlance, heard: Date?)
        /// No Mac is linked: there's nothing of yours to show.
        case unlinked

        var sessions: SessionsGlance? {
            switch self {
            case .live(let sessions), .saved(let sessions, _): sessions
            case .unlinked: nil
            }
        }
    }

    private let source: Source
    /// What the lock screen shows, and what the widgets were last given, but for their time.
    private var shown: QueueGlance?
    private var kept: QueueGlance?
    /// The widgets haven't been asked to draw what they were last given.
    private var widgetsBehind = false
    /// When what's up was last told to iOS, and what tells it again while nothing changes.
    private var toldAt: Date?
    private var renewing: Task<Void, Never>?
    /// How Refresh goes, until a Mac answers, and what was chosen as it was pressed.
    private var refreshing: QueueGlance.Refreshing?
    private var refreshedBy: Chosen?
    /// A Mac answered Refresh: iOS lets what its button runs start a Live Activity from behind.
    private var answered = false
    /// The pictures of what's shown, there or on their way.
    private var pictures: Set<String> = []
    /// When each picture not there yet was asked for.
    private var askedAt: [String: Date] = [:]
    private var gathering: Task<Void, Never>?
    /// The last change on its way to iOS: each waits for the one before it.
    private var sending: Task<Void, Never>?

    init(_ source: Source) {
        self.source = source
    }

    /// Something may have changed: shows how things are in a moment.
    func changed() {
        guard gathering == nil else { return }
        gathering = Task { [weak self] in
            try? await Task.sleep(for: Self.gather)
            guard let self, !Task.isCancelled else { return }
            gathering = nil
            await now()
        }
    }

    /// Shows how things are, at once; done once iOS has it. With no Mac connected, that's as they
    /// were when one last was, and it says when: as the app opens, or as a Focus narrows Queue,
    /// which can be with the app closed.
    func now() async {
        guard let read = source.read() else { return }
        switch read {
        case .unlinked: clear()
        case .live(let read):
            let glance = glance(read)
            pictures = Set(Self.emblems(read).compactMap { Self.picture($0.emblem) })
            keep(glance)
            if Self.isUp(read) { show(glance) } else { end() }
            bring(read)
        // Until that's answered, what's up stays as it is, unless you'd have something else there.
        case .saved where refreshing != nil && refreshedBy == Chosen(): say()
        case .saved(let read, let heard):
            // Nothing any Mac said was ever saved, so there's nothing to show in place of what's up.
            guard let heard else {
                if Self.shows == .never { end() }
                break
            }
            var glance = glance(read)
            pictures = Set(Self.emblems(read).compactMap { Self.picture($0.emblem) })
            // Where iOS ended the app before the core saved what the Macs last said, this is from
            // before what's up now: it goes by its own time then, never by a later one.
            (glance.at, glance.letGo) = (min(kept?.at ?? KeptGlance.read()?.at ?? heard, heard), true)
            keep(glance)
            if Self.isUp(read) { show(glance) } else { end() }
        }
        await sending?.value
    }

    /// Refresh was pressed: says it's asking until `hear` has a Mac's word for how things are, then
    /// shows them, or for a moment that none answered.
    func refresh(_ hear: () async -> Bool) async {
        guard refreshing != .asking else { return }
        (refreshing, refreshedBy) = (.asking, Chosen())
        say()
        answered = await hear()
        if answered {
            refreshing = nil
            await now()
            return answered = false
        }
        refreshing = .noAnswer
        say()
        try? await Task.sleep(for: Self.saysNoAnswer)
        guard refreshing == .noAnswer else { return }
        refreshing = nil
        guard refreshedBy == Chosen() else { return await now() }
        say()
        await sending?.value
    }

    /// Says on what's up how Refresh goes, and leaves the rest of it: what the core saved can be from
    /// before it, where iOS ended the app first, and would take away what's asked about.
    private func say() {
        guard var state = Self.up.first?.content.state else { return }
        (state.letGo, state.refreshing) = (true, refreshing)
        stopRenewing()
        shown = state
        let content = ActivityContent(state: state, staleDate: Self.staleDate(state))
        send { await Self.update(content) }
    }

    /// The last Mac was unlinked: nothing of what it had stays outside the app.
    private func clear() {
        (shown, kept, widgetsBehind) = (nil, nil, true)
        stopRenewing()
        KeptGlance.clear()
        drawWidgets()
        send {
            await Self.endAll()
            GlancePictures.keepOnly([])
        }
    }

    /// The app went to the background, still connected for a while: from now on you can see the
    /// widgets, so they're asked to draw what changed.
    func wentBehind() {
        drawWidgets()
    }

    /// Tells iOS again now and then that what's up still stands, until the Macs are let go.
    private func renew() {
        guard renewing == nil else { return }
        renewing = Task { [weak self] in
            while true {
                try? await Task.sleep(for: Self.renewEvery)
                guard let self, !Task.isCancelled else { return }
                await now()
            }
        }
    }

    private func stopRenewing() {
        renewing?.cancel()
        (renewing, toldAt) = (nil, nil)
    }

    private func keep(_ glance: QueueGlance) {
        // The widgets have no Refresh, and of the line only its kinds' order; iOS draws them only so
        // often, so any other change there isn't theirs.
        var glance = glance
        glance.line = glance.line?.map { .init(kind: $0.kind, count: $0.count, first: []) }
        glance.refreshing = nil
        // Its time is the last a Mac stood by it, so it's written even when nothing else changed;
        // iOS is asked to draw it only when something did, and not while the app covers it.
        KeptGlance.write(glance)
        if !same(glance, kept) { widgetsBehind = true }
        kept = glance
        if !source.inFront() { drawWidgets() }
    }

    private func drawWidgets() {
        guard widgetsBehind else { return }
        widgetsBehind = false
        WidgetCenter.shared.reloadTimelines(ofKind: "queue")
    }

    private func show(_ glance: QueueGlance) {
        let up = Self.up
        let state = Self.onLockScreen(glance)
        // Let go, it says so itself.
        let content = ActivityContent(state: state, staleDate: Self.staleDate(state))
        if state.letGo { stopRenewing() }
        let mayStart = source.inFront() || answered
        if let one = up.first, !mayStart || Date.now.timeIntervalSince(one.attributes.started) < Self.replaceAfter {
            // A little early, or a renewal a moment short of due would wait for the next.
            let due = toldAt.map { Date.now.timeIntervalSince($0) > Self.standsFor / 3 } ?? true
            guard !same(state, shown) || (due && !state.letGo) else { return }
            (shown, toldAt) = (state, .now)
            if !state.letGo { renew() }
            send { await Self.update(content) }
            return
        }
        // None up, and none to be had now: there's nothing to keep telling iOS.
        guard mayStart, ActivityAuthorizationInfo().areActivitiesEnabled else { return stopRenewing() }
        (shown, toldAt) = (state, .now)
        if !state.letGo { renew() }
        let behind = !source.inFront()
        send { [pictures] in
            // Where iOS won't have another, the one there is stays.
            guard let new = try? Activity.request(attributes: GlanceAttributes(started: .now), content: content) else { return await Self.update(content) }
            await Self.endAll(but: new.id)
            // Nothing up shows the ones from before any more.
            GlancePictures.keepOnly(pictures)
            // One started from behind the lock screen, iOS 27 shades for the light and writes on for
            // the dark until it's next told.
            guard behind else { return }
            try? await Task.sleep(for: .milliseconds(500))
            await new.update(content)
        }
    }

    /// The one there is, unless it's over.
    private static var up: [Activity<GlanceAttributes>] {
        Activity<GlanceAttributes>.activities.filter { $0.activityState == .active || $0.activityState == .stale }
    }

    /// As much of it as the lock screen has room for.
    private static func onLockScreen(_ glance: QueueGlance) -> QueueGlance {
        var state = glance
        state.rows = Array(glance.rows.prefix(GlanceAttributes.rows))
        return state
    }

    /// When what's shown is out of date, should the app not say so first: never, for what says so
    /// itself.
    private static func staleDate(_ state: QueueGlance) -> Date? {
        state.refreshing != nil ? .now + asksFor : state.letGo ? nil : .now + standsFor
    }

    /// The Macs were let go at `at`: what's up says from when it is, until the app is back. Done
    /// once iOS has it. With one still connected then (`online`), that's when.
    func leave(online: Bool, at: Date) async {
        // What came last may not be shown yet.
        if shown != nil, let last = kept?.at, let read = source.read()?.sessions {
            var glance = glance(read)
            glance.at = last
            keep(glance)
            if Self.isUp(read) { shown = Self.onLockScreen(glance) } else { end() }
        }
        gathering?.cancel()
        gathering = nil
        askedAt = [:]
        stopRenewing()
        if online, kept != nil {
            kept?.at = at
            if let kept { KeptGlance.write(kept) }
            widgetsBehind = true
        }
        drawWidgets()
        guard var state = shown else {
            await sending?.value
            return
        }
        // Back, it's told anew even if nothing changed, so it no longer says from when it was.
        shown = nil
        // Let go for the share sheet, Refresh goes on asking once that's done.
        (state.letGo, state.refreshing) = (true, refreshing)
        if online { state.at = at } else if let kept { state.at = kept.at }
        let content = ActivityContent(state: state, staleDate: Self.staleDate(state))
        send { await Self.update(content) }
        await sending?.value
    }

    /// Takes the Live Activity down: it was turned off, or nothing wants it there. The widgets stay.
    private func end() {
        shown = nil
        stopRenewing()
        send { await Self.endAll() }
    }

    /// Reads the pictures it shows without, and shows it again with each that comes.
    private func bring(_ read: SessionsGlance) {
        for (device, emblem) in Self.emblems(read) {
            guard let path = emblem?.picture, let name = Self.picture(emblem), !GlancePictures.has(name) else { continue }
            if let asked = askedAt[name], Date.now.timeIntervalSince(asked) < Self.askAgainAfter { continue }
            askedAt[name] = .now
            Task { [weak self, source] in
                guard let image = await source.picture(device, path), GlancePictures.put(image, as: name) else { return }
                self?.changed()
            }
        }
    }

    // There's only ever one up, bar one left from a launch before: each does for them all.

    nonisolated private static func update(_ content: ActivityContent<QueueGlance>) async {
        for one in Activity<GlanceAttributes>.activities { await one.update(content) }
    }

    nonisolated private static func endAll(but new: String? = nil) async {
        for one in Activity<GlanceAttributes>.activities where one.id != new { await one.end(nil, dismissalPolicy: .immediate) }
    }

    private func send(_ work: @escaping @Sendable () async -> Void) {
        let before = sending
        sending = Task.detached {
            await before?.value
            await work()
        }
    }

    /// The same but for when a Mac last said so.
    private func same(_ a: QueueGlance, _ b: QueueGlance?) -> Bool {
        guard var b else { return false }
        b.at = a.at
        return a == b
    }

    private func glance(_ read: SessionsGlance) -> QueueGlance {
        QueueGlance(needs: Int(read.needs), reviews: Int(read.reviews), turns: Int(read.turns), working: Int(read.working), merges: Int(read.merges), due: Int(read.due), rows: read.rows.map { row in
            .init(key: row.key, title: row.title, picture: Self.here(row.emblem), emoji: row.emblem?.emoji, state: Self.state(row.state), since: Date(ms: row.since))
        }, line: read.line.compactMap { group in
            Self.kind(group.group).map { kind in
                .init(kind: kind, count: Int(group.count), first: group.first.map { bead in
                    .init(id: bead.id, picture: Self.here(bead.emblem), emoji: bead.emblem?.emoji, letter: bead.letter, state: Self.state(bead.state))
                })
            }
        }, at: .now)
    }

    /// The emblems of what's at a glance, each with the Mac that keeps its picture.
    private static func emblems(_ read: SessionsGlance) -> [(device: String, emblem: Emblem?)] {
        read.rows.map { ($0.device, $0.emblem) } + read.line.flatMap(\.first).map { ($0.device, $0.emblem) }
    }

    /// The file name of a session's picture, which its Mac keeps under `images/`.
    private static func picture(_ emblem: Emblem?) -> String? {
        emblem?.picture.map { ($0 as NSString).lastPathComponent }
    }

    /// The same, once it's where the extension can read it.
    static func here(_ emblem: Emblem?) -> String? {
        picture(emblem).flatMap { GlancePictures.has($0) ? $0 : nil }
    }

    /// Queue's headings: a list has others, which it never does.
    private static func kind(_ group: QuickGroup) -> QueueGlance.Group.Kind? {
        switch group {
        case .top: .top
        case .needsYou: .needs
        case .reviews: .reviews
        case .firstReviews: .firstReviews
        case .merges: .merges
        case .due: .due
        case .yourTurn: .turns
        default: nil
        }
    }

    private static func state(_ state: GlanceState) -> QueueGlance.Row.State {
        switch state {
        case .needs: .needs
        case .error: .error
        case .review: .review
        case .merge: .merge
        case .due: .due
        case .turn: .turn
        case .working: .working
        }
    }
}

/// What Refresh runs (`RefreshGlance`), here in the app.
enum GlanceRefresher {
    @MainActor static func run() async { await Store.shared.refreshBehind() }
}

/// What Stop and Cancel on the listening's Live Activity run (`StopListening`, `StopAct`), here in
/// the app.
enum ListeningStopper {
    @MainActor static func stop(act: String, since: Date) { Store.shared.calling.stopOutside(act, of: since) }

    @MainActor static func run(_ since: Date?) async {
        if !Store.shared.calling.hangUpOutside(since) { await Store.shared.listening.stopOutside(since) }
        Store.shared.calling.tidy()
    }
}
