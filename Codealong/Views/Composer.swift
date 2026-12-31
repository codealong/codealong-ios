import SwiftUI

/// Where a new session starts, as the start box's menus set it: the Mac, the repo and the
/// worktree in it or a new one its harness or Codealong makes, the account, model and effort, and where it
/// runs. The list keeps it, reading the Mac's choices on the navigation stack, so they're there
/// when you're back from a session.
struct Composer {
    var device: String?
    /// The worktree picked by hand, by id on `device`; none goes by `worktree(store:project:)`'s default.
    var worktreeID: String?
    /// A repo picked in the repo menu, while no worktree is: where new work goes in it, which
    /// follows the place picked before or after it (`worktree(store:project:)`).
    var repo: (project: String, repo: String)?
    /// The repo new work went in by default as the box was opened to write in it, which it keeps
    /// while it's open: by default is where a worktree was last active, and with several agents at
    /// work that moved from repo to repo under what you were writing.
    private var openedIn: (project: String, repo: String)?
    var newWorktree = false
    var choices: StartChoices?
    var choicesProblem: String?
    var account: String?
    var place: String?
    /// Another model can take fewer effort levels (Codex's older ones): a level it doesn't take
    /// goes, as the Mac's menu drops it.
    var model: String? {
        didSet { if let effort, !efforts.contains(where: { $0.id == effort }) { self.effort = nil } }
    }
    var effort: String?
    /// The next start is kept apart from your other sessions, both ways (the Mac's hat and glasses): on
    /// for that one, and off again once it, or what was written, has gone.
    var incognito = false

    var chosenAccount: StartAccount? { choices?.accounts.first { $0.name == account } }

    /// The place picked, as the Mac chosen offers it now: none while its choices are asked for
    /// again (a reconnect), when what it takes isn't known.
    var chosenPlace: StartPlace? { chosenAccount?.places.first { $0.id == place } }

    /// The main checkouts on `device` that a session started at the place picked moves out of
    /// into a worktree of its own before it changes anything (Claude Code's background jobs), so
    /// it starts in one of those whatever work is under way there. None from Macs before
    /// 2026-11-16.
    var isolatesIn: [String] { chosenPlace?.isolatesIn ?? [] }

    /// Who makes a new worktree for a session started at the place picked (the core's
    /// `new_worktree_by`): its harness on its command line, or Codealong; none where nobody does
    /// from here, as the apps have their own choice on their new-session pages.
    var newWorktreeBy: String? {
        chosenPlace?.newWorktreeBy
    }

    var takesNewWorktree: Bool { newWorktreeBy != nil }

    /// A new worktree is what starts, at `w`: a chat has no repo to make one of.
    func inNewWorktree(_ w: Worktree) -> Bool { takesNewWorktree && newWorktree && !w.chat }

    /// The place chosen takes a model and effort, as its Mac's do (the core's
    /// `place_takes_model`): the command line, Codealong and a start in the Codex app; the other
    /// apps choose their own.
    var takesModel: Bool {
        chosenPlace?.takesModel == true
    }

    /// Background is a terminal opened behind the Mac's windows, for a harness with no background
    /// service of its own.
    var behind: Bool {
        place == "background" && chosenAccount?.places.first { $0.id == "background" }?.behind == true
    }

    var modelLabel: String? {
        guard let model, takesModel else { return nil }
        return modelName(model: model, models: chosenAccount?.models ?? [])
    }

    /// The model it starts on unless you pick one, as people say it.
    var defaultModelLabel: String? {
        chosenAccount?.defaultModel.map { modelName(model: $0, models: chosenAccount?.models ?? []) }
    }

    /// The effort levels the account picked takes on the model picked (the core's `efforts_for`).
    var efforts: [StartModel] {
        chosenAccount.map { effortsFor(account: $0, model: model, keep: nil) } ?? []
    }

    var effortLabel: String? {
        guard let effort, takesModel else { return nil }
        return efforts.first { $0.id == effort }?.label ?? effort
    }

    /// The worktree to start in: the one picked; else where new work goes in the repo picked, else
    /// in the project the list shows, as the Mac's panel picks one, at the place picked (the core's
    /// `start_worktree_in` and `start_worktree`). Improving Codealong, only where one's picked: with
    /// its source gone from this Mac's list, or on a Mac that hasn't got it, it starts nowhere
    /// rather than in another repo, as the Mac's does (Quick.tsx `laneWith`).
    @MainActor func worktree(store: Store, project: String) -> Worktree? {
        guard let device else { return nil }
        if let id = worktreeID, let w = store.worktrees(device).first(where: { $0.id == id }) { return w }
        if let repo, let w = store.startWorktreeIn(device, project: repo.project, repo: repo.repo, newWorktree: false, isolatesIn: isolatesIn) { return w }
        if store.improving != nil { return nil }
        if let openedIn, let w = store.startWorktreeIn(device, project: openedIn.project, repo: openedIn.repo, newWorktree: false, isolatesIn: isolatesIn) { return w }
        return store.startWorktree(device, project: project, isolatesIn: isolatesIn)
    }

    /// The box opened to write in it, on the list's `project`, or folded (`open` false).
    @MainActor mutating func hold(_ open: Bool, store: Store, project: String) {
        openedIn = nil
        guard open, let device, let w = store.startWorktree(device, project: project, isolatesIn: isolatesIn), !w.chat else { return }
        openedIn = (w.project, w.repo)
    }

    /// A repo picked: where new work starts in it, as the place picked has it now or later (the
    /// core's `start_worktree_in`). New worktree, while it's on, is made from the repo's checkout
    /// for it as the session starts (`startWorktree`).
    mutating func pick(_ r: StartRepo) {
        worktreeID = nil
        repo = (r.project, r.repo)
    }

    /// The start moved to another Mac, keeping the repo it was going to start in where that Mac
    /// has it, coming back too (the core's `repo_on`); else where new work goes there by default.
    /// Improving Codealong, moved on from a Mac without its source, it looks for the source
    /// improving began with.
    @MainActor mutating func move(to mac: String?, store: Store, project: String) {
        guard mac != device else { return }
        let at = worktree(store: store, project: project)
        let target = at == nil ? store.improving?.target : nil
        device = mac
        pick(worktree: nil)
        guard let mac, let from = at?.device ?? target?.device, let id = at?.id ?? target?.worktree else { return }
        guard let there = store.repoOn(mac, of: id, from: from) else { return }
        // Another repo there has its name too: only a worktree says which.
        if let worktree = there.worktree { pick(worktree: worktree) } else { repo = (there.project, there.repo) }
    }

    /// A worktree picked, in its repo's menu or by its name: a session starts just there.
    mutating func pick(_ w: Worktree) {
        newWorktree = false
        pick(worktree: w.id)
    }

    /// A worktree to start in, by its id on `device`, whatever the place; none goes back to where
    /// new work goes.
    mutating func pick(worktree id: String?) {
        worktreeID = id
        repo = nil
    }

    /// Where the box's start goes: a new worktree is made from its repo's checkout for it,
    /// whichever of the repo's worktrees is picked, which is where it starts once New worktree is
    /// off or the account makes none (as the Mac's panel starts, its `startLane`).
    @MainActor func startWorktree(store: Store, project: String) -> Worktree? {
        guard let w = worktree(store: store, project: project) else { return nil }
        guard inNewWorktree(w), let device else { return w }
        return store.newWorktreeFrom(device, worktree: w.id) ?? w
    }

    /// Starting from the box does what `s` does: it starts in the same worktree, in a new one
    /// of its own or not as the box would, with the same account. The box is that start,
    /// so it isn't listed over it too.
    @MainActor func startsAs(_ s: Suggestion, store: Store, project: String) -> Bool {
        guard s.kind == .start, let w = s.worktree, let here = startWorktree(store: store, project: project), w.id == here.id, w.device == here.device else { return false }
        // As a start makes it: only an account that makes worktrees does, and never for a chat.
        let tree = takesNewWorktree && !w.chat
        return (tree && s.newWorktree) == (tree && newWorktree)
    }

    /// What starting does, in a sentence, as the Mac's panel says it (start.ts `startDoes`).
    func happens(in w: Worktree, newWorktree tree: Bool) -> String {
        let on = [modelLabel, effortLabel.map { effortPhrase(word: $0) }].compactMap { $0 }.joined(separator: ", ")
        let who = (account ?? "a session") + (on.isEmpty ? "" : " on \(on)")
        // A chat goes in a folder of its own, in no project.
        let name = w.chat ? "a folder of its own" : w.main ? "\(w.name) (main)" : w.name
        let tree = tree && !w.chat
        switch place {
        case "codealong":
            let runs = tree ? "makes a new worktree of \(w.repo) and runs \(who) there" : "runs \(who) in \(name)"
            return "Codealong \(runs). Its replies show here as they're written."
        case "claude-app": return "The Claude app opens a new session in \(name) with this prompt filled in, for someone at the Mac to send."
        case "codex-app": return "The Codex app starts a new thread in \(name) on this prompt."
        default:
            let how = place == "background" ? (behind ? " in a terminal behind the Mac's windows" : " in the background") : " in a terminal"
            return tree ? "\(newWorktreeBy ?? "Its harness") makes a new worktree of \(w.repo) and starts \(who) there\(how)." : "Starts \(who) in \(name)\(how)."
        }
    }
}
