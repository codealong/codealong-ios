import Foundation

/// How a session takes a reply, from what its Mac says: where one that isn't running goes on, and
/// on what; a running one's model, and whether it can be switched. The share sheet goes by it too.
struct ReplyRules {
    let row: SessionRow?
    let way: Way?
    /// What its Mac can start, for its account's models and the places it can go on in.
    let choices: StartChoices?
    /// Where it goes on, picked: nil for what its Mac offers first.
    let resumePlace: String?
    /// Another session's message waits on its card for you to resume it with (`Pending.wake`):
    /// what you write drops that and goes in its place, and its Mac resumes it where it would
    /// (wakeask.rs `answer`), so there's nowhere to pick.
    var wakes = false

    /// Its account, as its Mac offers it for starts.
    var account: StartAccount? { choices?.accounts.first { $0.name == row?.account } }

    /// It isn't running, and its Mac lets you pick where it goes on.
    var resuming: Bool {
        guard case .resume = way, row?.live != true, !wakes else { return false }
        return account?.resumes.isEmpty == false
    }

    /// Where it goes on: the place picked, else the one its Mac's offers suit a phone best.
    var resumeAt: StartPlace? {
        let places = account?.resumes ?? []
        return places.first { $0.id == resumePlace } ?? places.first { $0.id == account?.resume } ?? places.first
    }

    /// That place takes a model and effort (the core's `place_takes_model`): the command line and
    /// Codealong do, the apps go on their own.
    var resumeTakesModel: Bool {
        resumeAt?.takesModel == true
    }

    /// The model it goes on with where it's resumed, with `picked` picked: in Codealong, the one it
    /// was on unless you pick another (the core's `resume_model`).
    func goesOnModel(picked: String?) -> String? {
        guard let account else { return picked }
        return resumeModel(account: account, place: resumeAt?.id, picked: picked, sessionModel: row?.model)
    }

    /// The mode it goes on in where it's resumed, with `picked` picked, and the others that place
    /// offers (the core's `resume_mode_at`): nil where it offers none, as on a Mac from before 0.70.
    func goesOnMode(picked: String?) -> ResumeMode? {
        guard let resumeAt else { return nil }
        return resumeModeAt(place: resumeAt, ran: row?.mode, bot: row?.bot, picked: picked)
    }

    /// The effort levels that model takes (the core's `efforts_for`).
    func goesOnEfforts(picked: String?) -> [StartModel] {
        guard let account else { return [] }
        return effortsFor(account: account, model: goesOnModel(picked: picked), keep: nil)
    }

    /// The effort levels it can be switched to on the model it's on, the one it's on among them
    /// (the core's `session_efforts`).
    var switchEfforts: [StartModel] {
        guard let account else { return [] }
        return sessionEfforts(account: account, model: row?.model, keep: row?.effort)
    }

    /// What its Mac sends it goes to an app that runs it on its own model and effort (the Codex
    /// app, Cursor, OpenCode), running or not.
    var goesOnWithIt: Bool {
        switch way {
        case .cursor, .codexApp, .opencode: true
        default: false
        }
    }

    /// Its app takes a switch of model or effort whenever, for its next turn (the Codex app's).
    var inApp: Bool { goesOnWithIt && account?.switchesInApp == true }

    /// It's where Codealong can switch it: one Codealong runs, running or not where its Mac picks
    /// it up again to (the core's `switchesStopped`, 0.33 and later), or a running one whose box
    /// its Mac's words land in as typed, its terminal or a background job's, which its account's
    /// service pastes into (the Mac's SessionReply.tsx `switchable`, `typesCommands`). A message on
    /// a socket or to an app would hand `/model` to the agent as a prompt. A Mac from before
    /// 2026-11-09 switches only what it types into a terminal, and says so when asked to switch a
    /// job.
    private var switchable: Bool {
        guard let row else { return false }
        if row.switchesStopped { return true }
        guard row.live else { return false }
        if row.hosted { return true }
        switch way {
        case .typed, .background: return true
        default: return false
        }
    }

    /// It can be switched to another of its account's models, as the Mac's reply box has it: one
    /// Codealong runs, one its Mac types into where its harness's command does it, or one whose
    /// app takes a switch.
    var switchesModel: Bool {
        guard let row, let account, !account.models.isEmpty else { return false }
        return inApp || (switchable && (row.hosted || account.switchesModel))
    }

    /// It can be switched to another of its account's effort levels, as its model can.
    var switchesEffort: Bool {
        guard let row, let account, !account.efforts.isEmpty else { return false }
        return inApp || (switchable && (row.hosted || account.switchesEffort))
    }

    /// It switches to another of the modes it offers, any time, where its Mac lists them (the
    /// Mac's SessionReply.tsx `switchesMode`): one Codealong runs, through its agent, running or not
    /// (its Mac picks it up for the switch, as one before 0.70 does too where it lists them), and one
    /// in a terminal or a Claude Code background job, by Shift+Tab pressed there (the Mac's cycle.rs), which its Mac refuses while
    /// it waits on you, and says why.
    var switchesMode: Bool {
        guard let row, row.live || row.hosted else { return false }
        return row.modes.filter { !$0.id.isEmpty }.count > 1
    }

    /// Accept all can be turned on or off for it (the core's `takes_accept_all`).
    var takesAcceptAll: Bool { row?.takesAcceptAll == true }

    /// Why a switch of model or effort waits, as a phrase a sentence ends with, or nil when it
    /// can go now (the Mac's SessionReply.tsx `busy`): while it waits on you at a prompt, where
    /// the command would answer it, and while its turn runs where its harness would hold the
    /// command as a prompt. One whose harness runs it at once (Claude Code's,
    /// `switchesMidTurn`) goes on with the turn's next step on the new model. An app takes one
    /// whenever, for the next turn, and so does one Codealong runs on a Mac that holds a switch
    /// made while its turn runs or waits on you until the turn ends (the core's `queuesSwitches`,
    /// 0.32 and later); on a Mac before, one Codealong runs takes one only between turns.
    var switchWaits: String? {
        guard !inApp, let row, !row.queuesSwitches else { return nil }
        if row.atAPrompt { return "once you’ve answered it" }
        let midTurn = !row.hosted && account?.switchesMidTurn == true
        if !midTurn && (row.status == .working || row.stalled) { return "once its turn ends" }
        return nil
    }

    /// A switch of model or effort goes on with its next turn, not this one: an app's, and one
    /// whose Mac holds it while its turn runs or waits on you (the Mac's SessionReply.tsx
    /// `nextTurn`).
    var switchesNextTurn: Bool {
        guard let row else { return false }
        return inApp || (row.queuesSwitches && (row.status == .working || row.status == .needs || row.stalled))
    }

    /// What its menu switches, as words a sentence ends with: "model, effort or mode", or only
    /// those it offers (a terminal's mode alone).
    var switchesWords: String {
        let what = [switchesModel ? "model" : nil, switchesEffort ? "effort" : nil, switchesMode ? "mode" : nil].compactMap { $0 }
        guard let last = what.last else { return takesAcceptAll ? "Accept all" : "model" }
        return what.count > 1 ? "\(what.dropLast().joined(separator: ", ")) or \(last)" : last
    }

    /// It says what it's on beside the box: a running one, one an app goes on with, or one
    /// Codealong runs whose Mac switches it while it isn't running.
    var showsModel: Bool {
        guard let row, !resuming, row.live || goesOnWithIt || row.switchesStopped else { return false }
        return switchesModel || switchesEffort || switchesMode || takesAcceptAll || row.acceptsAll || row.model != nil || row.effort != nil
    }
}
