import Observation
import UIKit
import UniformTypeIdentifiers

/// What's being shared, and sending it to a session or starting one with it. It connects to the
/// Macs itself, as this phone (`DeviceKey.shared`), so nothing opens the app.
@MainActor @Observable
final class ShareModel {
    /// Where it goes.
    enum Goes: Hashable {
        case new
        case session(String)
    }

    enum Stage: Equatable {
        case reading, ready
        case sending(String)
        case sent(String)
        case failed(String)
    }

    private(set) var stage = Stage.reading
    /// The images shared, as they're sent, and small for the page.
    private(set) var images: [(jpeg: Data, thumb: UIImage)] = []
    /// The words and links shared, a line each.
    private(set) var words = ""
    var said = ""
    var goes = Goes.new
    var search = "" { didSet { list() } }
    private(set) var rows: [SessionRow] = []
    private(set) var devices: [DeviceRow] = []
    private(set) var projects: [String] = []
    /// Where a new session starts.
    var device = "" {
        didSet {
            guard device != oldValue else { return }
            // Another Mac's accounts and places aren't its.
            (choices, choicesProblem) = (nil, nil)
            Task { await readChoices() }
        }
    }
    var project = ""
    private(set) var choices: StartChoices?
    private(set) var choicesProblem: String?

    private var core: Core?
    private var folder: URL?
    /// Its core connecting, which has to be done before it's stopped.
    private var starting: Task<Void, Never>?
    /// Has the app stay off the Macs while this is open.
    private var staying: Task<Void, Never>?
    private var closing: Task<Void, Never>?
    private var last = ShareKit.Last()

    /// Reads what's shared, and begins connecting, so it's ready by the time you've written.
    func open(_ items: [NSExtensionItem]) async {
        let connecting = Task { await connect() }
        await read(items)
        await connecting.value
        if case .reading = stage { stage = .ready }
    }

    private func connect() async {
        guard let key = DeviceKey.shared() else { return stage = .failed("Open Codealong once and link a Mac, then share again.") }
        do {
            guard await appLetsGo() else { return stage = .failed("Codealong is still using the connection to your Macs. Try again in a moment.") }
            // Cancelled meanwhile: nothing of it starts.
            guard closing == nil else { return }
            let (folder, last) = try ShareKit.take()
            (self.folder, self.last) = (folder, last)
            let core = try Core(dir: folder.path(percentEncoded: false), key: key, name: UIDevice.current.name, tablet: UIDevice.current.userInterfaceIdiom == .pad, listener: Told { [weak self] in
                Task { @MainActor in self?.refresh() }
            })
            self.core = core
            refresh()
            guard !devices.isEmpty else {
                stage = .failed("Open Codealong and link a Mac, then share again.")
                // The app needs the connection for that.
                return await close()
            }
            project = projects.contains(last.project) ? last.project : ""
            device = (devices.first { $0.key == last.device } ?? devices[0]).key
            starting = Task.detached { try? core.start() }
        } catch {
            stage = .failed(codealongWords(error))
        }
    }

    /// Has the app, where it's running, let go of its connection first, and waits for it to say
    /// it has: a while once it says it's letting go, and a moment for it to say even that. Said
    /// again for as long as this is open, so the app stays off.
    private func appLetsGo() async -> Bool {
        var (hears, gone) = (false, false)
        ShareKit.when(.hearing) { hears = true }
        ShareKit.when(.letGo) { gone = true }
        ShareKit.when(.unlinked) { [weak self] in
            guard let self, closing == nil else { return }
            stage = .failed("A Mac was just unlinked in Codealong. Share again to send this to another.")
            (rows, devices, projects, choices) = ([], [], [], nil)
            Task { await self.close() }
        }
        ShareKit.claim()
        for i in 0..<150 where !gone && closing == nil && (hears || i < 10) { try? await Task.sleep(for: .milliseconds(100)) }
        guard closing == nil, gone || !hears else {
            // It never let go, so it isn't to wait for this either.
            if closing == nil { ShareKit.release() }
            return closing != nil
        }
        staying = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: ShareKit.lease / 3)
                if !Task.isCancelled { ShareKit.claim() }
            }
        }
        return true
    }

    /// Disconnects, and has the app connect again. iOS can end this as soon as it's told the share
    /// is over, so that waits for it, however many times it's asked.
    func close() async {
        if closing == nil {
            staying?.cancel()
            let (core, starting, folder) = (core, starting, folder)
            self.core = nil
            closing = Task.detached {
                await starting?.value
                core?.stop()
                if let folder { try? FileManager.default.removeItem(at: folder) }
                ShareKit.release()
            }
        }
        await closing?.value
    }

    private func refresh() {
        guard let core else { return }
        let snap = core.snapshot()
        let cameUp = snap.devices.contains { d in d.key == device && d.online } && !online
        (devices, projects) = (snap.devices, snap.projects)
        list()
        if cameUp { Task { await readChoices() } }
    }

    private var online: Bool { devices.contains { $0.key == device && $0.online } }

    /// The sessions it can go to: what waits on you, then the last active, or what `search` finds.
    private func list() {
        guard let core else { return }
        let found = core.quick(project: "", query: search, said: [], ranked: [], archived: false)
        var seen = Set<String>()
        rows = found.sections.flatMap(\.rows).compactMap { row in
            guard case .session(let s, _) = row, seen.insert(s.key).inserted, !s.archived, s.goesOnAs == nil else { return nil }
            return s
        }.prefix(search.isEmpty ? 12 : 30).map { $0 }
    }

    private func readChoices() async {
        guard let core, online else { return }
        let device = device
        do {
            let got = try await Task.detached { try core.startChoices(device: device) }.value
            if device == self.device { (choices, choicesProblem) = (got, nil) }
        } catch {
            if device == self.device { choicesProblem = codealongWords(error) }
        }
    }

    /// The account and place a new session starts on, as the app's start bar picks them: the last
    /// you used, where it can still be used there.
    var account: StartAccount? {
        let usable = choices?.accounts.filter { $0.unavailable == nil } ?? []
        return usable.first { $0.name == last.account } ?? usable.first { $0.preferred } ?? usable.first
    }

    var place: StartPlace? {
        account?.places.first { $0.id == last.place } ?? account?.places.first { $0.id == account?.place } ?? account?.places.first
    }

    /// The worktree it starts in: where new work goes in the project on that Mac.
    var worktree: Worktree? {
        core?.startWorktree(device: device, project: project, isolatesIn: place?.isolatesIn ?? [])
    }

    var canSend: Bool {
        guard stage == .ready || isFailed, !images.isEmpty || !words.isEmpty || !said.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return false }
        return core != nil
    }

    private var isFailed: Bool { if case .failed = stage { true } else { false } }

    // MARK: Sending

    func send() async {
        guard canSend, let core else { return }
        do {
            switch goes {
            case .new: try await start(core)
            case .session(let key): try await reply(core, key)
            }
        } catch {
            stage = .failed(codealongWords(error))
        }
    }

    private func start(_ core: Core) async throws {
        // Where the page says it goes, though its Mac may list another first by the time it answers.
        let shown = worktree
        let device = device
        try await reach(device)
        if choices == nil { await readChoices() }
        guard let account, let place else { throw CoreError.Failed(message: choicesProblem ?? "That Mac has no account to start a session on.") }
        guard let worktree = shown ?? worktree else { throw CoreError.Failed(message: "That Mac has nowhere to start this. Pick another project.") }
        let prompt = try await prompt(core, on: device)
        stage = .sending("Starting a session…")
        let started = try await Task.detached { try core.startSession(device: device, worktree: worktree.id, account: account.name, place: place.id, prompt: prompt, model: nil, effort: nil, newWorktree: false) }.value
        stage = .sent(started.message ?? "Started on \(macName(device)).")
    }

    private func reply(_ core: Core, _ key: String) async throws {
        guard let row = core.sessions(keys: [key]).first else { throw CoreError.Failed(message: "That session isn't on a linked Mac any more.") }
        try await reach(row.device)
        let prompt = try await prompt(core, on: row.device)
        stage = .sending("Sending…")
        let sent = try await Task.detached {
            let conv = try core.conversation(key: key)
            // As it stands now that its Mac has said, which can be after it was picked.
            let row = core.sessions(keys: [key]).first ?? row
            let rules = ReplyRules(row: row, way: conv.way(), choices: try? core.startChoices(device: row.device), resumePlace: nil)
            if rules.resuming, let place = rules.resumeAt { return try conv.resume(place: place.id, model: nil, effort: nil, prompt: prompt, doneAfter: false) }
            return try conv.send(text: prompt, now: false, doneAfter: false)
        }.value
        stage = .sent(sent.message)
    }

    /// Waits for `mac` to answer, a while: it's been connecting since the page opened.
    private func reach(_ mac: String) async throws {
        let name = macName(mac)
        stage = .sending("Connecting to \(name)…")
        for _ in 0..<80 {
            if let now = devices.first(where: { $0.key == mac }), now.online {
                guard now.remoteControl else { throw CoreError.Failed(message: "Remote control is off on \(name): turn it on in Codealong's Settings › Devices there.") }
                return
            }
            try await Task.sleep(for: .milliseconds(250))
        }
        throw CoreError.Failed(message: "\(name) isn't answering. It has to be awake, with Codealong running.")
    }

    /// What it's told: the images kept on its Mac, your words, then what was shared.
    private func prompt(_ core: Core, on mac: String) async throws -> String {
        var kept: [String] = []
        for (i, image) in images.enumerated() {
            stage = .sending(images.count == 1 ? "Sending the image…" : "Sending image \(i + 1) of \(images.count)…")
            let jpeg = image.jpeg
            kept.append(try await Task.detached { try core.keepImage(device: mac, name: "image.jpg", bytes: jpeg) }.value)
        }
        return plainMessage(said: said, shared: words, images: kept)
    }

    func macName(_ key: String) -> String { devices.first { $0.key == key }?.name ?? "your Mac" }

    // MARK: What's shared

    private func read(_ items: [NSExtensionItem]) async {
        var lines: [String] = []
        for item in items {
            for provider in item.attachments ?? [] {
                if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
                    if let data = await Self.data(provider, .image), let made = ImagePrep.jpeg(data) { images.append((made.data, ImagePrep.thumb(made.image))) }
                } else if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
                    if let url = await Self.url(provider), !url.isFileURL { lines.append(url.absoluteString) }
                } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                    if let text = await Self.text(provider) { lines.append(text) }
                }
            }
            // What an app says beside a link (its page's title), where that isn't the link again.
            if let beside = item.attributedContentText?.string.trimmingCharacters(in: .whitespacesAndNewlines), !beside.isEmpty, !lines.contains(where: { $0.contains(beside) || beside.contains($0) }) {
                lines.insert(beside, at: 0)
            }
        }
        words = lines.joined(separator: "\n")
        if images.isEmpty, words.isEmpty, case .reading = stage { stage = .failed("There was nothing in that Codealong can send: it takes images, links and words.") }
    }

    private static func data(_ provider: NSItemProvider, _ type: UTType) async -> Data? {
        await withCheckedContinuation { load(provider, type, $0) }
    }

    private static func url(_ provider: NSItemProvider) async -> URL? {
        await withCheckedContinuation { load(provider, $0) }
    }

    private static func text(_ provider: NSItemProvider) async -> String? {
        await withCheckedContinuation { load(provider, $0) }
    }

    // iOS answers these on threads of its own, so their closures belong to no actor.

    nonisolated private static func load(_ provider: NSItemProvider, _ type: UTType, _ done: CheckedContinuation<Data?, Never>) {
        _ = provider.loadDataRepresentation(for: type) { data, _ in done.resume(returning: data) }
    }

    nonisolated private static func load(_ provider: NSItemProvider, _ done: CheckedContinuation<URL?, Never>) {
        _ = provider.loadObject(ofClass: URL.self) { url, _ in done.resume(returning: url) }
    }

    nonisolated private static func load(_ provider: NSItemProvider, _ done: CheckedContinuation<String?, Never>) {
        _ = provider.loadObject(ofClass: String.self) { text, _ in done.resume(returning: text) }
    }
}

/// `words(_:)`, which the model's own `words` hides.
private func codealongWords(_ error: Error) -> String { words(error) }

/// Hands the core's change notices on; the core calls it on a thread of its own.
private final class Told: Listener {
    private let onChange: @Sendable () -> Void
    init(_ onChange: @escaping @Sendable () -> Void) { self.onChange = onChange }
    func changed() { onChange() }
}
