import AppIntents
import Foundation

/// A Focus can narrow Queue to some projects (Settings › Focus › a Focus › Add Filter ›
/// Codealong): what waits in the others stays out of Queue, the lock screen and the widgets while
/// it's on. Nothing in them is snoozed or marked.
struct QueueFocus: SetFocusFilterIntent {
    static let title: LocalizedStringResource = "Set Queue's Projects"
    static let description = IntentDescription("Shows only what waits in the projects you pick, in Queue, on the lock screen and in the widgets.")

    @Parameter(title: "Projects") var projects: [ProjectEntity]?

    var displayRepresentation: DisplayRepresentation {
        let names = (projects ?? []).map(\.id)
        return DisplayRepresentation(title: "Queue's projects", subtitle: names.isEmpty ? "All" : "\(names.map(projectTitle).formatted())")
    }

    /// Which notifications iOS lets through while it's on: the ones of these projects, by what their
    /// Macs call them, and those of sessions in several.
    var appContext: FocusFilterAppContext {
        let picked = (projects ?? []).map(\.id)
        guard !picked.isEmpty else { return FocusFilterAppContext(notificationFilterPredicate: nil) }
        let known = Self.known
        // One no Mac has listed here yet goes by its name on any.
        let rules = picked.map { project in known[project].map { NSPredicate(format: "SELF IN %@", $0) } ?? NSPredicate(format: "SELF ENDSWITH %@", " \(project)") }
        return FocusFilterAppContext(notificationFilterPredicate: NSCompoundPredicate(orPredicateWithSubpredicates: rules))
    }
    private static var known: [String: [String]] { UserDefaults.standard.dictionary(forKey: saidKey) as? [String: [String]] ?? [:] }
    private static let saidKey = "projects.said"

    /// Keeps what each project's notifications go by, for iOS to ask with the app closed.
    static func know(_ projects: [NoticeProject]) {
        let now = Dictionary(projects.map { ($0.project, $0.said) }) { first, _ in first }
        guard now != known else { return }
        UserDefaults.standard.set(now, forKey: saidKey)
        // A Focus that's on asks again.
        invalidateFocusFilterAppContext()
    }

    @MainActor func perform() async throws -> some IntentResult {
        await Self.take((projects ?? []).map(\.id))
        return .result()
    }

    /// The projects the Focus on now narrows Queue to; none for all of them.
    @MainActor static var on: [String] { UserDefaults.standard.stringArray(forKey: key) ?? [] }
    private static let key = "focus.projects"

    @MainActor static func take(_ projects: [String]) async {
        guard projects != on else { return }
        UserDefaults.standard.set(projects, forKey: key)
        await Store.shared.focusChanged()
    }

    /// iOS runs `perform` as a Focus goes on or off, but not for the app before it was installed or
    /// while it can't be run: asked again as the app opens.
    @MainActor static func catchUp() async {
        guard let now = try? await current else { return }
        await take((now.projects ?? []).map(\.id))
    }
}

/// A project of your Macs', to pick in a Focus's filter.
struct ProjectEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Project"
    static let defaultQuery = ProjectQuery()

    /// Its name, which is how the Macs tell projects apart.
    let id: String

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(projectTitle(id))") }
}

struct ProjectQuery: EntityStringQuery {
    /// Kept as the Macs list them, for iOS to ask for with the app closed.
    static let key = "projects.known"
    private var known: [String] { UserDefaults.standard.stringArray(forKey: Self.key) ?? [] }

    // One picked before is still what's picked while no Mac lists it.
    func entities(for ids: [String]) async throws -> [ProjectEntity] { ids.map(ProjectEntity.init(id:)) }
    func suggestedEntities() async throws -> [ProjectEntity] { known.map(ProjectEntity.init(id:)) }
    func entities(matching string: String) async throws -> [ProjectEntity] {
        known.filter { $0.localizedCaseInsensitiveContains(string) }.map(ProjectEntity.init(id:))
    }
}

/// What Siri, Spotlight and the Action button offer without setting anything up.
struct CodealongShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: OpenQueue(), phrases: ["Open my queue in \(.applicationName)", "What’s waiting in \(.applicationName)"], shortTitle: "Queue", systemImageName: "tray.full")
        AppShortcut(intent: TalkWithQueue(), phrases: ["Talk with my queue in \(.applicationName)", "Go through my queue in \(.applicationName)", "Go hands-free in \(.applicationName)"], shortTitle: "Talk", systemImageName: "waveform")
    }
}
