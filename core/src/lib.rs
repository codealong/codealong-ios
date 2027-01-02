//! The phone app's core, over codealong-peer's client: it links with Macs by their link codes,
//! keeps each one's feed, and hands the Swift side what it shows as plain records, already sorted,
//! so Swift never parses JSON or re-derives a rule. What a session says (its headline, its detail)
//! was worked out by the Mac it's on and comes in its feed as is.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use codealong_peer::api::{self, params};
use codealong_peer::client::Client;
use codealong_peer::feed::{remote_key, split_remote};
use codealong_peer::model::{BackgroundTask, Harness, Lane, Need, OriginHow, PrState, Reuse, Session, SessionLimit, Status as PeerStatus, Surface, ELSEWHERE, START_WAITS, TERMINAL_ASKS};
use codealong_peer::{net, proto};

use sent::SentAt;
use session_prs::SessionPr;

uniffi::setup_scaffolding!();

/// The checkout this core was built from, which `.cargo/config.toml` sets. Every worktree builds
/// into one folder under the same names, and cargo rebuilds a crate when a variable it reads
/// changes: without this it can take another worktree's core for this one's, by its file times.
const _CHECKOUT: Option<&str> = option_env!("CODEALONG_IOS_CHECKOUT");

mod github;
mod archive;
mod asked;
mod blocked;
mod bots;
mod briefs;
mod calls;
mod directives;
mod details;
mod done_after;
mod files;
mod forks;
mod glance;
mod helpers;
mod html;
mod kept;
mod limits;
mod line;
mod listening;
mod live;
mod md;
mod md_html;
mod mentions;
mod merge;
mod named;
mod notices;
mod prs;
mod lists;
mod queue;
mod quick;
mod refs;
mod resume_mode;
mod returned;
mod review;
mod review_reply;
mod run;
mod scheduled;
mod sent;
mod session_prs;
mod signin;
mod snooze;
mod sounds;
mod spoken;
mod steps;
mod terminals;
mod todos;
mod turns;
mod vocab;
mod working;
pub use files::{FileBundle, FileLook, FolderLook, SessionFiles};
pub use limits::AccountLimitNote;
pub use forks::{ForkAt, MessageFork, SessionFork};
pub use helpers::HelperLine;
pub use lists::*;
pub use md::*;
pub use quick::*;
pub use resume_mode::{ResumeMode, ResumeModes};
pub use run::{bang_command, CodeRun};
pub use scheduled::{ScheduleAsk, ScheduleCommand};
pub use signin::{MacAccount, SignInRun, SignInStep};
pub use snooze::{snooze_ends, AutoSnooze, SnoozeClock, SnoozeWake};
pub use sounds::Sound;
pub use terminals::*;
pub use turns::*;

/// Changes reach Swift at most this often: a busy Mac sends a feed a second, and each can come
/// with several connections' worth of changes.
const COALESCE: Duration = Duration::from_millis(150);
/// The inbox snapshot keeps idle or stopped sessions this long after their last prompt.
const RECENT_MS: i64 = 3 * 24 * 60 * 60 * 1000;
/// Pages read back past the oldest shown, looking for the prompt behind it, before giving up, as
/// the Mac's panel does.
const LOOK_BACK: usize = 16;
/// How long a request that acts on a session waits for its Mac, as the client's own do.
const ACT_WAIT: Duration = Duration::from_secs(40);
/// How long a request that only reads waits, as the client's own do.
const READ_WAIT: Duration = Duration::from_secs(15);
/// How long a switch of model or effort waits for its Mac: longer than the client's own do,
/// since a Mac of 0.33 or later first picks a session Codealong runs back up in its agent when
/// it isn't running, which it gives 90 seconds (acp.rs `REQUEST_TIMEOUT`, `ready_options`).
const SWITCH_WAIT: Duration = Duration::from_secs(100);

/// What Swift implements to hear that `Core::snapshot` has something new.
#[uniffi::export(callback_interface)]
pub trait Listener: Send + Sync {
    fn changed(&self);
}

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum CoreError {
    Failed(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Failed(s) => f.write_str(s),
        }
    }
}

impl From<String> for CoreError {
    fn from(s: String) -> Self {
        CoreError::Failed(s)
    }
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Needs,
    Error,
    Working,
    Unread,
    Idle,
    Stopped,
}

impl From<PeerStatus> for Status {
    fn from(s: PeerStatus) -> Self {
        match s {
            PeerStatus::Needs => Status::Needs,
            PeerStatus::Error => Status::Error,
            PeerStatus::Working => Status::Working,
            PeerStatus::Unread => Status::Unread,
            PeerStatus::Idle => Status::Idle,
            PeerStatus::Stopped => Status::Stopped,
        }
    }
}

/// A Mac this phone is linked with.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct DeviceRow {
    pub key: String,
    pub short: String,
    pub name: String,
    pub online: bool,
    pub remote_control: bool,
    /// Its sessions can listen through this phone (`listening`): it's here, takes remote control,
    /// and is new enough.
    pub takes_ears: bool,
    /// Its sessions can be called from this phone (`calls`): it's here, takes remote control, and is
    /// new enough.
    pub takes_calls: bool,
    /// Its sessions and bots can be made Loud from here (`Core::loud`): it's here, and is new enough.
    pub takes_loud: bool,
    /// It archives what a bot's ask offers from here (`BotTalk::archive`): it's here and new enough, and
    /// remote control, which that needs too, is `remote_control`.
    pub takes_asks: bool,
    /// It merges the PR a bot's ask offers from here (`BotTalk::merge`), the same.
    pub takes_merges: bool,
    /// Why a session started there can't be kept apart from your others (`Core::start_session`'s
    /// `incognito`): its Codealong is from before it could. None where it can.
    pub not_apart: Option<String>,
    /// Why it tells this phone nothing of what asks you something there, once it was asked to
    /// (`notices`): none when it does, and while it isn't known.
    pub notices_missing: Option<String>,
    pub last_seen: Option<i64>,
    /// It still has this phone on its list.
    pub linked_back: bool,
    /// It's connected and has sent its feed since (`fed_since_connected`): what's shown of it is how
    /// things are, not how they were.
    pub current: bool,
    /// Its first scan hasn't finished.
    pub loading: bool,
    pub sessions: u32,
    /// How busy it is, while it's connected (`machine_load`). None from Macs before 2026-11-17,
    /// and from one that measured nothing.
    pub load: Option<MachineLoad>,
    /// Its accounts, and how each stands there, as its usage says (`signin::accounts_of`).
    pub accounts: Vec<MacAccount>,
    /// Why its accounts can't be signed in from here now, where they can't (`signin`): away,
    /// remote control off, or a Codealong from before it could.
    pub sign_in_blocked: Option<String>,
}

/// How busy a Mac is, as it reads itself every half a minute (the main repo's load.rs), for
/// choosing where to start something, as the Mac's machine menu says it (machineLoad.ts, LoadTag.tsx).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MachineLoad {
    /// In a word, from the most room to the least (`LoadLevel`): "Calm" (CPUs to spare and memory
    /// enough), "Busy" (CPUs mostly in use, or memory getting short, but keeping up) or "Strained" (next
    /// to no CPU time left, or memory critical: everything there waits, a new session too).
    pub word: String,
    /// Its numbers, as the Mac's tooltip says them: "45% of its 10 CPUs busy, 40% of memory free,
    /// 120 GB of disk free".
    pub numbers: String,
    /// Its disk, where it's getting full: "Disk getting full", or "Disk almost full" (a build or a
    /// session writing there may fail), as the Mac's load card says it (machineLoad.ts `loadSays`,
    /// `loadAlert`). Kept apart from `word`: a full disk doesn't slow what starts there. None while
    /// it has room, and from Macs before 0.54, which don't say.
    pub disk: Option<String>,
}

/// Whether a Mac is connected and a feed has come since the connection opened (its first always
/// comes, with its own state): until then what it said is from before, as the Mac's peers.rs
/// `caught_up` has it. The client moves `last_seen` on each feed and as a connection closes.
fn fed_since_connected(d: &codealong_peer::client::Device) -> bool {
    d.online && d.since.is_some_and(|since| d.last_seen.is_some_and(|seen| seen >= since))
}

/// A Mac's load as the phone shows it, while it's connected and has said it on this connection
/// (`current`, `fed_since_connected`), as the Mac's machine menu leaves out one that's away or
/// just back (machineLoad.ts `loadNumbers`, peers.rs `caught_up`).
fn machine_load(load: Option<&codealong_peer::model::Load>, current: bool) -> Option<MachineLoad> {
    use codealong_peer::model::LoadLevel;
    let l = load.filter(|_| current)?;
    let word = match l.level {
        LoadLevel::Calm => "Calm",
        LoadLevel::Busy => "Busy",
        LoadLevel::Strained => "Strained",
    };
    let mut parts = Vec::new();
    // How much of their time its CPUs are in use, which its level goes by; the load average only where
    // that isn't said, which can be high with CPUs to spare.
    if let Some(idle) = l.cpu_idle {
        parts.push(format!("{}% of its {} CPUs busy", 100u32.saturating_sub(idle), l.cpus));
    } else if let Some(per) = l.per_cpu {
        parts.push(format!("load {per} per CPU of {}", l.cpus));
    }
    if let Some(free) = l.memory_free {
        parts.push(format!("{free}% of memory free"));
    }
    if l.memory_short {
        parts.push("memory getting short".to_string());
    }
    if let Some(disk) = &l.disk {
        parts.push(format!("{} of disk free{}", disk_bytes(disk.free), if disk.level == LoadLevel::Strained { ", almost full" } else { "" }));
    }
    let disk = l.disk.as_ref().and_then(|d| match d.level {
        LoadLevel::Calm => None,
        LoadLevel::Busy => Some("Disk getting full".to_string()),
        LoadLevel::Strained => Some("Disk almost full".to_string()),
    });
    Some(MachineLoad { word: word.into(), numbers: parts.join(", "), disk })
}

/// A disk's bytes as Finder counts them, in thousands: "8.3 GB", "120 GB", "1.2 TB"
/// (machineLoad.ts `diskBytes`).
fn disk_bytes(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1000.0 {
        format!("{:.1} TB", gb / 1000.0)
    } else if gb >= 10.0 {
        format!("{} GB", gb.round())
    } else {
        format!("{gb:.1} GB")
    }
}

/// The inbox's sections, in order, as the Mac's Sessions view has them. What waits on you is the
/// first two, which send and next works through.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxSection {
    NeedsYou,
    YourTurn,
    Working,
    /// Snoozed from its Mac and not running: it waits apart until its time.
    Snoozed,
    Recent,
}

/// A session, as the inbox lists it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SessionRow {
    /// `@<device short id>:<session key>`: unique across Macs.
    pub key: String,
    pub device: String,
    pub device_name: String,
    pub device_online: bool,
    pub title: String,
    /// The Mac's own sentence for it; backtick spans are code, `{ago:<ms>}` and `{for:<ms>}` live times.
    pub headline: String,
    pub detail: Option<String>,
    /// `detail` as its row in the list says it, beside `since`: without the time a working
    /// session's leads with (`{for:<ms>} · running …`), which that time says (the Mac's
    /// rowSignal.ts `stripWorkingFor`).
    pub list_detail: Option<String>,
    pub status: Status,
    /// It says it's working but nothing has happened for a long while.
    pub stalled: bool,
    pub harness: String,
    pub account: String,
    pub project: String,
    pub repo: String,
    pub worktree: String,
    /// What its row calls its worktree, as the Mac's worktree chip does (rowSignal.ts
    /// `worktreeChipParts`): a reusable worktree by its own name, a main checkout and one made
    /// for a single piece of work by its repo, as the made-up name (`fix-login-a3`) says little.
    pub place: String,
    /// `place` in a list of every project: after its project (`Northwind / atlas`), or the project
    /// alone where the repo is called as it is (ProjectSaid.tsx `projectSaid`).
    pub place_across: String,
    /// Its worktree's id on its Mac (the worktree's path there).
    pub worktree_id: String,
    /// Its place among its Mac's pinned sessions, the first 0; none when it isn't pinned, or its
    /// Mac is from before 2026-10-13 and doesn't say.
    pub pinned: Option<u32>,
    pub branch: Option<String>,
    pub last_prompt_at: i64,
    pub last_activity: i64,
    /// When its status began, as it's listed: when it paged you, where its turn goes on
    /// (`paged_midturn`; the Mac's lanes.ts `statusAt`), or its bot last asked you (`asked_midturn`).
    pub status_since: Option<i64>,
    /// What its time in the list counts from: while it's listed with what's working, when it
    /// began on what you last asked (the Mac's lanes.ts `workingSince`, which its row's time says
    /// since 2026-11-21); else when its state began.
    pub since: i64,
    /// `since` is when it began on what you last asked, so its time says how long it has worked
    /// (`<1m` at first, format.ts `elapsedShort`) rather than how long ago something happened.
    pub at_work: bool,
    /// Its own turn is over, but reporting helpers it started (`--helper --report`) still work or
    /// wait on you (`Session::waiting_helpers`, lanes.ts `waitingOnHelpers`): listed with what's
    /// working and drawn waiting, its time since the earliest of them began, and its detail and
    /// the end of its conversation say how many (`waits_on`). False while it's snoozed, and from
    /// Macs before 0.46, which list it as idle.
    pub waits_on_helpers: bool,
    /// Codealong runs it on its Mac (over ACP): its reply streams, and a turn can be stopped.
    pub hosted: bool,
    pub section: InboxSection,
    /// When it's back, while it's snoozed and not running.
    pub snoozed_until: Option<i64>,
    /// Its snooze is until its account has room again (`Session::snoozed_for_room`): its Mac wakes
    /// it once the usage limit that stopped it is over, so `snoozed_until` is only the latest, and
    /// it says "until it has room" in place of a time (the Mac's `snoozedWords`, its row's Room
    /// chip). False while it isn't snoozed, and from Macs before 0.34.
    pub snoozed_for_room: bool,
    /// It's snoozed on its Mac, working or not: one snoozed while it works (until its turn ends,
    /// say) has no `snoozed_until`, since it's listed with what's working, yet Wake now wakes it,
    /// as its Mac's menu offers.
    pub snoozed: bool,
    /// What ends its snooze sooner, while it's snoozed (`snoozed`, `Session::snoozed_wake`): its
    /// account having room (as `snoozed_for_room` says), its PR's checks finishing, activity on
    /// its PR, or its turn ending, its time the latest. None from Macs before 0.38, but for room.
    pub snoozed_wake: Option<SnoozeWake>,
    pub started_at: Option<i64>,
    /// Its process is running: a prompt reaches it as its next message.
    pub live: bool,
    /// It's in an app (the Claude or Codex app), not a terminal.
    pub in_app: bool,
    /// Where to go to answer what it asks when that can't be answered from here
    /// (`Pending::cannot`), as the Mac's composer says it of a session on another device
    /// (SessionReply.tsx `remoteAnswerWhere`, since 2026-11-23): "Answer in Ghostty on MacBook
    /// Pro", in the app it's in, or "Answer on MacBook Pro" where its Mac doesn't say what it runs
    /// in or Codealong runs it.
    pub answer_where: String,
    /// What a Send to suggestion row says sending to it does (the Mac's route.ts
    /// `suggestionWords`).
    pub send_why: String,
    /// Its reply asks you something, so what's typed next is its answer.
    pub asks: bool,
    /// Its worktree's PR, as "#12 Title", for the quick search to find it by.
    pub pr: Option<String>,
    /// Its worktree's PR, by which `quick::pr_owners` finds the one it's on where no PR lists it.
    pub worktree_pr: Option<WorktreePr>,
    /// The PRs it's on, as its page names them (`SessionPrs::page`): the ones it worked on, its
    /// helpers' while they're open among them, else its worktree's. The open ones first.
    pub prs: Vec<SessionPr>,
    /// The PRs its row shows (`SessionPrs::row`): its open ones, then its worktree's.
    pub row_prs: Vec<SessionPr>,
    /// The PRs its row shows under its worktree's heading, which shows the worktree's
    /// (`SessionPrs::row_in_worktree`).
    pub prs_in_worktree: Vec<SessionPr>,
    /// A finished turn waiting on you to read it, or a reply that asks you something: marking it
    /// seen settles it (the Mac's lanes.ts `seenable`).
    pub seenable: bool,
    /// Its turn is over and seen, and it isn't archived: it can be marked unread, Your turn again
    /// until it's seen or prompted (lanes.ts `unreadable`).
    pub unreadable: bool,
    /// Its turn is running and its Mac can stop it: what the harness's own Stop sends, or Escape
    /// in its terminal.
    pub stoppable: bool,
    /// Its turn is running and a message can reach the agent in that turn at once (Send now).
    pub steerable: bool,
    /// The model it's on, as its harness names it, where its Mac says.
    pub model: Option<String>,
    /// The reasoning effort it's on, as its harness names the level (`high`, `xhigh`), where its
    /// Mac says.
    pub effort: Option<String>,
    /// How it goes about what would need your say (Claude Code's manual, plan or bypass
    /// permissions), as its harness last wrote it, where its Mac says.
    pub mode: Option<ModeChoice>,
    /// The modes it can be switched to from here, in its agent's order (`Session::modes`): for a
    /// session Codealong runs, whose agent takes a switch, and one in a terminal its Mac presses
    /// Shift+Tab in (cycle.rs), a Claude Code background job's too from Macs since 2026-11-13;
    /// none for one that runs elsewhere, nor from Macs that can't switch it.
    pub modes: Vec<ModeChoice>,
    /// Accept all is on: its Mac's Codealong allows its tool calls for you as they come, while
    /// plans, questions and links still wait on you (`Session::accept_all`).
    pub accepts_all: bool,
    /// Accept all can be turned on or off from here (`Conversation::set_accept_all`): for a session
    /// Codealong runs, on a Mac from 0.63, but not a bot's that's set to ask before it changes
    /// anything (the Mac's ModeLabel.tsx `ModeControls`).
    pub takes_accept_all: bool,
    /// The messages its harness holds until the turn it's taking ends, in the order they'll go,
    /// where its harness says what they are (the Codex app's queue), whoever sent them.
    pub queued: Vec<HeldMessage>,
    /// Edit and Remove beside a message it holds: while the turn would take it sooner
    /// (`steerable`, which Send now goes by), and wherever Codealong holds them itself, as for a
    /// session it runs, whose messages wait for the turn to end whether or not its agent could
    /// take one sooner (the Mac's SessionThread.tsx).
    pub unqueues: bool,
    /// Messages Codealong held for it that it didn't send on, since the turn they waited for was
    /// stopped or ended on an error (`Session::returned_queued`), until its next turn begins:
    /// they go back in its box (`Conversation::take_returned`).
    pub returned: Vec<HeldMessage>,
    /// When the latest message its harness holds came, where its harness says only that
    /// (Antigravity's terminal UI); none when it holds none.
    pub queued_at: Option<i64>,
    /// What its being Flagged comes to (`Session::flagged`): its provider's safety filter ended a turn
    /// of it, so its Mac sends it nothing by itself by default. None for one that isn't, and while
    /// `blocked` says it.
    pub flagged: Option<String>,
    /// Its provider's safety filter ended its last turn, and nothing has been said since
    /// (`Session::blocked`, Macs from 0.68).
    pub blocked: Option<blocked::BlockedTurn>,
    /// The filter blocked replies since your last prompt that its agent went on from by itself
    /// (`Session::blocked_replies`, Macs from 0.68).
    pub blocked_replies: Option<blocked::BlockedReplies>,
    /// It's kept apart from your other sessions, but for its helpers (`Session::incognito`): their
    /// agents aren't told of it, nor it of them. False from Macs before 0.68.
    pub incognito: bool,
    /// Its last turn was cut off partway (its terminal closed, Codealong or the machine restarted)
    /// and nothing has been said since: what that comes to, as the Mac says it.
    pub cut_off: Option<String>,
    /// Carry on beside `cut_off`: Codealong runs it and its Mac takes it up there again, telling
    /// it once to carry on (`Conversation::carry_on`; the Mac's menus.ts `carriesOn`). Not where
    /// it runs, has moved on, or its Mac is from before 0.41, which has no such Carry on.
    pub carries_on: bool,
    /// It's taking a turn, or stuck in one, so a message sent now waits on that rather than
    /// starting one (the Mac's ahead.ts `sendAhead` `working`, with lanes.ts `stuckMidTurn`).
    pub mid_turn: bool,
    /// While it runs, the page that opens it in the Claude app, through its Remote Control: what
    /// you type there goes to it where it runs.
    pub remote_control: Option<String>,
    /// Its harness can go on from before a prompt of yours, as a copy (Edit from here): Claude
    /// Code, Codex and OpenCode can, as the Mac's harness.ts `EDITS` has it.
    pub edits: bool,
    /// What its Fork does: opens a copy that waits for your next message from a Mac of 0.58 or
    /// later, forks it in the background from one before (`forks::session_fork`).
    pub fork: SessionFork,
    /// It can be asked on the side, by a throwaway copy of its conversation on its Mac (`Conversation::ask_side`):
    /// Claude Code, Codex and Antigravity can, as the Mac's slash.ts `side` has it. A Mac before
    /// 0.28 refuses an Antigravity session's, saying it has none.
    pub sides: bool,
    /// Rename…, where its harness keeps a name for it that Codealong can set, as the Mac's
    /// harness.ts `renames` has it: Claude Code, Codex (not an archived thread), OpenCode and
    /// Antigravity (a Mac before 0.31 refuses an Antigravity session's, saying why); or where it
    /// names its bot.
    pub rename: Option<RenameAsk>,
    /// The app its Mac's config has it owned and run by (`Session::host_app`, the Mac's
    /// HostAppBits.tsx), by its name there: it's read here and answered in that app, since its Mac
    /// sends it nothing and never goes on with it elsewhere. None from Macs before 0.60.
    pub host_app: Option<String>,
    /// The session it came from, when its harness or Codealong wrote that down.
    pub origin: Option<SessionOrigin>,
    /// It was moved to another account, and the copy that carries it on there is on its Mac's
    /// board (the Mac's lineage.ts `movedTargets`): the Mac's row shows a Moved to chip that goes
    /// to it. From a Mac of 0.35 or later, only where it says so (`Session::moved_to`), so not one
    /// handed off with the original kept open; from one before, as its lineage reads.
    pub moved_to: Option<MovedTo>,
    /// Its Mac says it moved to another account or harness and goes on as this copy, which its Mac
    /// lists (`Session::moved_to`, 0.35 and later): it's neither sent to nor resumed there, so its
    /// page has no box of its own, only a line that opens the copy, whose box is what you write in,
    /// as the Mac's panel gives it the copy's box (MovedNote.tsx). Not one handed off with the
    /// original kept open, which goes on as itself. None from a Mac before, which still turns a send
    /// away saying where it went.
    pub goes_on_as: Option<MovedTo>,
    /// Its account is already at a usage limit a new turn on it would stop at, though its own last
    /// turn didn't (the Mac's accountLimit.ts `accountLimitFor`), while it isn't working.
    pub account_limit: Option<AccountLimitNote>,
    /// The other sessions it has been messaging lately (`peer_talk`), each opening where it's
    /// listed, as the Mac's header shows them.
    pub peers: Vec<PeerTalk>,
    /// Its row's chip while it goes back and forth with another (`peer_talk`).
    pub chatter: Option<Chatter>,
    /// Codealong runs it on a Mac that holds a switch of model or effort made while its turn runs
    /// or waits on you until the turn ends (0.32 and later; send.rs `switch_model`). A Mac before
    /// refuses one mid-turn, so the phone waits for the turn to end there, as it did.
    pub queues_switches: bool,
    /// Codealong runs it on a Mac that picks it up again to switch its model or effort while it
    /// isn't running (0.33 and later; send.rs `switch`, acp.rs `ready_options`), so its model
    /// shows beside the box and switches there, as the Mac's reply box has it. A Mac before
    /// refuses one, saying to pick them as it resumes, so the phone offers none there, as before.
    pub switches_stopped: bool,
    /// Its last turn ended on its account's usage limit and nothing has been said since: what that
    /// comes to, and Carry on once it has lifted (`limit_note`).
    pub limit: Option<LimitNote>,
    /// Its last turn ended on an error from its API, a lost connection included, and nothing has
    /// gone on since: what that comes to, and Try again (`api_error_note`).
    pub api_error: Option<ApiErrorNote>,
    /// Its last turn ended because its account's sign-in was turned down (expired, revoked or
    /// signed out) and nothing has been said since: what that comes to, in its harness's words,
    /// and who carries it on (`signed_out_words`). None from Macs before 2026-11-17, which show
    /// such a turn as finished.
    pub signed_out: Option<String>,
    /// Its account, to sign in on its Mac from here beside that (`signin`), where its Mac can
    /// sign that account in for the phone now: whether or not it reads signed in again, as the
    /// Mac's Sign in stays beside the note (menus.ts `endedSignedOut`), since the note stays
    /// until something's sent.
    pub sign_in: Option<MacAccount>,
    /// Quiet, from its Mac: a turn it ends doesn't wait on you, and it comes to you only when it
    /// needs you (its Mac has already left its turns out of Your turn). Of a bot's session now, the
    /// bot is: the session is quiet besides after a turn that said nothing to you (lanes.ts
    /// `madeQuiet`).
    pub quiet: bool,
    /// The session itself is quiet, whosever it is: what Quiet is of a bot's too, where its Mac is from
    /// before a bot could be (`DeviceRow::takes_loud`).
    pub quieted: bool,
    /// A helper or a headless run that doesn't need you: started by another session's agent to
    /// help it, an automatic review of a PR, or a `claude -p` or `codex exec` run a script or an
    /// agent reads itself. It stays out of the queue, as it stays off the Mac's bar
    /// (`Session::unattended`), and is found by searching. A headless run whose
    /// session isn't on a linked Mac's board isn't: it's listed as a session of its own, as the
    /// Mac's Sessions view lists it.
    pub unattended: bool,
    /// The session it helps on its Mac. A fork or an ordinary session another agent started
    /// can have the same origin without being a helper.
    pub helper_of: Option<String>,
    /// Only on the Sessions list, in display order. Search and the queue use individual rows.
    pub helpers: Vec<HelperLine>,
    /// A run of its harness that nobody is at (`claude -p`, `codex exec`): the Mac counts it on the
    /// row of the session that ran it (its `origin`) rather than listing it.
    pub headless: bool,
    /// The headless runs this session's commands started that are on its Mac's board, as the
    /// Mac's row has them on a chip (`RunsChip`): "2 runs, 1 at work". None while none of them is
    /// at work or waits on you, as the Mac's row leaves them out then (rowSignal.ts
    /// `hasActiveRuns`).
    pub runs: Option<String>,
    /// Replies another session suggested for it, to send with a tap, until something is sent to
    /// it or a turn of its starts.
    pub suggestions: Option<SuggestedReplies>,
    /// The emoji or small picture beside its title, as its Mac gave it. None until its Mac has
    /// given it one, and from Macs that don't give them.
    pub emblem: Option<Emblem>,
    /// The id its harness gives it (Claude Code's session id, Codex's thread id), which its menu's
    /// Copy session ID copies, as the Mac's does. Its resume command, which the Mac's menu copies
    /// too, isn't sent to other devices: it works only on its Mac (peerfeed.rs `shareable`).
    pub id: String,
    /// It's archived on its Mac: only a search that asks for archived sessions lists it, and only
    /// a page opened from there shows it (`Core::sessions`).
    pub archived: bool,
    /// Done rather than Archived (`done_stage`): marked done, with what was made for it still kept,
    /// so it can come back whole (the Mac's lanes.ts `isDone`, board/done.rs `is_done`). A search
    /// finds it with archived sessions left out, as the Mac's Sessions view lists it under Done &
    /// Archived shut, and its mark is a check (`Mark::Done`).
    pub done: bool,
    /// How long what was made for a Done one is kept, for the chip beside it (LaneRow.tsx
    /// `DoneChip`). None for one Archived, and from a Mac before 0.54, which keeps no such record.
    pub kept: Option<DoneKeptChip>,
    /// That it's marked done by its Mac once its turn finishes (Done after turn), or why one that
    /// was to be stayed open (`done_after::note`). None from Macs before 0.57.
    pub done_after: Option<done_after::DoneAfterNote>,
    /// Its menu offers Done after this turn, or calling it off while it's armed
    /// (`done_after::offered`).
    pub arms_done: bool,
    /// Send can mark it done after the turn it starts (`done_after::sends_done`), and `/done` in
    /// its box is that.
    pub sends_done: bool,
    /// What has it ahead of the rest of what waits on you, the one the queues go by
    /// (`raised_order`): moved to the top, here or from a Mac, by you or by an agent; having paged
    /// you; on urgent work; or Loud. None from Macs before 2026-10-29.
    pub raised: Option<Raised>,
    /// Everything it's ahead for, a chip for each (`ahead`).
    pub ahead: Vec<Raised>,
    /// It's out of its place for a turn, moved to the top or having paged you, which Back in line
    /// undoes (raised.ts `outOfLine`). Urgent work is where it belongs, and so is a Loud session.
    pub out_of_line: bool,
    /// It paged you while its turn goes on (`Session::paged_midturn`): it's with what needs you, since
    /// when it paged you, though its status is working and it can be steered or stopped as any.
    pub paged_midturn: bool,
    /// A bot's session whose question to you is open while its turn goes on (`Session::midturn_wait`,
    /// Macs from 0.66): it's with what needs you too, since the latest was asked, in the order any
    /// question is, and can be snoozed as one.
    pub asked_midturn: bool,
    /// It can be called, as far as it goes: it isn't archived, or it is and its Mac takes it out of the
    /// archive for that (`talks`).
    pub calls: bool,
    /// The same, for it to listen, which one that waits on an answer from you doesn't begin to.
    pub listens: bool,
    /// Its work is urgent, which you can clear from here (`Core::clear_urgent`): not a helper's, which
    /// goes by the session it works for, nor an archived one's. Saying so is its agent's.
    pub clears_urgent: bool,
    /// You made it Loud, or its bot (`Session::is_loud`): it goes ahead each time it waits on you, and
    /// keeps the lock screen's line there while it works (glance.rs).
    pub loud: bool,
    /// It can be made Loud, or be so no longer, on a Mac that knows of it (`DeviceRow::takes_loud`):
    /// not a helper, an archived one or one a bot had before (lanes.ts `canBeLoud`).
    pub can_be_loud: bool,
    /// It works for another session rather than you (`Session::helps_an_agent`): not a helper you made
    /// your own, whose `helper_of` still says where it came from.
    pub helps_an_agent: bool,
    /// The labels you put on it, in the order they were put on, as its Mac has them
    /// (`Session::labels`). Unlike `agent_seen` or a Mac's read of a turn, they stay until you take
    /// them off. None from Macs before 2026-11-09.
    pub labels: Vec<SessionLabel>,
    /// What's said of a turn its own agent marked seen, which needs nothing from you and so is
    /// idle rather than Your turn (`Session::agent_seen`, LaneRow.tsx `AgentSeenChip`). None from
    /// Macs before 2026-10-30, which show such a turn as Your turn.
    pub agent_seen: Option<String>,
    /// The side conversation that answered last since you saw it, which its page brings up as you
    /// come to it. None from Macs before 2026-10-30.
    pub side_answer: Option<SideAnswer>,
    /// What it waits on while it works only in that it waits on a command, said at the end of its
    /// conversation where a turn's progress would be (`waits_on`).
    pub waits_on: Option<WaitsOn>,
    /// Its turn goes on, which a line at the end of its conversation says for as long, with what
    /// it's running (Working.tsx `SessionActivity`). Not while it waits on you, looks stuck, or
    /// says what it waits on instead (`waits_on`); nor while its Mac is away, which can't say.
    pub works_on: bool,
    /// Set aside until its side conversation answers (`Session::aside`, lanes.ts `setAside`): it
    /// still needs you, but is listed with what's working, out of what waits on you, until the
    /// side conversation is done. False from Macs before 2026-11-10, which show it as needing you.
    pub aside: bool,
    /// Its turn just ended on a reply its Mac waits a moment for Jev to read (`Session::reading`,
    /// lanes.ts `readingReply`): Your turn still, but listed with what's working, out of what
    /// waits on you, so it goes straight to where the read puts it rather than to Your turn and
    /// then Needs you. A few seconds at most. False from Macs before 2026-12-04.
    pub reading: bool,
    /// That its work is done with nothing left for you, and why, while its turn is over
    /// (`Session::finished`, insights.ts `finishedLabel`). None from Macs before 2026-11-10.
    pub finished: Option<FinishedWords>,
    /// Your turn only to be read: a finished turn you haven't seen (`Session::waits_finished`).
    /// It comes after the turns that want something of you, in Your turn and in the queue.
    pub waits_finished: bool,
    /// Hearing a meeting now, on its Mac (`Session::listening`). False from Macs before 2026-11-10.
    pub listening: bool,
    /// It waits on you at a prompt, where what's typed would answer it: a call to allow, a
    /// question through its harness, a held message (`Session::waits_at_a_prompt`). Not one whose
    /// reply only asks you something, nor a stuck one, nor one `schedule_asks` says.
    pub at_a_prompt: bool,
    /// All it waits on you for is a schedule's shell commands to allow (`Pending::schedule`), its turn
    /// being over: what you write goes to it as any message does. False from Macs before 0.70.
    pub schedule_asks: bool,
    /// What its status mark draws (`mark_of`), as the Mac's SessionGlyph does.
    pub mark: Mark,
    /// A snooze to offer it, until the usage limit that stopped it lifts (or until its account has
    /// room again, where its Mac can tell), else the time its last reply says the work goes on
    /// (`suggested_snooze`). A reply's is none from Macs before 2026-11-11.
    pub suggested_snooze: Option<SuggestedSnooze>,
    /// The commands its agent left running in the background, as its harness lists them, which
    /// the Mac's session header counts on a chip and lists under it (`background_commands`). None
    /// when there are none, and from Macs before 2026-11-12.
    pub background: Option<BackgroundCommands>,
    /// A command it runs waits at a question in a terminal of Codealong's on its Mac (`Need::Input`),
    /// which is answered there: what it asks, and that what's sent here goes to the session
    /// (`input_note`). None from Macs before 2026-11-12.
    pub input_asked: Option<String>,
    /// A helper its agent started waits in its terminal on its Mac, on a screen of its own, before
    /// it starts (`Need::Start`), which is answered there: what that shows, and that what's sent
    /// here goes to the session (`start_note`). None from Macs before 2026-11-16.
    pub helper_waits: Option<String>,
    /// It waits on you for something that isn't at a prompt nor what its reply asks: a command in its
    /// terminal, a helper before it starts, or a turn gone quiet (`Need::Input`, `Start`, `Stuck`).
    /// Answering a prompt or its bot leaves that as it is.
    pub waits_elsewhere: bool,
    /// The orchestrator whose session it is (`Session::orchestrator`): it keeps watch over a
    /// project's sessions, or every project's without one of its own, for you, and leads the
    /// lists of what it keeps watch over rather than going among them (lists.rs
    /// `orchestrator_sessions`). None for every other session, and from Macs before 2026-11-16.
    pub orchestrator: Option<OrchestratorOf>,
    /// It can be snoozed (menus.ts `snooze`): not one archived, nor one an orchestrator keeps going
    /// itself, and a bot's that keeps watch over a project only on a Mac that keeps its snooze from one
    /// session of it to the next (`BOT_SNOOZE_SINCE`).
    pub snoozes: bool,
    /// An orchestrator keeps it going itself (orchestrators.ts `keptByOrchestrator`): one from
    /// before orchestrators woke a bot, on a Mac before 2026-12-04, which isn't archived, as its
    /// next look would only start another. An orchestrator's bot's session is archived as any
    /// bot's is.
    pub kept_by_orchestrator: bool,
    /// The bot whose session it is, now or before (`Session::bot`): an agent its Mac keeps going
    /// under a name of its own, one session at a time, whose session now leads the lists with the
    /// orchestrators' (lists.rs `orchestrator_sessions`), as the Mac's Sessions has it under Bots.
    /// None for every other session, and from Macs before 0.41.
    pub bot: Option<BotOf>,
    /// The bot that started it, where it's a full session of yours a bot started, listed on its own
    /// as any of yours is (bots.rs `started_by`): its row says so on a chip, and its page's menu
    /// opens the bot. None from Macs that share no bots.
    pub started_by: Option<bots::StartedBy>,
    /// Changes whenever what Codealong holds for it while it waits on you does
    /// (`Session::held_stamp`), so its page reads what it waits on again (`Pending::held`).
    pub held_stamp: Option<String>,
    /// The browser tabs it works in or opened, through Claude in Chrome (`Session::browser_tabs`),
    /// as the Mac's header has them on chips. None from Macs before 0.41.
    pub browser_tabs: Vec<BrowserTab>,
}

/// The bot a session is a session of (`SessionRow::bot`). Waking it, pausing it, starting it
/// afresh and what it's told to do are its Mac's.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotOf {
    /// Its id on the session's Mac, which its card goes by (`bots::BotCard::id`).
    pub id: String,
    /// What it's named by, as a command takes it: `bot:security`.
    pub handle: String,
    pub name: String,
    /// It's the session the bot keeps going now; an earlier one was taken over from.
    pub current: bool,
    /// Which of its sessions this is, as the Mac's header says it beside its name (BotFace.tsx
    /// `BotLine`): "session 3", or "session 2, taken over from" for an earlier one.
    pub session: String,
    /// It asks before it changes anything, whatever mode its session is in (`SessionBot::asks_first`).
    pub asks_first: bool,
    /// What its being paused means, for the Paused chip on the row of its session now (LaneRow.tsx
    /// `PausedChip`); none while it isn't, and on an earlier session of its.
    pub paused: Option<String>,
}

impl BotOf {
    /// The bot `b`, on a Mac of build `app`, which says what pausing it does there.
    fn on(b: &codealong_peer::model::SessionBot, app: &str) -> BotOf {
        BotOf { paused: (b.current && b.paused).then(|| bots::paused_means(app).to_string()), ..BotOf::from(b) }
    }
}

impl From<&codealong_peer::model::SessionBot> for BotOf {
    fn from(b: &codealong_peer::model::SessionBot) -> Self {
        let session = if b.current { format!("session {}", b.n) } else { format!("session {}, taken over from", b.n) };
        BotOf { id: b.id.clone(), handle: format!("bot:{}", b.slug), name: b.name.clone(), current: b.current, session, asks_first: b.asks_first, paused: None }
    }
}

/// A browser tab a session works in or opened (`SessionRow::browser_tabs`), as the Mac's chip
/// shows it on another device than the session's (BrowserTabBits.tsx): it opens here, unless its
/// page is on the session's Mac itself.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BrowserTab {
    /// Its page's title, else its address (`tabLabel`).
    pub label: String,
    pub url: String,
    /// A web page that isn't on the session's Mac (`localhost`, `127.…`), so it opens here; the
    /// Mac's chip on another device leaves one that is to read.
    pub opens: bool,
    /// Where and when, as the chip's tooltip says it (`tabWords`), with a live time
    /// (`{ago:<ms>}`): "Last reported open in Chrome (Work) · {ago:…}", "Closed · Chrome", "Local to
    /// its Mac · Chrome".
    pub says: String,
}

impl From<&codealong_peer::model::BrowserTab> for BrowserTab {
    fn from(t: &codealong_peer::model::BrowserTab) -> Self {
        let url = t.url.trim().to_string();
        let title = t.title.trim();
        let label = if !title.is_empty() && title != "New Tab" {
            title.to_string()
        } else {
            let bare = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
            let bare = bare.strip_prefix("www.").unwrap_or(bare).trim_end_matches('/');
            [bare, title].into_iter().find(|s| !s.is_empty()).unwrap_or("Browser tab").to_string()
        };
        let web = url.starts_with("https://") || url.starts_with("http://");
        let local = loopback(&url);
        let browser = match t.browser {
            codealong_peer::model::TabBrowser::Chrome => "Chrome",
        };
        let place = t.profile.as_deref().filter(|p| !p.trim().is_empty()).map_or(browser.to_string(), |p| format!("{browser} ({p})"));
        let state = if local { format!("Local to its Mac · {place}") } else if t.open { format!("Last reported open in {place}") } else { format!("Closed · {place}") };
        let says = if t.at > 0 { format!("{state} · {{ago:{}}}", t.at) } else { state };
        BrowserTab { label, opens: web && !local, url, says }
    }
}

/// A page on the session's Mac itself, which another device can't open (BrowserTabBits.tsx
/// `isLoopbackUrl`): `localhost` and under it, `127.…`, `[::1]`, `0.0.0.0`.
fn loopback(url: &str) -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let Some((_, rest)) = url.split_once("://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    // An address is read as one, so any way of writing it (`[0:0:0:0:0:0:0:1]`, an IPv4 one
    // mapped into IPv6) is the address the Mac's URL parser would make of it.
    let local4 = |ip: Ipv4Addr| ip.is_loopback() || ip.is_unspecified();
    if let Some(v6) = authority.strip_prefix('[') {
        let ip = v6.split_once(']').map_or(v6, |(h, _)| h);
        return ip.parse::<Ipv6Addr>().is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified() || ip.to_ipv4_mapped().is_some_and(local4));
    }
    let host = authority.split(':').next().unwrap_or("").trim_end_matches('.').to_lowercase();
    host == "localhost" || host.ends_with(".localhost") || web_ipv4(&host).is_some_and(local4)
}

/// A host as a web browser reads an IPv4 address in it (the URL standard's IPv4 parser): one to
/// four numbers, each decimal, `0x` hex or `0` octal, the last filling the bytes left, so `127.1`
/// and `2130706433` are 127.0.0.1. None for a name, `127.northwind.dev` among them.
fn web_ipv4(host: &str) -> Option<std::net::Ipv4Addr> {
    let number = |part: &str| {
        let (digits, radix) = match part.strip_prefix("0x") {
            Some(hex) => (hex, 16),
            None if part.len() > 1 && part.starts_with('0') => (&part[1..], 8),
            None => (part, 10),
        };
        if digits.is_empty() {
            return (radix == 16).then_some(0);
        }
        digits.chars().all(|c| c.is_digit(radix)).then(|| u64::from_str_radix(digits, radix).ok()).flatten()
    };
    let parts = host.split('.').map(number).collect::<Option<Vec<u64>>>()?;
    let (&last, first) = parts.split_last()?;
    if parts.len() > 4 || first.iter().any(|&n| n > 255) || last >= 1u64 << (8 * (5 - parts.len())) {
        return None;
    }
    let ip = first.iter().enumerate().fold(last, |ip, (i, &n)| ip | n << (8 * (3 - i)));
    Some(std::net::Ipv4Addr::from(ip as u32))
}

/// An orchestrator a session is the session of: a schedule on its Mac that keeps one session
/// going, which runs when something it keeps watch over needs a look (the main repo's
/// schedules/orchestrate.rs). Looking now, starting it afresh and turning it off are its Mac's.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct OrchestratorOf {
    /// The project it keeps watch over, as the list lines projects up across Macs (`Projects`,
    /// so a project its Mac names otherwise than another is the one its pill says); none for All
    /// projects: every project without an orchestrator of its own, and the sessions in none.
    pub project: Option<String>,
    /// What it keeps watch over, said where a session's worktree would be, since it keeps watch
    /// from a chat of its own: "Keeps watch over Northwind", "Keeps watch over All projects", or
    /// that it's paused.
    pub words: String,
    /// What its session's page says under its title, as the Mac's header says it over its title
    /// (SessionHeader.tsx `OrchestratorOf`): when it last looked (its latest run that went to its
    /// session), as a live time (`{ago:<ms>}`), or that it's off, then "Orchestrator for
    /// Northwind". The time leads, since the phone's line is short and the title most often names
    /// what it keeps watch over already; before its first look, and from Macs before 2026-11-17,
    /// which don't say when it looked, it has no time.
    pub header: String,
}

/// All projects, as the Mac's project switcher and its orchestrators say it (orchestrate.rs `ALL`).
pub(crate) const ALL_PROJECTS: &str = "All projects";

/// An orchestrator as the list shows it, `here` naming its Mac's project as the list does
/// (`Projects::orchestrated`).
pub(crate) fn orchestrator_of(o: &codealong_peer::model::Orchestrator, here: impl Fn(&str) -> String) -> OrchestratorOf {
    let project = o.project.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(here);
    let over = project.clone().unwrap_or_else(|| ALL_PROJECTS.to_string());
    let words = if o.paused { format!("Paused: keeps watch over nothing in {over}") } else { format!("Keeps watch over {over}") };
    let when = if o.paused { Some("Off".to_string()) } else { o.looked_at.map(|t| format!("Looked {{ago:{t}}}")) };
    let header = match when {
        Some(when) => format!("{when} \u{b7} Orchestrator for {over}"),
        None => format!("Orchestrator for {over}"),
    };
    OrchestratorOf { project, words, header }
}

/// What a session's agent left running in the background (`Session::tasks`), as the Mac's session
/// header shows it (BackgroundBits.tsx): a chip that counts them and the list it opens, its
/// harness's own list, as Claude Code's /tasks and Codex's /ps show it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BackgroundCommands {
    /// How many run, else how many ended a little while ago, as the Mac's chip says it
    /// (background.ts `taskChipWords`), in words that stand without its header around them.
    pub words: String,
    /// One or more still runs: the Mac's chip is green then.
    pub running: bool,
    /// The ones still running, then the ones that ended in the last ten minutes, oldest first in
    /// each, as its Mac sends them.
    pub commands: Vec<BackgroundCommand>,
}

/// A command a session's agent left running in the background: a Claude Code shell or Monitor, or
/// a Codex background terminal (BackgroundBits.tsx `TaskRow`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BackgroundCommand {
    /// Its harness's id for it, which `Conversation::task_output` and `task_stop` take.
    pub id: String,
    /// What it's called on the list: the command, else what the agent said it's for (background.ts
    /// `taskName`).
    pub name: String,
    /// The command as its Mac sent it, to copy; none where its harness didn't record it.
    pub written: Option<String>,
    /// Where it stands, with a live time (background.ts `taskState`): `Running · {for:<ms>}`,
    /// `Done · {ago:<ms>}`, `Failed · exit 1 · {ago:<ms>}`, `Ran out of time · {ago:<ms>}`.
    pub state: String,
    /// It still runs, so it can be stopped, and what it prints is read again while it's shown.
    pub running: bool,
    /// A Claude Code Monitor: every line it prints goes to the agent.
    pub monitor: bool,
    /// What's said under it: that it's a Monitor, and what the agent said it's for.
    pub about: Option<String>,
}

/// What a session left running in the background (`BackgroundCommands`), from its Mac's
/// `Session::tasks`.
fn background_commands(s: &Session) -> Option<BackgroundCommands> {
    if s.tasks.is_empty() {
        return None;
    }
    let running = s.tasks.iter().filter(|t| t.ended_at.is_none()).count();
    let count = |n: usize, what: &str| format!("{n} {} {what} in the background", if n == 1 { "command" } else { "commands" });
    let words = if running > 0 { count(running, "running") } else { count(s.tasks.len(), "ended") };
    let commands = s
        .tasks
        .iter()
        .map(|t| {
            let command = t.command.trim();
            let about = t.about.trim();
            let name = if !command.is_empty() {
                command.split_whitespace().collect::<Vec<_>>().join(" ")
            } else if !about.is_empty() {
                about.to_string()
            } else {
                "A command its harness didn\u{2019}t record".to_string()
            };
            let said = [if t.monitor { "Monitor: each line it prints goes to the agent" } else { "" }, about].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" \u{b7} ");
            BackgroundCommand {
                id: t.id.clone(),
                name,
                written: Some(command.to_string()).filter(|c| !c.is_empty()),
                state: task_state(t),
                running: t.ended_at.is_none(),
                monitor: t.monitor,
                about: Some(said).filter(|w| !w.is_empty()),
            }
        })
        .collect();
    Some(BackgroundCommands { words, running: running > 0, commands })
}

/// Where a command left running in the background stands (background.ts `taskState`), with its
/// time as a live one: `Running · 12m`, `Done · 3m ago`, `Failed · exit 1 · just now`.
fn task_state(t: &BackgroundTask) -> String {
    let Some(ended) = t.ended_at else {
        return format!("Running \u{b7} {{for:{}}}", t.started_at);
    };
    let when = format!("{{ago:{ended}}}");
    match t.status.as_deref() {
        Some("killed") => format!("Stopped \u{b7} {when}"),
        Some("stopped") => format!("Stopped as its session ended \u{b7} {when}"),
        // A Claude Code Monitor whose time ran out, which its harness says in words, not a status.
        Some("expired") => format!("Ran out of time \u{b7} {when}"),
        Some("failed") => match t.exit_code {
            Some(code) => format!("Failed \u{b7} exit {code} \u{b7} {when}"),
            None => format!("Failed \u{b7} {when}"),
        },
        _ => match t.exit_code {
            Some(code) if code != 0 => format!("Ended \u{b7} exit {code} \u{b7} {when}"),
            _ => format!("Done \u{b7} {when}"),
        },
    }
}

/// That a command a session runs waits at a question in a terminal of Codealong's on its Mac
/// (`Need::Input`), as the Mac flags it Needs input and opens its drawer on that terminal: what it
/// asks, as the Mac's excerpt has it after `TERMINAL_ASKS`, and that it's answered there. The
/// phone has no way to type into that terminal, and what's sent from its box goes to the session,
/// as the Mac's box's does.
fn input_note(s: &Session) -> Option<String> {
    if s.need() != Some(Need::Input) {
        return None;
    }
    let asks = s.excerpt.as_deref().and_then(|e| e.strip_prefix(TERMINAL_ASKS)).map(str::trim).filter(|a| !a.is_empty());
    let what = asks.map(|a| format!(": {a}.")).unwrap_or_else(|| ".".into());
    Some(format!("A command it runs waits for you to type something in its terminal on its Mac{what} Answer it there: what you send here goes to the session, not the command."))
}

/// Whether a session waits on you for something that isn't at a prompt nor what its reply asks
/// (`SessionRow::waits_elsewhere`).
fn waits_elsewhere(s: &Session) -> bool {
    matches!(s.need(), Some(Need::Input | Need::Start | Need::Stuck))
}

/// That a helper a session's agent started waits in its terminal on its Mac before it starts, on a
/// screen of its own (Codex's review of a repo's hooks), so the session needs you for it
/// (`Need::Start`), as the Mac labels it Helper waits: what its terminal shows, as the Mac's
/// excerpt has it after `START_WAITS` (its harness, then that, or that it hasn't started in its
/// terminal), and where it's answered. The Mac answers it, shows its tab or stops it from the
/// helper's line under the session's title, which goes to no other device (starting.rs); what's
/// sent from here goes to the session, as from the Mac's box.
fn start_note(s: &Session) -> Option<String> {
    if s.need() != Some(Need::Start) {
        return None;
    }
    let shows = s.excerpt.as_deref().and_then(|e| e.strip_prefix(START_WAITS)).map(str::trim).filter(|a| !a.is_empty());
    let what = match shows {
        Some(a) if a.ends_with(['.', '?', '!']) => format!(" {a}"),
        Some(a) => format!(" {a}."),
        None => String::new(),
    };
    Some(format!("A helper it started waits in its terminal on its Mac before it starts.{what} Answer it there, from the helper's line under this session's title: what you send here goes to the session."))
}

/// A snooze offered for a session stopped at its usage limit, until the limit lifts or until its
/// account has room again, or one whose last reply says its work goes on at a later time, with
/// nothing for you or it to do before then (snooze.ts `suggestedSnooze`): first in its Snooze
/// menu, and for a reply on a line above its box, for a limit as a button beside what the page
/// says of it. Only offered: nothing snoozes by itself.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SuggestedSnooze {
    /// When the snooze runs to: when the limit lifts; the latest a snooze until room runs to (the
    /// lift, else a month after the refusal); or when the work goes on, 9 that morning where Jev
    /// read a day, any time an agent that tagged it said.
    pub until: i64,
    /// It's offered only before this, a little ahead of `until`: a snooze any shorter isn't worth
    /// it.
    pub offered_till: i64,
    /// Why then.
    pub why: SnoozeWhy,
    /// What ends its line in a Snooze menu, after the time (snooze.ts `suggestedWhy`): who read
    /// the reply that way, "as Jev read its reply" or "as Orchestrator read its reply", or "when
    /// its limit lifts".
    pub because: String,
    /// Who read the reply that way: "Jev’s read", or "Tagged by" the agent's session, with what it
    /// noted (insights.ts `readBy`). None for a limit, which its harness said.
    pub by: Option<String>,
    /// Its line in a Snooze menu, the time as `{at:<ms>}` (snooze.ts `suggestedLabel`): "Until
    /// {at:…}, when its limit lifts", "Until {at:…}, as Jev read its reply", or "Until it has
    /// room", which says no time.
    pub label: String,
    /// For a limit's, the button beside what the page says of the limit (SessionHeader.tsx):
    /// "Snooze until it lifts" or "Snooze until it has room". None for a reply's.
    pub button: Option<String>,
    /// What that button does, the time as `{at:<ms>}` (snooze.ts `limitSnoozeTitle`): until the
    /// limit lifts, or until its account has room again, what brings that, and the latest. None
    /// for a reply's.
    pub does: Option<String>,
}

/// Why a snooze is offered until a time (snooze.ts `SuggestedSnooze.why`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeWhy {
    /// Its last reply says the work goes on then.
    Reply,
    /// The usage limit that stopped its turn lifts then: nothing goes on before it, and its Mac
    /// may tell it to carry on a few minutes after.
    Limit,
    /// Its account has room again, which can be before the limit lifts: its extra usage was
    /// refused too (out of credits, which buying more ends), or the limit doesn't say when it
    /// lifts. Its Mac wakes it once it sees room (board::room_back), `until` the latest.
    Room,
}

/// A suggested snooze less than this far off isn't worth one (snooze.ts `WORTH`).
pub(crate) const SNOOZE_WORTH_MS: i64 = 5 * 60 * 1000;

/// The longest a snooze until room runs, from the refusal, where the limit doesn't say when it
/// lifts (snooze.ts `ROOM_LONGEST`): as long as its Mac counts a refusal as word that the account
/// is out, which a monthly spend limit's month is inside.
pub(crate) const ROOM_LONGEST_MS: i64 = 31 * 24 * 60 * 60 * 1000;

/// The snooze to offer a session (`SuggestedSnooze`), while it's worth one, and for none that's
/// snoozed already or archived (snooze.ts `suggestedSnooze`): while it isn't working, until the
/// usage limit that stopped its turn lifts, where its harness said when; where its Mac snoozes
/// until room (`room`, 0.34 and later), until its account has room again where that can come
/// sooner than anyone said (out of credits, or no time said); else until its read's
/// `waits_until`. A Mac before 0.34 snoozes "until room" until the latest, a month for a limit
/// that says no time, so it's offered only the lift, as before.
fn suggested_snooze(s: &Session, working: bool, snoozed: bool, now: i64, room: bool) -> Option<SuggestedSnooze> {
    // An orchestrator's session from before bots isn't snoozed. A bot's that keeps watch over a project
    // is, but on an older Mac, which its caller leaves out (`snoozes`).
    if snoozed || s.archived || (s.orchestrator.is_some() && s.bot.is_none()) {
        return None;
    }
    if let Some(limit) = s.limit.as_ref().filter(|_| !working) {
        let latest = if room { Some(limit.resets_at.unwrap_or(limit.at + ROOM_LONGEST_MS)) } else { limit.resets_at };
        if let Some(until) = latest.filter(|t| t - SNOOZE_WORTH_MS > now) {
            return Some(limit_snooze(limit, until, room && (limit.spend_capped || limit.resets_at.is_none())));
        }
    }
    // A bot's reply is a turn of its conversation, which goes on as it's woken: a day it names is
    // when something it watches is due, not when it next has something for you (snooze.ts
    // `suggestedSnooze`, since 0.45).
    if s.bot.is_some() {
        return None;
    }
    let insight = s.insight.as_ref()?;
    let until = put_off_to(insight)?;
    let offered_till = until - SNOOZE_WORTH_MS;
    if offered_till <= now {
        return None;
    }
    // Who read it so (insights.ts `readerOf`, `readBy`): Jev's day under an agent's tag that read
    // something else is Jev's, said without the agent's note (`waits_by_jev`).
    let tag = insight.by.as_ref().filter(|_| !insight.waits_by_jev);
    let reader = match tag {
        None => "Jev",
        Some(_) => insight.by_title.as_deref().filter(|t| !t.is_empty()).unwrap_or("an agent"),
    };
    let read = if tag.is_some() { format!("Tagged by {reader}") } else { "Jev\u{2019}s read".to_string() };
    let note = insight.note.as_deref().filter(|n| tag.is_some() && !n.is_empty()).map(|n| format!(": {n}")).unwrap_or_default();
    let because = format!("as {reader} read its reply");
    Some(SuggestedSnooze { until, offered_till, why: SnoozeWhy::Reply, label: format!("Until {{at:{until}}}, {because}"), because, by: Some(format!("{read}{note}")), button: None, does: None })
}

/// The snooze offered for a session its usage limit stopped, until `until`: until the limit lifts,
/// or with `for_room` until its account has room again, `until` the latest, with what the page's
/// button says and does (snooze.ts `suggestedLabel`, `limitSnoozeTitle`; SessionHeader.tsx).
fn limit_snooze(limit: &SessionLimit, until: i64, for_room: bool) -> SuggestedSnooze {
    let offered_till = until - SNOOZE_WORTH_MS;
    let at = format!("{{at:{until}}}");
    if !for_room {
        let because = "when its limit lifts".to_string();
        return SuggestedSnooze {
            until,
            offered_till,
            why: SnoozeWhy::Limit,
            label: format!("Until {at}, {because}"),
            because,
            by: None,
            button: Some("Snooze until it lifts".into()),
            does: Some(format!("It leaves what waits on you until {at}, when the limit lifts")),
        };
    }
    let how = if limit.spend_capped { "credits are bought, its spend limit is raised or a reset is used" } else { "another turn on it goes through or its usage reads room" };
    let latest = if limit.resets_at.is_some() { format!("when the limit lifts, {at},") } else { at };
    SuggestedSnooze {
        until,
        offered_till,
        why: SnoozeWhy::Room,
        label: "Until it has room".into(),
        because: "when its account has room".into(),
        by: None,
        button: Some("Snooze until it has room".into()),
        does: Some(format!("It leaves what waits on you until its account has room again: once {how}, and {latest} at the latest")),
    }
}

/// How sure a read has to be that a reply asks you something for it to wait on you now (the Mac's
/// board.rs `ASKS_YOU`).
const ASKS_YOU: f64 = 0.7;

/// The time a read puts its reply's work off to, unless it reads the reply as asking you
/// something: that waits on you now, whatever day it names, so no snooze is offered beside its
/// question (insights.rs `put_off_to`). A Mac since 2026-11-18 holds its reads to it; one before
/// may send both, as the Mac's windows hold another device's reads to it (peerfeed.rs
/// `for_windows`).
fn put_off_to(i: &codealong_peer::model::SessionInsight) -> Option<i64> {
    i.waits_until.filter(|_| i.asks_you.is_none_or(|p| p < ASKS_YOU))
}

/// What a session's status mark draws, as the Mac's SessionGlyph (ui/primitives.tsx) does,
/// wherever the session shows: its status, a clock while it waits on what its turn left running
/// or on its side conversation, a recording light while it hears a meeting, and a box once it's
/// archived.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Needs,
    Error,
    Working,
    /// Working only in that it waits: on a command or agents its turn left running, set aside on
    /// its side conversation, or, its turn over, on reporting helpers it started.
    Waiting,
    Unread,
    /// It says it's busy, but nothing has happened for a long while.
    Stuck,
    /// Hearing a meeting (listening.ts `hearingShows`): not while it needs you or failed.
    Hearing,
    /// Archived, and not at work, waiting on you or failing (lanes.ts `archivedShows`).
    Archived,
    /// Archived as `Archived` is, and Done rather than Archived (`SessionRow::done`): a check where
    /// the box would be, as the Mac's rows in Done & Archived have it.
    Done,
    /// Idle, stopped, or snoozed apart: no mark.
    Quiet,
}

/// What a session's status mark draws (`Mark`). A snoozed one waits apart, unmarked, as on the
/// Mac's list, and one set aside, or waiting on its reporting helpers (`helpers_waited_on`), is
/// drawn as it's listed: waiting, with what's working; so is one that paged you, or a bot's that asked
/// you something, while its turn goes on, which needs you. One whose reply its Mac waits to have read
/// (`reading`) is drawn working, as it's listed (glyphs.tsx).
fn mark_of(s: &Session, status: Status, snoozed: bool, aside: bool, reading: bool, done: bool) -> Mark {
    let helpers = helpers_waited_on(s).is_some();
    let hears = s.listening && !matches!(status, Status::Needs | Status::Error);
    let archived = s.archived && matches!(status, Status::Idle | Status::Stopped | Status::Unread);
    match status {
        _ if hears => Mark::Hearing,
        _ if archived && done => Mark::Done,
        _ if archived => Mark::Archived,
        _ if snoozed => Mark::Quiet,
        _ if s.stalled_since.is_some() => Mark::Stuck,
        _ if s.midturn_wait().is_some() => Mark::Needs,
        _ if aside || helpers || s.waits_in_background() => Mark::Waiting,
        _ if reading => Mark::Working,
        Status::Needs => Mark::Needs,
        Status::Error => Mark::Error,
        Status::Working => Mark::Working,
        Status::Unread => Mark::Unread,
        Status::Idle | Status::Stopped => Mark::Quiet,
    }
}

/// That a session's work is done and nothing is left for you, as the Mac's chip says it
/// (insights.ts `finishedLabel`): Finished when something besides its last reply says so (a PR
/// of its merged, a todo of its done, its own status line), Looks finished when only the read of
/// that reply does.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct FinishedWords {
    pub sure: bool,
    /// "Finished" or "Looks finished".
    pub label: String,
    /// `label` and what says so, for the note over its box: "Finished: #12 merged, todo done." What
    /// to do about it is the line under the box's to say, or its menu's.
    pub says: String,
}

/// That a session is finished, while its turn is over (insights.ts `finishedLabel`): one sent a
/// prompt is working, and no longer finished.
fn finished_words(s: &Session, status: Status) -> Option<FinishedWords> {
    let f = s.finished.as_ref()?;
    if !matches!(status, Status::Unread | Status::Idle | Status::Stopped) {
        return None;
    }
    let label = if f.sure { "Finished" } else { "Looks finished" };
    let says = if f.why.is_empty() { format!("{label}.") } else { format!("{label}: {}.", f.why.join(", ")) };
    Some(FinishedWords { sure: f.sure, label: label.into(), says })
}

/// A command a working session waits on, as the Mac says it at the end of its conversation in the
/// working line's place (Working.tsx `Waiting`): one in a terminal (`Session::running`, from Macs
/// since 2026-11-04), which you allowed and its agent waits on, or which you ran for it yourself
/// and whose output goes to it when it ends (`RunningIn::yours`, from Macs since 2026-11-11); or one
/// its turn left running in the background (`Session::background`). Or, its own turn over, the
/// reporting helpers it started that are still at work or waiting on you (`waiting_on_helpers`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct WaitsOn {
    /// What it says first: "Running in Ghostty", "Your command in Ghostty", "Waiting on", or
    /// "Waiting on a command in the background" when its Mac couldn't read the command.
    pub lead: String,
    /// The command, on one line, to show; none when its Mac couldn't read it.
    pub command: Option<String>,
    /// The command as its Mac sent it, its lines and spacing as written, to copy: one line of it
    /// would be another command.
    pub written: Option<String>,
    /// What each of the agents its turn left running in the background is for, oldest first,
    /// where it waits on several (`Session::agents`), which the Mac's line counts and its hover
    /// names; "" left out. None for one, which its Mac's line names itself.
    pub agents: Vec<String>,
    /// Where a command you ran for it goes once it ends ("What it prints goes to claude when it
    /// ends"), said after it; none for any other.
    pub then: Option<String>,
    /// Drawn waiting (a clock) rather than running: what its turn left in the background, or the
    /// helpers it waits on. Not a command in a terminal, which its turn waits on.
    pub waiting: bool,
    /// What a time after `lead` counts from, as the Mac's line says how long it has waited on its
    /// helpers: since the earliest of them began. None for the rest, and where its Mac doesn't say.
    pub since: Option<i64>,
}

/// How a session says the reporting helpers it waits on (`Session::waiting_helpers`), as the
/// Mac's headlines.rs `waiting_helpers_words` and lanes.ts `waitingHelpersWords` do: "Waiting on 3
/// helpers · 1 needs you".
fn waiting_helpers_words(w: &codealong_peer::model::WaitingHelpers) -> String {
    let total = w.working + w.waiting;
    let base = if total == 1 { "Waiting on 1 helper".to_string() } else { format!("Waiting on {total} helpers") };
    match (w.waiting, total) {
        (0, _) => base,
        (_, 1) => format!("{base} · needs you"),
        (1, _) => format!("{base} · 1 needs you"),
        (n, _) => format!("{base} · {n} need you"),
    }
}

/// The reporting helpers a session waits on, where it's listed and drawn as waiting on them
/// (`Session::waiting_on_helpers`, lanes.ts `waitingOnHelpers`): idle or stopped only in that its
/// own turn ended while helpers it started with `--report` still work or wait on you, and not
/// snoozed. None from Macs before 0.46, which list it as idle.
fn helpers_waited_on(s: &Session) -> Option<&codealong_peer::model::WaitingHelpers> {
    s.waiting_helpers.as_ref().filter(|_| s.waiting_on_helpers())
}

/// Whether a session is taking a turn, as its Mac's feed says: working on it, not only waiting on
/// what an ended turn left running (`left_running`); stuck in one; or holding one for your answer
/// at a prompt (`scheduled::at_a_prompt`), not one whose ended turn's reply asks you something. A reply
/// kept as it was written goes with the turn (`Conversation::live`).
fn turn_running(s: &Session) -> bool {
    match s.status {
        // What an ended turn left running can sit still too: that's no turn (harness.rs
        // `turn_running`, lanes.ts `stuckMidTurn`).
        _ if s.stalled_since.is_some() => !s.left_running(),
        PeerStatus::Working => !s.left_running(),
        PeerStatus::Needs => scheduled::at_a_prompt(s),
        _ => false,
    }
}

/// What a working session waits on (`WaitsOn`), as the Mac's SessionThread.tsx shows its
/// `Waiting` line: working and not stalled, waiting on a run in your terminal before a command in
/// the background: the agents it left running there, which the Mac's excerpt counts ("Waiting on
/// 3 background agents"), then a command. None while its turn runs. Its turn over, the reporting
/// helpers it waits on, with how long (Working.tsx `SessionActivity`).
fn waits_on(s: &Session) -> Option<WaitsOn> {
    if let Some(w) = helpers_waited_on(s) {
        // In its Mac's words, its detail (headlines.rs), where it sends one.
        let lead = s.detail.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| waiting_helpers_words(w));
        return Some(WaitsOn { lead, command: None, written: None, agents: Vec::new(), then: None, waiting: true, since: Some(w.since).filter(|t| *t > 0) });
    }
    if s.status != PeerStatus::Working || s.stalled_since.is_some() {
        return None;
    }
    let waiting = s.waits_in_background();
    let one_line = |c: &str| Some(c.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|c| !c.is_empty());
    let written = |c: &str| Some(c.trim().to_string()).filter(|c| !c.is_empty());
    if let Some(run) = &s.running {
        let (lead, then) = if run.yours { (format!("Your command in {}", run.terminal), Some(format!("What it prints goes to {} when it ends", s.account))) } else { (format!("Running in {}", run.terminal), None) };
        return Some(WaitsOn { lead, command: one_line(&run.command), written: written(&run.command), agents: Vec::new(), then, waiting, since: None });
    }
    if !s.agents.is_empty() {
        let lead = s.excerpt.clone().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| "Waiting on its background agents".into());
        let agents = if s.agents.len() < 2 { Vec::new() } else { s.agents.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect() };
        return Some(WaitsOn { lead, command: None, written: None, agents, then: None, waiting, since: None });
    }
    let background = s.background.as_deref()?;
    let command = one_line(background);
    let lead = if command.is_some() { "Waiting on" } else { "Waiting on a command in the background" };
    Some(WaitsOn { lead: lead.into(), command, written: written(background), agents: Vec::new(), then: None, waiting, since: None })
}

/// Whether a session's conversation ends on the line that says its turn goes on
/// (`SessionRow::works_on`), its Mac being connected (`online`) or not.
fn works_on(s: &Session, online: bool) -> bool {
    online && s.status == PeerStatus::Working && s.stalled_since.is_none() && waits_on(s).is_none()
}

/// What has a session ahead of the rest of what waits on you, one kind of mark for each.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaisedAs {
    /// Moved to the top, by you or by an agent: used once, until you take the session up.
    Move,
    /// It paged you: used once, as a move is.
    Paged,
    /// Its work is urgent, until that ends.
    Urgent,
    /// You made it Loud, until you say otherwise.
    Loud,
}

impl From<codealong_peer::model::RaisedAs> for RaisedAs {
    fn from(k: codealong_peer::model::RaisedAs) -> RaisedAs {
        match k {
            codealong_peer::model::RaisedAs::Move => RaisedAs::Move,
            codealong_peer::model::RaisedAs::Paged => RaisedAs::Paged,
            codealong_peer::model::RaisedAs::Urgent => RaisedAs::Urgent,
            codealong_peer::model::RaisedAs::Loud => RaisedAs::Loud,
        }
    }
}

/// What has a session ahead of the rest of what waits on you (`Session::raised`, `Session::paged`,
/// `Session::urgent`, `Session::loud`), in the words of the Mac's chips (raised.ts).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Raised {
    /// When it was moved, paged you, was marked urgent or made Loud, by the clock of its Mac.
    pub at: i64,
    pub kind: RaisedAs,
    /// An agent did it, not you: one it moved goes after every one you moved.
    pub agent: bool,
    /// What its chip says: "Top", "Paged you" (or that it tried to), "Urgent" or "Loud".
    pub label: String,
    /// Why, as it was written, when that was said.
    pub note: Option<String>,
    /// Whose word it is where that isn't said elsewhere, how a page went when it may not have rung,
    /// and what ends it.
    pub until: String,
    /// All of it in a sentence or two, as the chip's tooltip on the Mac has it.
    pub says: String,
    /// The agent that moved it, as its page's comment over the box has it. None for one you moved,
    /// and for a page and urgent work, which are the session's own to say.
    pub by: Option<RaisedBy>,
}

/// An agent's word on a session it moved to the top, drawn as a comment of its: who it is.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct RaisedBy {
    /// Its session's title when it moved it, else "An agent".
    pub name: String,
    /// Its bot's face, else its session's emblem, where a Mac lists that session still.
    pub face: Option<Emblem>,
    /// The Mac its session is on, which keeps its picture.
    pub mac: String,
    /// Its session's key here, where a Mac lists it still, which the comment opens. None for one
    /// that moved itself: its page is the one that says so.
    pub session: Option<String>,
}

/// How long a session moved to the top stays there, as the Mac's Top chip says it.
const RAISED_UNTIL: &str = "It\u{2019}s first in every queue until you send it something or see its finished turn.";
/// How long one that paged you does (raised.ts `pagedWords`).
const PAGED_UNTIL: &str = "It\u{2019}s at the top until you send it something or mark it seen.";

/// What Loud does and what ends it (raised.ts `loudWords`).
const LOUD_UNTIL: &str = "Loud: it goes ahead of the rest each time it waits on you, until you turn Loud off in its menu.";

impl Raised {
    /// `from` is the agent's session, where a Mac lists it still (`raiser`), and `key` the raised
    /// session's own on its Mac: one that raised itself has no other session to open.
    fn of(r: &codealong_peer::model::Raised, from: Option<Raiser>, key: &str) -> Raised {
        let title = r.by_title.as_deref().filter(|t| !t.is_empty());
        let why = because(r.note.as_deref());
        let (label, says, until) = match r.kind {
            codealong_peer::model::RaisedAs::Move => {
                let by = if r.agent { format!(" by {}", title.unwrap_or("an agent")) } else { String::new() };
                ("Top", format!("Moved to the top{by}{why}. {RAISED_UNTIL}"), RAISED_UNTIL.to_string())
            }
            codealong_peer::model::RaisedAs::Paged => {
                use codealong_peer::model::PageWent;
                // One that didn't go says it was tried, so a silent phone is no surprise; one on its
                // way counts as gone until its answer says otherwise.
                let (label, how) = match r.went {
                    None | Some(PageWent::Sent) => ("Paged you", ""),
                    Some(PageWent::Held) => ("Tried to page you", "Your phone wasn\u{2019}t rung: another page had gone out in the five minutes before. "),
                    Some(PageWent::Unsure) => ("Tried to page you", "Your phone may not have rung: the paging service didn\u{2019}t confirm it. "),
                };
                let until = format!("{how}{PAGED_UNTIL}");
                (label, format!("{label}{why}. {until}"), until)
            }
            codealong_peer::model::RaisedAs::Urgent => {
                // Whose word it is: yours, its own agent's, or, on a helper, the session it works for,
                // which `by` names and whose work ends it.
                let (short, whole, ends) = if r.by.is_some() {
                    let work = format!("the work it helps with in \u{201c}{}\u{201d}", title.unwrap_or("another session"));
                    (format!(", as is {work}"), format!("So is {work}."), "It goes ahead until that work isn\u{2019}t.")
                } else {
                    let ends = "It goes ahead of the rest each time it waits on you, until its work is finished or you clear Urgent in its menu.";
                    if r.agent { (", its agent says".into(), "Its agent says so.".into(), ends) } else { (", you said".into(), "You said so.".into(), ends) }
                };
                ("Urgent", format!("Urgent{short}{why}. {ends}"), format!("{whole} {ends}"))
            }
            codealong_peer::model::RaisedAs::Loud => {
                let says = match &r.by {
                    Some(_) => format!("Goes ahead with the session it helps, \u{201c}{}\u{201d}, which is Loud.", title.unwrap_or("another session")),
                    None => LOUD_UNTIL.to_string(),
                };
                ("Loud", says, String::new())
            }
        };
        let by = (r.agent && r.kind == codealong_peer::model::RaisedAs::Move).then(|| RaisedBy {
            name: title.unwrap_or("An agent").to_string(),
            face: from.as_ref().and_then(|f| bots::face_of(f.session, f.bots).or_else(|| f.session.emblem.as_ref().map(Emblem::from))),
            mac: from.as_ref().map(|f| f.device.key.clone()).unwrap_or_default(),
            session: from.as_ref().filter(|f| f.session.key != key).map(|f| remote_key(&f.device.short, &f.session.key)),
        });
        let note = r.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
        Raised { at: r.at, kind: r.kind.into(), agent: r.agent, label: label.into(), note, until, says, by }
    }
}

#[cfg(test)]
impl Raised {
    /// One moved to the top, with nothing said of it.
    pub(crate) fn moved(at: i64, agent: bool) -> Raised {
        Raised { at, kind: RaisedAs::Move, agent, label: "Top".into(), note: None, until: String::new(), says: String::new(), by: None }
    }

    pub(crate) fn as_a(self, kind: RaisedAs) -> Raised {
        Raised { kind, ..self }
    }
}

/// What a session is ahead of the rest for, a chip for each, as the Mac's row has them
/// (RaisedChips.tsx `AheadChips`): a move only where the queues go by it, then a page, then urgent
/// work, then Loud.
fn ahead(s: &Session, raised: Option<&Raised>) -> Vec<Raised> {
    let moved = raised.filter(|r| r.kind == RaisedAs::Move).cloned();
    let own = |r: &codealong_peer::model::Raised| Raised::of(r, None, &s.key);
    moved.into_iter().chain(s.paged.as_ref().map(own)).chain(s.urgent.as_ref().map(own)).chain(s.loud.as_ref().map(own)).collect()
}

impl SessionRow {
    /// The status it's listed and counted by (lanes.ts `listedStatus`): one that paged you, or a bot's
    /// that asked you something, while its turn goes on needs you. One held back under Working says so
    /// by its section.
    pub(crate) fn listed_status(&self) -> Status {
        if self.paged_midturn || self.asked_midturn { Status::Needs } else { self.status }
    }
}

/// The session of an agent that moved another to the top, the Mac that lists it, and the bots that
/// Mac shares.
struct Raiser<'a> {
    device: &'a codealong_peer::client::Device,
    bots: &'a [codealong_peer::api::BotCard],
    session: &'a Session,
}

/// The session `key` names, on the raised one's own Mac (`here`, whose sessions `by_key` has) or
/// another: an agent that moves another Mac's session names its own as its Mac knows it, with
/// nothing to say which Mac that is. None where two Macs list one by that key, as they do once
/// one's history was copied to the other: either could be the agent's.
fn raiser<'a>(feeds: &'a Feeds<'a>, here: &'a Feed<'a>, by_key: &std::collections::HashMap<&str, &'a Session>, key: &str) -> Option<Raiser<'a>> {
    let of = |(device, replica): &'a Feed<'a>, session: &'a Session| Raiser { device, bots: &replica.bots, session };
    let elsewhere = feeds.iter().filter(|(d, _)| d.key != here.0.key).filter_map(|feed| feed.1.lanes.iter().flat_map(|l| l.sessions.iter()).find(|s| s.key == key).map(|s| of(feed, s)));
    let mut found = by_key.get(key).map(|s| of(here, s)).into_iter().chain(elsewhere);
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

/// A label you put on a session, from the ones todos wear on its Mac (todos.json there).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SessionLabel {
    pub id: String,
    pub name: String,
    /// One of the Mac's eight label colors (todos.rs `LABEL_COLORS`): gray, red, pink, purple,
    /// indigo, blue, teal or green. Any other a Mac sends is gray, as it draws it.
    pub color: String,
}

/// The colors a label can have on a Mac (todos.rs `LABEL_COLORS`).
const LABEL_COLORS: [&str; 8] = ["gray", "red", "pink", "purple", "indigo", "blue", "teal", "green"];

impl From<&codealong_peer::model::Label> for SessionLabel {
    fn from(l: &codealong_peer::model::Label) -> SessionLabel {
        let color = if LABEL_COLORS.contains(&l.color.as_str()) { l.color.clone() } else { "gray".into() };
        SessionLabel { id: l.id.clone(), name: l.name.clone(), color }
    }
}

/// A label a session's menu offers, as the Mac's Labels › does (menus.ts `labelsMenu`): checked
/// where the session wears it, which takes it off; else it puts it on.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct LabelChoice {
    pub label: SessionLabel,
    pub worn: bool,
    /// What to send for it, to put it on or take it off (`Core::label`): its id on the Mac.
    pub by: String,
}

/// What a session's menu offers to put on or take off (`LabelChoice`): the labels its Mac's
/// sessions wear, since that's all of its Mac's labels its feed says, each once, in order of name.
/// Each goes by its id there (`LabelChoice::by`), which the Mac matches before any name: by name it
/// matches case only in ASCII (todos.rs `named_ids`), so two of its labels can differ only in an
/// accent's case, and one would be taken for the other. A label the Mac has that no session wears
/// is put on by its name (`Core::label`), which the Mac takes as that label rather than a new one.
pub(crate) fn label_choices(on_mac: &[&Session], key: &str) -> Vec<LabelChoice> {
    let by = |l: &codealong_peer::model::Label| if l.id.is_empty() { l.name.clone() } else { l.id.clone() };
    let worn: Vec<String> = on_mac.iter().find(|s| s.key == key).map(|s| s.labels.iter().map(by).collect()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut choices: Vec<LabelChoice> = on_mac
        .iter()
        .flat_map(|s| s.labels.iter())
        .filter(|l| !l.name.trim().is_empty() && seen.insert(by(l)))
        .map(|l| LabelChoice { label: SessionLabel::from(l), worn: worn.contains(&by(l)), by: by(l) })
        .collect();
    choices.sort_by(|a, b| a.label.name.to_lowercase().cmp(&b.label.name.to_lowercase()).then_with(|| a.label.name.cmp(&b.label.name)));
    choices
}

/// A note ending what's said of a session, after a colon: `: the deploy waits on it`.
fn because(note: Option<&str>) -> String {
    note.map(|n| n.trim().trim_end_matches('.')).filter(|n| !n.is_empty()).map(|n| format!(": {n}")).unwrap_or_default()
}

/// What a turn its own agent marked seen says (LaneRow.tsx `AgentSeenChip`).
fn agent_seen_words(seen: &codealong_peer::model::AgentSeen) -> String {
    format!("Seen by its agent, which said this turn needs nothing from you{}. Mark as unread makes it Your turn again.", because(seen.note.as_deref()))
}

/// The order of sessions ahead of the rest (the Mac's board.rs `raised_order`): the ones you moved
/// to the top, then the ones that paged you, then the ones on urgent work, then the ones you
/// made Loud, then the ones agents moved, so an agent's never goes over yours. Each is the latest
/// first but urgent and Loud ones, which are equal, so they go by what they wait as and for how long,
/// as two that are none of these do.
pub(crate) fn raised_order(a: Option<&Raised>, b: Option<&Raised>) -> std::cmp::Ordering {
    let rank = |r: &Raised| match (r.kind, r.agent) {
        (RaisedAs::Move, false) => (0, std::cmp::Reverse(r.at)),
        (RaisedAs::Paged, _) => (1, std::cmp::Reverse(r.at)),
        (RaisedAs::Urgent, _) => (2, std::cmp::Reverse(0)),
        (RaisedAs::Loud, _) => (3, std::cmp::Reverse(0)),
        (RaisedAs::Move, true) => (4, std::cmp::Reverse(r.at)),
    };
    match (a, b) {
        (Some(a), Some(b)) => rank(a).cmp(&rank(b)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// What a side conversation answered that you haven't seen (`Session::side_answer`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SideAnswer {
    /// Its id, among those `Conversation::earlier_sides` lists.
    pub id: String,
    /// It's the session's open one; closed, it's read where the kept ones are.
    pub open: bool,
    /// When it finished answering, by the clock of the session's Mac.
    pub at: i64,
}

/// Whether what a side conversation answered comes up as you come to its session, as the Mac's
/// side.ts `broughtBefore` has it, and if so, when the answers put away go up to from then. Not
/// when one as late was put away on this phone before (`put_away`, kept across launches), nor when
/// it came up already since the app opened (`last`). One open when it came up and closed since
/// with nothing more asked comes up again, closed: its Mac's restart closes every open one, and it
/// no longer shows by itself. Only a closed one is kept as put away: an open one shows by itself,
/// and closing it says you've read it. A session waiting on a question it asked can't be marked
/// seen, so it keeps its answer, and one closed brought up anew at each launch kept coming back.
#[uniffi::export]
pub fn side_answer_due(answer: SideAnswer, last: Option<SideAnswer>, put_away: i64) -> Option<i64> {
    if put_away >= answer.at {
        return None;
    }
    if let Some(l) = last {
        if l.at > answer.at || (l.at == answer.at && (answer.open || !l.open)) {
            return None;
        }
    }
    Some(if answer.open { put_away } else { answer.at })
}

/// A session's worktree's PR: where its menu's Open PR goes.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct WorktreePr {
    /// Its key among the PRs listed (`PrRow::key`), whose page opens here.
    pub key: String,
    pub number: u64,
    pub url: String,
    /// The session is on the worktree's branch (or its record names none), so the PR is its own
    /// where no PR lists it among the sessions that worked on one (the Mac's lanes.ts
    /// `sessionPrs`, `quick::pr_owners`).
    pub its: bool,
}

/// A session's emblem, as its Mac gives it (the Mac's emblems.rs, drawn by its primitives.tsx
/// `SessionEmblem`): something you can name that stands for what it works on, an emoji Jev picked
/// or a small picture an account drew, so sessions side by side read apart and one is remembered
/// as "the dinosaur".
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Emblem {
    /// The emoji, when it's one, or when it has one beside its picture: shown while the picture
    /// is on its way and when its Mac can't send it.
    pub emoji: Option<String>,
    /// The picture, where its Mac keeps it (`images/<hash>.png`), which `Core::read_image`
    /// reads from there.
    pub picture: Option<String>,
    /// What it shows, in a word or two.
    pub name: String,
}

impl From<&codealong_peer::model::Emblem> for Emblem {
    fn from(e: &codealong_peer::model::Emblem) -> Emblem {
        // The Mac names a kept picture by itself; an image is read by its path.
        Emblem { emoji: e.emoji.clone(), picture: e.picture.as_ref().map(|p| format!("images/{p}")), name: e.name.clone() }
    }
}

/// Replies suggested for a session by another session that read it (a supervisor going over what
/// waits on you), as its Mac keeps them.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SuggestedReplies {
    /// Best first.
    pub replies: Vec<String>,
    /// Why, or what to weigh, when the suggester said.
    pub note: Option<String>,
    /// The suggesting session's title, to name it by.
    pub by: Option<String>,
}

/// The session one came from: forked from it, moved from it to another account, or started by its
/// agent, as a helper of it or not.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SessionOrigin {
    /// Its key here (`@<device>:<key>`).
    pub key: String,
    /// Its title, while its Mac still lists it (on its board, archived or not), which is when it
    /// can be opened.
    pub title: Option<String>,
    /// How this one came of it, before its title, as the Mac's session panel says it (lineage.ts
    /// `originWord`): "Forked from “Fix the header”", "Moved from …", "Helper of …", "Started by
    /// …", or "… another session" once its Mac no longer lists it.
    pub words: String,
}

/// How a session came of the one it names as its origin, as the Mac's lineage.ts `kinHow` tells
/// it: a fork onto another account is that session moved there (start.rs `move_to`), and one
/// started by a session whose helper it is is its helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kin {
    Fork,
    Moved,
    Helper,
    Started,
}

impl Kin {
    fn of(how: OriginHow, from: &Session, to: &Session) -> Kin {
        if to.helper.as_ref().and_then(|h| h.parent.as_deref()) == Some(from.key.as_str()) {
            return Kin::Helper;
        }
        match how {
            OriginHow::Fork if from.account != to.account => Kin::Moved,
            OriginHow::Fork => Kin::Fork,
            OriginHow::Started => Kin::Started,
        }
    }

    /// For an origin its Mac no longer lists, by its key alone: a fork whose key is another
    /// account's, of its harness or another (a handoff to another provider, handoff.rs), was
    /// moved, as the Mac's origins.rs `is_move` reads keys.
    fn of_key(how: OriginHow, from: &str, to: &str) -> Kin {
        let whose = |key: &str| {
            let mut parts = key.splitn(3, ':');
            (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or_default().to_string())
        };
        let ((from_harness, from_account), (to_harness, to_account)) = (whose(from), whose(to));
        match how {
            OriginHow::Fork if [&from_harness, &from_account, &to_harness, &to_account].iter().all(|p| !p.is_empty()) && (from_harness != to_harness || from_account != to_account) => Kin::Moved,
            OriginHow::Fork => Kin::Fork,
            OriginHow::Started => Kin::Started,
        }
    }

    /// As a phrase before that session's title (lineage.ts `originWord`).
    fn word(self) -> &'static str {
        match self {
            Kin::Fork => "Forked from",
            Kin::Moved => "Moved from",
            Kin::Helper => "Helper of",
            Kin::Started => "Started by",
        }
    }
}

/// Another session one has been messaging lately, either way (its Mac's chatter.rs,
/// `Session::peers`), as the Mac's header names it on a chip that goes to it (PeerTalkBits.tsx
/// `PeerTalkChips`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PeerTalk {
    /// Its key here (`@<device>:<key>`).
    pub key: String,
    /// It's on its Mac's board, so it opens.
    pub listed: bool,
    /// What's gone between them, with its title now where its Mac lists it, else as it was:
    /// "6 messages with “Fix the build”".
    pub words: String,
    /// Under that, what it comes to: in the last two hours, when the latest went (`{ago:<ms>}`, as
    /// a session's detail writes a time), and where they've gone back and forth (`ping_pong`),
    /// how often and that one session could own it.
    pub detail: String,
    /// They've gone back and forth enough to say so: four messages or more with two changes of
    /// direction in two hours (chatter.rs `WARN_MESSAGES`, `WARN_FLIPS`).
    pub ping_pong: bool,
}

/// A session's row's chip while it goes back and forth with another (`PeerTalk::ping_pong`), as
/// the Mac's `PeerChatterChip` says it: "↔ 6", the first such one's messages.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Chatter {
    pub count: u32,
    /// Each such one, as the Mac's chip says under the pointer: "Back and forth with “Fix the
    /// build”: 6 messages in the last 2 hours".
    pub says: String,
}

/// Who a session has been messaging lately, the most first, as many as the Mac's header shows
/// (two), with titles from its Mac's board where it lists them (`titles`); and its row's chip
/// while it goes back and forth with any. Macs before 2026-11-24 send none.
fn peer_talk(peers: &[codealong_peer::model::PeerTalk], device: &str, title: impl Fn(&str) -> Option<String>) -> (Vec<PeerTalk>, Option<Chatter>) {
    const WARN_MESSAGES: u32 = 4;
    const WARN_FLIPS: u32 = 2;
    let ping_pong = |p: &codealong_peer::model::PeerTalk| p.count >= WARN_MESSAGES && p.flips >= WARN_FLIPS;
    let named = |p: &codealong_peer::model::PeerTalk| title(&p.key).filter(|t| !t.is_empty()).unwrap_or_else(|| p.title.clone());
    let messages = |n: u32| if n == 1 { "1 message".to_string() } else { format!("{n} messages") };
    let times = |n: u32| match n {
        1 => "once".to_string(),
        2 => "twice".to_string(),
        n => format!("{n} times"),
    };
    let talk = peers
        .iter()
        .take(2)
        .map(|p| PeerTalk {
            key: remote_key(device, &p.key),
            listed: title(&p.key).is_some(),
            words: format!("{} with \u{201c}{}\u{201d}", messages(p.count), named(p)),
            detail: if ping_pong(p) {
                format!("In 2 hours, back and forth {}, the latest {{ago:{}}}: one session could own it", times(p.flips), p.last_at)
            } else {
                format!("In 2 hours, the latest {{ago:{}}}", p.last_at)
            },
            ping_pong: ping_pong(p),
        })
        .collect();
    let hot: Vec<&codealong_peer::model::PeerTalk> = peers.iter().filter(|p| ping_pong(p)).collect();
    let chatter = hot.first().map(|top| Chatter {
        count: top.count,
        says: hot.iter().map(|p| format!("Back and forth with \u{201c}{}\u{201d} {}: {} in the last 2 hours", named(p), times(p.flips), messages(p.count))).collect::<Vec<_>>().join(". "),
    });
    (talk, chatter)
}

/// The session one goes on as on another account, where it was moved there: the latest copy on its
/// Mac's board, following one moved again.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MovedTo {
    /// The copy's key here (`@<device>:<key>`).
    pub key: String,
    /// The account it went to.
    pub account: String,
    /// For its chip, as the Mac's says it: "Moved to work".
    pub words: String,
    /// The same with the copy's title, as the Mac's chip's tooltip says it: "Moved to “Fix the
    /// header” on work".
    pub says: String,
}

impl MovedTo {
    /// The copy `to` on the Mac `device` names.
    fn of(device: &str, to: &Session) -> MovedTo {
        MovedTo {
            key: remote_key(device, &to.key),
            account: to.account.clone(),
            words: format!("Moved to {}", to.account),
            says: format!("Moved to \u{201c}{}\u{201d} on {}", to.title, to.account),
        }
    }
}

/// A session's key as this phone has it, from what the Mac `short` calls it: one on another Mac
/// names that Mac already (`@<short>:…`, Macs from 0.52: whose helper one is that another Mac's
/// agent started here, and what a bot left where it worked before it moved), and stays as it is.
pub(crate) fn here_key(short: &str, key: &str) -> String {
    if split_remote(key).is_some() { key.to_string() } else { remote_key(short, key) }
}

/// Whose helpers sessions are across Macs, as the Mac's devices.ts `linkedSessions` follows it
/// (0.52): an agent on one Mac starts a helper on another, whose own Mac names the parent there,
/// a session or the bot it spoke for (`@<short>:bot:<id>`), which is whichever session that bot
/// keeps going now; and a bot that moved to another Mac brings its helpers' reports with it
/// (`BotCard::carried`), though they work on where they were.
#[derive(Default)]
struct Parents {
    /// The session each bot keeps going, by the bot's key here.
    bots: std::collections::HashMap<String, String>,
    /// The bot each helper a move carried works for, by the helper's key here.
    carried: std::collections::HashMap<String, String>,
    /// The titles of the sessions helpers on other Macs name, by their keys here.
    titles: std::collections::HashMap<String, String>,
}

impl Parents {
    fn of(feeds: &Feeds) -> Parents {
        let mut out = Parents::default();
        for (d, replica) in feeds {
            for b in &replica.bots {
                let bot = remote_key(&d.short, &b.id);
                out.carried.extend(b.carried.iter().map(|k| (here_key(&d.short, k), bot.clone())));
                if let Some(session) = b.session.as_deref().filter(|k| !k.is_empty()) {
                    out.bots.insert(bot, remote_key(&d.short, session));
                }
            }
        }
        // Only those named: titles of every session on every Mac would be copied for each feed.
        let named: std::collections::HashSet<String> = feeds
            .iter()
            .flat_map(|(d, r)| r.lanes.iter().flat_map(|l| l.sessions.iter()).map(move |s| (d, s)))
            .filter_map(|(d, s)| out.across(&d.short, s))
            .collect();
        if !named.is_empty() {
            for (d, replica) in feeds {
                for s in replica.lanes.iter().flat_map(|l| l.sessions.iter()) {
                    let key = remote_key(&d.short, &s.key);
                    if named.contains(&key) {
                        out.titles.insert(key, s.title.clone());
                    }
                }
            }
        }
        out
    }

    /// The bot's session now, or the bot itself while it has none, which no session's key is.
    fn of_bot(&self, bot: &str) -> String {
        self.bots.get(bot).cloned().unwrap_or_else(|| bot.to_string())
    }

    /// The session whose helper `s` of the Mac `short` is, by its key here, where that's on
    /// another Mac or was when it began; none for a helper of its own Mac's.
    fn across(&self, short: &str, s: &Session) -> Option<String> {
        let h = s.helper.as_ref()?;
        // One you made your own is nobody's helper, whatever its bot carried with it.
        if let Some(bot) = self.carried.get(&remote_key(short, &s.key)).filter(|_| !h.yours) {
            return Some(self.of_bot(bot));
        }
        let parent = h.parent.as_deref()?;
        let (home, own) = split_remote(parent)?;
        Some(match own.strip_prefix("bot:") {
            Some(id) => self.of_bot(&remote_key(home, id)),
            None => parent.to_string(),
        })
    }

    /// The session whose helper `s` of the Mac `short` is, on whichever Mac.
    fn parent(&self, short: &str, s: &Session) -> Option<String> {
        // One attached to a bot of its own Mac names the bot while that has no session.
        self.across(short, s).or_else(|| {
            s.helper.as_ref().and_then(|h| h.parent.as_deref()).map(|key| match key.strip_prefix("bot:") {
                Some(id) => self.of_bot(&remote_key(short, id)),
                None => remote_key(short, key),
            })
        })
    }
}

/// Where a session came from, as its Mac's session panel says it (lineage.ts `lineageOf`): the
/// session whose helper it is, where its Mac lists that one (`Helper::parent`, which a Mac of 0.35
/// or later follows to the copy that session moved to, so a helper's line goes there rather than
/// to the original left behind), or where that's on another Mac (`parents`); else its origin. A
/// PR's automatic review goes by its origin.
fn origin_of(s: &Session, by_key: &std::collections::HashMap<&str, &Session>, device: &str, parents: &Parents) -> Option<SessionOrigin> {
    if let Some(key) = parents.across(device, s).filter(|_| s.helper.as_ref().is_some_and(|h| h.pr.is_none())) {
        let title = parents.titles.get(&key).cloned();
        let words = match &title {
            Some(t) => format!("{} \u{201c}{t}\u{201d}", Kin::Helper.word()),
            None => format!("{} another session", Kin::Helper.word()),
        };
        return Some(SessionOrigin { key, title, words });
    }
    let parent = s.helper.as_ref().filter(|h| h.pr.is_none()).and_then(|h| h.parent.as_deref()).and_then(|k| by_key.get(k));
    if let Some(p) = parent {
        return Some(SessionOrigin { key: remote_key(device, &p.key), title: Some(p.title.clone()), words: format!("{} \u{201c}{}\u{201d}", Kin::Helper.word(), p.title) });
    }
    let o = s.origin.as_ref()?;
    let from = by_key.get(o.key.as_str()).copied();
    // One its Mac no longer lists goes by the keys.
    let kin = from.map_or_else(|| Kin::of_key(o.how, &o.key, &s.key), |f| Kin::of(o.how, f, s));
    let words = match from {
        Some(f) => format!("{} \u{201c}{}\u{201d}", kin.word(), f.title),
        None => format!("{} another session", kin.word()),
    };
    Some(SessionOrigin { key: here_key(device, &o.key), title: from.map(|f| f.title.clone()), words })
}

/// Where each session that moved on a Mac went, by its key there: the copy still on the board
/// that carries it on, following any chain of moves, as the Mac's lineage.ts `movedTargets` finds
/// it. With `said` (a Mac of `MOVED_TO_SINCE` or later), only where its Mac says one moved
/// (`Session::moved_to`), so a handoff with the original kept open, a fork onto another account
/// by lineage, isn't one. Else by lineage: a fork onto another account or harness. Copies of the
/// same session share its start once closed, so a tie goes to one not archived, then live, then
/// the latest active, then the latest started.
fn moved_targets<'a>(sessions: &std::collections::HashMap<&'a str, &'a Session>, said: bool) -> std::collections::HashMap<&'a str, &'a Session> {
    let started = |s: &Session| s.started_at.unwrap_or(s.last_prompt_at);
    let better = |a: &Session, b: &Session| -> bool {
        if a.archived != b.archived {
            return !a.archived;
        }
        if a.live != b.live {
            return a.live;
        }
        if a.last_activity != b.last_activity {
            return a.last_activity > b.last_activity;
        }
        if started(a) != started(b) {
            return started(a) > started(b);
        }
        a.key > b.key
    };
    let mut direct: std::collections::HashMap<&'a str, &'a Session> = std::collections::HashMap::new();
    if said {
        for &from in sessions.values() {
            let Some(&to) = from.moved_to.as_deref().filter(|_| !from.headless).and_then(|k| sessions.get(k)) else { continue };
            if to.key != from.key {
                direct.insert(from.key.as_str(), to);
            }
        }
    }
    for &to in sessions.values().filter(|_| !said) {
        let Some(origin) = to.origin.as_ref().filter(|_| !to.headless) else { continue };
        let Some(&from) = sessions.get(origin.key.as_str()) else { continue };
        if Kin::of(origin.how, from, to) != Kin::Moved {
            continue;
        }
        match direct.get(from.key.as_str()) {
            Some(prev) if !better(to, prev) => {}
            _ => {
                direct.insert(from.key.as_str(), to);
            }
        }
    }
    let mut out = std::collections::HashMap::new();
    for (&key, &first) in &direct {
        let mut cur = first;
        let mut seen: std::collections::HashSet<&str> = [key, cur.key.as_str()].into();
        while let Some(&next) = direct.get(cur.key.as_str()) {
            if !seen.insert(next.key.as_str()) {
                break;
            }
            cur = next;
        }
        out.insert(key, cur);
    }
    out
}

/// A message a session's harness holds until the turn it's taking ends (`Session::queued`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct HeldMessage {
    /// Its id in its harness's queue, which Send now names (`steer`); for one sent from here, the
    /// one its send said (`SendOutcome::queued`).
    pub id: String,
    pub at: i64,
    /// What it says, each image in it as `[Image #n]`.
    pub text: String,
    /// Its words to write again (Edit), where they can be had: none where what its harness lists
    /// only names part of it, a long paste or an image, which would be lost as it came out, and
    /// none for one that isn't yours (`not_yours`), whose words aren't yours to rewrite.
    pub words: Option<String>,
    /// A message that isn't yours, as the conversation shows it once it goes in, saying it's
    /// queued where it would say when: Codealong's own (a PR's news, a helper's), its card with the
    /// line its Mac wrote for it, or another session's (`codealong session send`), its card on one
    /// line. None for one of yours, and from Macs before these were told apart (2026-12-04 for
    /// another session's, 2026-12-05 for Codealong's), which list it as written.
    pub not_yours: Option<HeldCard>,
}

/// Of what a bot's session holds until its turn ends (`SessionRow::queued`), what you wrote, which
/// the bot's page shows under its conversation (`BotRow::queued`): not Codealong's own nor another
/// session's (`HeldMessage::not_yours`), nor a schedule's run (`from_schedule`), which stay on its
/// session's page (the Mac's QueuedMessages.tsx `isUserQueued`, since 3ed049a0).
pub(crate) fn yours_queued(queued: Vec<HeldMessage>) -> Vec<HeldMessage> {
    queued.into_iter().filter(|m| m.not_yours.is_none() && !from_schedule(&m.text)).collect()
}

/// A message a session's harness holds that isn't yours (`HeldMessage::not_yours`), as the Mac's
/// thread shows one (ThreadRows.tsx `heldItem`, `HeldCard`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct HeldCard {
    pub card: Card,
    /// What it says, whole, for the card opened: without the line Codealong's own starts with, or
    /// the byline written for the agent that gets another session's.
    pub said: String,
}

impl HeldMessage {
    /// A message `m` its harness holds, `named` naming the sessions this phone lists on its Mac.
    /// Codealong's own (`own`) comes first: a Mac that marks it so doesn't put it in `said`, which
    /// a Mac before 2026-12-05 would read as another session's message.
    fn of(m: &codealong_peer::model::QueuedMessage, named: Named) -> HeldMessage {
        let not_yours = match (&m.own, &m.said) {
            (Some(own), _) => Some(HeldCard { card: Card::codealong(Some(&own.glance), named), said: own.said.clone() }),
            (None, Some(said)) => Some(HeldCard {
                card: Card::peer(said, Sender { from: m.from.as_deref(), from_key: m.from_key.as_deref(), from_side: m.from_side.as_deref() }, m.at, m.fyi, named),
                said: said.clone(),
            }),
            (None, None) => None,
        };
        HeldMessage { id: m.id.clone(), at: m.at, text: m.text.clone(), words: held_words(&m.text).filter(|_| not_yours.is_none()), not_yours }
    }
}

/// A held message's words as its harness lists it, unless that only names part of it (the Mac's
/// ahead.ts `heldWords`).
fn held_words(text: &str) -> Option<String> {
    const NAMES_WHAT_IT_HOLDS: [&str; 3] = ["[Pasted text #", "[Image #", "[...Truncated text #"];
    (!NAMES_WHAT_IT_HOLDS.iter().any(|n| text.contains(n))).then(|| text.to_string())
}

/// What taking a message out of what a session's harness holds did (`Conversation::unqueue`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Unqueued {
    /// One sentence: what was taken out, and what went back in.
    pub message: String,
    /// The others it held that went back in after it, where its harness gives back everything it
    /// holds at once (Claude Code): each under the id it has now.
    pub requeued: Vec<Requeued>,
}

/// A held message that went back in after another was taken out.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Requeued {
    pub was: String,
    pub now: String,
}

impl From<api::Unqueued> for Unqueued {
    fn from(u: api::Unqueued) -> Unqueued {
        Unqueued { message: u.message, requeued: u.requeued.into_iter().map(|r| Requeued { was: r.was, now: r.now }).collect() }
    }
}

/// A mode a session's agent offers, or the one it's in (`SessionMode`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ModeChoice {
    /// Its harness's id for it (`acceptEdits`), which a switch names; empty where it can't be
    /// switched to from here.
    pub id: String,
    pub label: String,
    /// What it means, in a sentence.
    pub detail: String,
    /// How much it lets the session do without asking you, as the Mac's `ModeKind` names it:
    /// `plan`, `read-only`, `asks`, `edits`, `auto`, `skips`, or `other`.
    pub kind: String,
    /// The mode its Mac expects it to be in after pressing Shift+Tab in its terminal, which its
    /// harness says only with the next prompt (Claude Code): said in italics until then, as the
    /// Mac's ModeLabel.tsx does. False from Macs before 2026-10-22.
    pub expected: bool,
}

impl From<&codealong_peer::model::SessionMode> for ModeChoice {
    fn from(m: &codealong_peer::model::SessionMode) -> ModeChoice {
        use codealong_peer::model::ModeKind;
        let kind = match m.kind {
            ModeKind::Plan => "plan",
            ModeKind::ReadOnly => "read-only",
            ModeKind::Asks => "asks",
            ModeKind::Edits => "edits",
            ModeKind::Auto => "auto",
            ModeKind::Skips => "skips",
            ModeKind::Other => "other",
        };
        ModeChoice { id: m.id.clone(), label: m.label.clone(), detail: m.detail.clone(), kind: kind.into(), expected: m.expected }
    }
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub devices: Vec<DeviceRow>,
    /// In the inbox's order (`inbox_order`).
    pub sessions: Vec<SessionRow>,
    /// Every PR the Macs list, once each (`quick::all_prs`).
    pub prs: Vec<quick::PrRow>,
    /// Projects with unarchived sessions or waiting reviews, including sessions outside the inbox.
    pub projects: Vec<String>,
    /// The names and repositories that determine todo project choices across Macs.
    pub todo_project_version: u64,
    /// The todos that are due, where a Mac's queue has them (`todos::due_rows`).
    pub due: Vec<todos::DueRow>,
    /// The order Queue goes by (`queue::queue_order`).
    pub queue_order: queue::QueueOrder,
    /// The projects of the PRs the PRs page lists (`lists::pr_sections`), for its pills.
    pub pr_projects: Vec<String>,
    /// The GitHub accounts the Macs are signed in as, and which are yours (`github::accounts`).
    pub github: Vec<github::GithubAccount>,
}

#[derive(uniffi::Object)]
pub struct Core {
    client: Client,
    /// Where conversations read lately are saved (`kept`).
    conversations: PathBuf,
    kept: kept::Kept<Conversation>,
    chimer: Mutex<sounds::Chimer>,
    /// When each row under Working came there, as the list last had it, so it keeps its place.
    working: Mutex<working::Working>,
    /// The Macs' GitHub accounts and the ones you picked as yours (`github`).
    github: Mutex<github::Github>,
    watched: Watched,
    commands: run::Commands,
    /// Archived sessions read from the Macs that keep them off their feeds (`archive`).
    archive: Arc<Mutex<archive::Archive>>,
    /// Tells Swift something changed, as the client does when a feed comes.
    nudge: archive::Nudge,
    /// The messages given back to each session's box that went in it here (`returned`).
    put_back: returned::Shared,
    /// The words you kept when they were changed as you typed (`vocab`).
    yours: Mutex<vocab::Yours>,
    /// The bots' conversations read while the app runs, by their keys (`bots::BotTalk`).
    bot_talks: Mutex<std::collections::HashMap<String, Arc<bots::BotTalk>>>,
    /// The wholes of cut outputs read, for every conversation (`Wholes`).
    wholes: Arc<Wholes>,
}

/// The sessions each Mac is asked to send the replies of as they're written, by the Mac as a
/// conversation names it: each page that follows one holds a lease on it (its session's key and
/// the page's own number), so one page letting go, late or not, leaves another's, of the same
/// session too. A Mac takes the whole list each time, so a page going away asks for the rest
/// rather than none, and the lock is held while it's asked, so the last list asked for is the one
/// it has, whichever page came or went first.
type Watched = Arc<Mutex<std::collections::HashMap<String, Vec<(String, u64)>>>>;

/// Takes (`on`) or lets go of a page's lease on `key`, and says what its Mac is to send now: the
/// sessions some page still follows, each once, in the order of the leases held.
fn leased(leases: &mut Vec<(String, u64)>, key: &str, lease: u64, on: bool) -> Vec<String> {
    let held = leases.iter().any(|(k, l)| k == key && *l == lease);
    if on && !held {
        leases.push((key.to_string(), lease));
    } else if !on {
        leases.retain(|(k, l)| !(k == key && *l == lease));
    }
    let mut keys: Vec<String> = Vec::new();
    for (k, _) in leases.iter() {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    keys
}

#[uniffi::export]
impl Core {
    /// `dir` is where the core keeps its links and the last feeds, `key` this phone's 32-byte
    /// device key, `name` what the Macs call it, and `tablet` whether it's an iPad.
    #[uniffi::constructor]
    pub fn new(dir: String, key: Vec<u8>, name: String, tablet: bool, listener: Box<dyn Listener>) -> Result<Arc<Core>, CoreError> {
        let bytes: [u8; 32] = key.try_into().map_err(|_| CoreError::Failed("The device key is the wrong length.".into()))?;
        let secret = iroh::SecretKey::from_bytes(&bytes);
        let wake = Arc::new((Mutex::new(false), Condvar::new()));
        let signal = wake.clone();
        let nudge = wake.clone();
        let conversations = PathBuf::from(&dir).join("conversations");
        let github = Mutex::new(github::Github::load(PathBuf::from(&dir).join("github.json")));
        let archive = Arc::new(Mutex::new(archive::Archive::load(PathBuf::from(&dir).join("archived-sessions.json"))));
        let put_back = Arc::new(Mutex::new(returned::PutBack::load(PathBuf::from(&dir).join("returned.json"))));
        let yours = Mutex::new(vocab::Yours::load(PathBuf::from(&dir).join("words.json")));
        let client = Client::new(
            PathBuf::from(dir),
            secret,
            name,
            env!("CARGO_PKG_VERSION").to_string(),
            if tablet { proto::TABLET } else { proto::PHONE },
            Box::new(move || {
                let (lock, cv) = &*signal;
                *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                cv.notify_one();
            }),
        );
        // Tells Swift about changes on a thread of its own, a batch at a time.
        std::thread::Builder::new()
            .name("core-changes".into())
            .spawn(move || loop {
                let (lock, cv) = &*wake;
                let mut changed = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !*changed {
                    changed = cv.wait(changed).unwrap_or_else(|e| e.into_inner());
                }
                *changed = false;
                drop(changed);
                listener.changed();
                std::thread::sleep(COALESCE);
            })
            .map_err(|e| CoreError::Failed(e.to_string()))?;
        Ok(Arc::new(Core { client, conversations, kept: kept::Kept::default(), chimer: Mutex::default(), working: Mutex::default(), github, watched: Watched::default(), commands: run::Commands::default(), archive, nudge, put_back, yours, bot_talks: Mutex::default(), wholes: Arc::default() }))
    }

    /// This phone's device key, as hex.
    pub fn key(&self) -> String {
        self.client.key()
    }

    /// Connects to the linked Macs and stays connected until `stop`: for while the app is open.
    pub fn start(&self) -> Result<(), CoreError> {
        self.client.start().map_err(|e| CoreError::Failed(format!("{e:#}")))
    }

    /// Disconnects, for when the app goes to the background, and saves the last feeds.
    pub fn stop(&self) {
        self.client.stop();
    }

    /// Links with the Mac whose link code this is (Settings › Devices on the Mac, or `codealong
    /// devices code`), given as the code or the link its QR code holds. Returns the Mac's name.
    pub fn link(&self, code: String) -> Result<String, CoreError> {
        Ok(self.client.link(net::code_in(&code))?)
    }

    /// A session's conversation, to page through and follow (`Conversation`): the one read
    /// lately, in memory or saved, when there is one (`kept`), so it shows at once and its Mac is
    /// asked only for what came since.
    pub fn conversation(&self, key: String) -> Result<Arc<Conversation>, CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        let (continues, mac) = self.client.with_feeds(|feeds| {
            let continues = mac_sessions(feeds, &self.kept_archive(), device).into_iter().find(|s| s.key == own).and_then(|s| s.continues.clone());
            (continues, feeds.iter().find(|(d, _)| d.short == device || d.key == device).map(|(d, _)| d.app.clone()).unwrap_or_default())
        });
        Ok(self.kept.get(&key, continues.as_deref(), &mac, || {
            let saved = kept::file_for(&self.conversations, &key);
            let mut thread = Thread::default();
            if let Some(s) = kept::load(&saved, &key, continues.as_deref(), &mac) {
                thread = Thread { loaded: true, items: s.items, before: s.before, after: s.after, ..Thread::default() };
            }
            Arc::new(Conversation { client: self.client.clone(), device: device.to_string(), key: own.to_string(), st: Mutex::new(thread), saved, remote: key.clone(), continues: continues.clone(), mac: mac.clone(), watched: self.watched.clone(), commands: self.commands.clone(), archive: self.archive.clone(), nudge: self.nudge.clone(), put_back: self.put_back.clone(), sides_read: Mutex::new(Vec::new()), wholes: self.wholes.clone(), writing: Mutex::default(), looks: Mutex::default() })
        }))
    }

    /// The words to check iOS's corrections against as you type in the box of session `key`, or in
    /// one that's no session's: those of its conversation, as far as it's been read, and of the
    /// Macs' boards. It goes through all of them, so not while a key waits on it.
    pub fn vocabulary(&self, key: Option<String>) -> Arc<vocab::Vocabulary> {
        let names = self.client.with_feeds(vocab::names);
        let conv = key.and_then(|k| self.conversation(k).ok());
        let commands = conv.as_ref().and_then(|c| run::known(&self.commands, &c.device)).map(|(names, _)| names);
        let yours = self.yours.lock().unwrap_or_else(|e| e.into_inner()).words().to_vec();
        // A copy, so nothing that shows the conversation waits for this.
        let said: Vec<String> = conv.map(|c| vocab::said(&c.st.lock().unwrap_or_else(|e| e.into_inner()).items).into_iter().map(str::to_string).collect()).unwrap_or_default();
        Arc::new(vocab::Vocabulary::new(&said, &names, commands, &yours))
    }

    /// A word you put back, or wrote again, after it was changed as you typed: it's kept as typed
    /// from now on.
    pub fn keep_word(&self, word: String) {
        self.yours.lock().unwrap_or_else(|e| e.into_inner()).keep(&word);
    }

    /// Reads a session's conversation ahead of its being opened (the next that waits on you), so
    /// it shows at once: what came since, when it was read before, else its newest page. Not
    /// again when it was read moments ago. Says nothing when its Mac doesn't answer: opening it
    /// reads it anyway.
    pub fn prefetch(&self, key: String) {
        let Ok(conv) = self.conversation(key) else { return };
        if !conv.fresh() {
            let _ = conv.refresh();
        }
    }

    /// Marks sessions seen on the Macs they're on, so Your turn clears everywhere.
    pub fn mark_seen(&self, keys: Vec<String>) {
        let mut by_device: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        for k in &keys {
            if let Some((device, own)) = split_remote(k) {
                by_device.entry(device.to_string()).or_default().push(own.to_string());
            }
        }
        for (device, keys) in by_device {
            let _ = self.client.mark_seen(&device, &keys);
        }
    }

    /// Marks sessions unread on the Macs they're on: each is Your turn again, everywhere, until
    /// it's seen or prompted. Macs before 2026-10-08 refuse it; the first refusal is said.
    pub fn mark_unread(&self, keys: Vec<String>) -> Result<(), CoreError> {
        self.sorted(&keys);
        each_mac(&keys, |device, keys| self.client.mark_unread(device, keys))
    }

    /// Snoozes sessions until `until` (ms), or wakes them with none, on the Macs they're on: off
    /// Needs you and Your turn everywhere until then. With `wake`, until that happens, `until` at
    /// the latest (`params::Snooze::wake`): its account having room again, which a Mac before 0.34
    /// reads as until `until` (the phone offers it only from 0.34, `SuggestedSnooze`), and from 0.38
    /// its PR's checks finishing, activity on its PR or its turn ending (`AutoSnooze`, offered only
    /// from 0.38). `room` goes with a snooze until room, as a Mac before 0.38 reads it. Macs before
    /// 2026-10-09 refuse it.
    pub fn snooze(&self, keys: Vec<String>, until: Option<i64>, wake: Option<SnoozeWake>) -> Result<(), CoreError> {
        self.sorted(&keys);
        each_mac(&keys, |device, keys| {
            let Some(wake) = wake.filter(|_| until.is_some()) else {
                return self.client.snooze(device, keys, until);
            };
            let params = params::Snooze { keys: keys.to_vec(), until, room: wake == SnoozeWake::Room, wake: Some(wake.into()) };
            self.client.ask(device, api::SESSION_SNOOZE, serde_json::to_value(params).unwrap_or_default(), ACT_WAIT).map(|_| ())
        })
    }

    /// What Auto snooze picks for a session now (`snooze::for_session`), first in its Snooze menu
    /// as on the Mac, by the phone's clock (`clock`). None for one that isn't snoozed
    /// (`snoozes`), and on a Mac before 0.38, which doesn't know what wakes it sooner.
    pub fn auto_snooze(&self, key: String, clock: SnoozeClock) -> Option<AutoSnooze> {
        let (device, own) = split_remote(&key)?;
        self.client.with_feeds(|feeds| {
            let (d, replica) = feeds.iter().find(|(d, _)| d.short == device || d.key == device)?;
            if !builds_since(&d.app, AUTO_SNOOZE_SINCE) {
                return None;
            }
            // Its own lane's, else where it's listed as a visitor, as the Mac finds its home.
            let listed = |visiting: bool| replica.lanes.iter().find_map(|l| l.sessions.iter().find(|s| s.key == own && s.visitor.is_some() == visiting).map(|s| (l, s)));
            let (lane, s) = listed(false).or_else(|| listed(true))?;
            snoozes(s, &d.app).then(|| snooze::for_session(s, lane.pr.as_ref(), &clock))
        })
    }

    /// What Auto snooze picks for your review of `pr` now (`snooze::for_pr`), first in its Snooze
    /// review menu as on the Mac: one asked of you, open, on a Mac from 0.38.
    pub fn auto_pr_snooze(&self, pr: PrRow, clock: SnoozeClock) -> Option<AutoSnooze> {
        if !pr.review_requested || !pr.open {
            return None;
        }
        let knows = self.client.with_feeds(|feeds| feeds.iter().any(|(d, _)| (d.key == pr.device || d.short == pr.device) && builds_since(&d.app, AUTO_SNOOZE_SINCE)));
        knows.then(|| snooze::for_pr(&pr, &clock))
    }

    /// Quiets sessions, or makes them heard again, on the Macs they're on: a quiet one's turns
    /// don't wait on you, and it comes to you only when it needs you. Macs before 2026-10-09
    /// refuse it.
    pub fn quiet(&self, keys: Vec<String>, quiet: bool) -> Result<(), CoreError> {
        self.sorted(&keys);
        each_mac(&keys, |device, keys| self.client.quiet(device, keys, quiet))
    }

    /// Moves sessions to the top of what waits on you, or back in line with `raised` false, on the
    /// Macs they're on: every queue there and here goes to them first until you take them up. One
    /// whose turn was over and seen waits on you again. Macs before 2026-10-29 refuse it.
    pub fn raise(&self, keys: Vec<String>, raised: bool) -> Result<(), CoreError> {
        self.sorted(&keys);
        each_mac(&keys, |device, keys| self.client.raise(device, keys, raised).map_err(|e| older_mac(e, &self.client, device, "move a session to the top from here")))
    }

    /// Clears that the work of sessions is urgent, on the Macs they're on (`SessionRow::clears_urgent`).
    pub fn clear_urgent(&self, keys: Vec<String>) -> Result<(), CoreError> {
        each_mac(&keys, |device, keys| self.client.urgent(device, keys, false).map_err(|e| older_mac(e, &self.client, device, "clear that a session's work is urgent from here")))
    }

    /// Makes sessions Loud, or takes that off, on the Macs they're on: each goes ahead of the rest every
    /// time it waits on you, there and here, until you say otherwise. A bot's says it of the bot
    /// (`SessionRow::can_be_loud`).
    pub fn loud(&self, keys: Vec<String>, loud: bool) -> Result<(), CoreError> {
        self.sorted(&keys);
        each_mac(&keys, |device, keys| self.client.loud(device, keys, loud).map_err(|e| older_mac(e, &self.client, device, "make a session Loud from here")))
    }

    /// Pins sessions at the top of their Macs' pins, or unpins them.
    pub fn pin(&self, keys: Vec<String>, pinned: bool) -> Result<(), CoreError> {
        each_mac(&keys, |device, keys| self.client.pin(device, keys, pinned))
    }

    /// Puts labels on sessions and takes others off, on the Macs they're on, each by its id there
    /// (a menu's `LabelChoice::by`) or its name: a name a Mac's labels don't have is made one
    /// there, in its next color, as its own picker makes one. Macs before 2026-11-09 refuse it,
    /// and say so.
    pub fn label(&self, keys: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Result<(), CoreError> {
        let add: Vec<String> = add.iter().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
        each_mac(&keys, |device, keys| {
            let params = serde_json::to_value(params::Label { keys: keys.to_vec(), add: add.clone(), remove: remove.clone() }).unwrap_or_default();
            self.client.ask(device, api::SESSION_LABEL, params, ACT_WAIT).map(|_| ()).map_err(|e| older_mac(e, &self.client, device, "label sessions from here"))
        })
    }

    /// The labels a session's menu offers (`label_choices`), checked where it wears them.
    pub fn label_choices(&self, key: String) -> Vec<LabelChoice> {
        let Some((device, own)) = split_remote(&key) else { return vec![] };
        self.client.with_feeds(|feeds| label_choices(&mac_sessions(feeds, &self.kept_archive(), device), own))
    }

    /// Takes away the replies suggested for a session, on its Mac, as the Mac's Dismiss does.
    pub fn dismiss_suggestions(&self, key: String) -> Result<(), CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        let params = serde_json::json!({ "key": own, "replies": [] });
        self.client.ask(device, codealong_peer::api::SESSION_SUGGEST, params, std::time::Duration::from_secs(20)).map(|_| ()).map_err(CoreError::Failed)
    }

    /// Keeps an image on `device` for a prompt to one of its sessions or a session started
    /// there, as a paste into its reply box does: how the prompt refers to it,
    /// `![name](images/<hash>.<ext>)`, which the Mac turns into the agent's way to the image as
    /// the prompt goes. Macs before 2026-10-10 can't.
    pub fn keep_image(&self, device: String, name: String, bytes: Vec<u8>) -> Result<String, CoreError> {
        self.client.keep_image(&device, &name, &bytes).map(|k| k.reference).map_err(|e| CoreError::Failed(older_mac(e, &self.client, &device, "send images from here")))
    }

    /// Keeps any other file on `device` the same way (`api::FILE_KEEP`), under the name it has here:
    /// `[name](files/<hash>/<name>)`. Macs before 0.69 take only images, and say so. Asked for one at a
    /// time for a Mac: each is tens of megabytes on its way.
    pub fn keep_file(&self, device: String, name: String, bytes: Vec<u8>) -> Result<String, CoreError> {
        if let Some(why) = file_too_big(name.clone(), bytes.len() as u64) {
            return Err(CoreError::Failed(why));
        }
        let params = serde_json::to_value(params::Keep { name, data: data_encoding::BASE64.encode(&bytes) }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let kept = self.client.ask(&device, api::FILE_KEEP, params, FILE_WAIT).map_err(|e| CoreError::Failed(older_mac(e, &self.client, &device, "send files from here")))?;
        serde_json::from_value::<api::Kept>(kept).map(|k| k.reference).map_err(|e| CoreError::Failed(e.to_string()))
    }

    /// An image a prompt on `device` refers to (`images/<hash>.<ext>`, `PromptPart::url`): its
    /// bytes, to show.
    pub fn read_image(&self, device: String, path: String) -> Result<Vec<u8>, CoreError> {
        self.client.read_image(&device, &path).map_err(|e| CoreError::Failed(older_mac(e, &self.client, &device, "show images here")))
    }

    /// Archives a session, or brings it back, on the Mac it's on.
    pub fn archive(&self, key: String, archived: bool) -> Result<(), CoreError> {
        self.sorted(std::slice::from_ref(&key));
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        Ok(self.client.archive(device, own, archived)?)
    }

    pub fn unlink(&self, device: String) -> Result<(), CoreError> {
        Ok(self.client.unlink(&device)?)
    }

    /// The GitHub accounts whose PRs are listed as yours, kept here: none leaves it to the rule.
    pub fn set_github_yours(&self, picked: Vec<String>) {
        self.github.lock().unwrap_or_else(|e| e.into_inner()).pick(picked);
    }

    pub fn snapshot(&self) -> Snapshot {
        // Asked before the feeds are read, which holds the client.
        let macs: Vec<String> = self.client.devices().into_iter().map(|d| d.key).collect();
        let takes = |what: fn(&Client, &str) -> bool| -> Vec<String> { macs.iter().filter(|key| what(&self.client, key)).cloned().collect() };
        let (takes_ears, takes_calls, takes_loud) = (takes(Client::takes_ears), takes(Client::takes_calls), takes(Client::takes_loud));
        let (takes_asks, takes_merges) = (takes(Client::takes_asks), takes(Client::takes_merges));
        let notices: Vec<(String, Option<String>)> = self.client.devices().iter().map(|d| (d.key.clone(), notices::why_none(&self.client, d))).collect();
        self.client.with_feeds(|feeds| {
            let now = now_ms();
            // With the archived sessions read, which name what a listed one was started from;
            // what was read of a Mac unlinked since goes.
            let (all, unlinked) = {
                let mut kept = self.kept_archive();
                let unlinked = kept.keep_macs(feeds);
                (session_rows_with(feeds, false, &kept), unlinked)
            };
            if unlinked {
                archive::save_soon(&self.archive);
            }
            let mut devices = Vec::new();
            for (d, replica) in feeds {
                devices.push(DeviceRow {
                    key: d.key.clone(),
                    short: d.short.clone(),
                    name: d.name.clone(),
                    online: d.online,
                    remote_control: d.remote_control,
                    takes_ears: d.remote_control && takes_ears.contains(&d.key),
                    takes_calls: d.remote_control && takes_calls.contains(&d.key),
                    takes_loud: takes_loud.contains(&d.key),
                    takes_asks: takes_asks.contains(&d.key),
                    takes_merges: takes_merges.contains(&d.key),
                    not_apart: not_apart(d),
                    notices_missing: notices.iter().find(|(key, _)| *key == d.key).and_then(|(_, why)| why.clone()),
                    last_seen: d.last_seen,
                    linked_back: d.linked_back,
                    current: fed_since_connected(d),
                    loading: d.loading,
                    sessions: all.iter().filter(|s| s.device == d.key && in_inbox(s, now) && !s.unattended).count() as u32,
                    load: machine_load(replica.device.load.as_ref(), fed_since_connected(d)),
                    accounts: signin::accounts_of(replica),
                    sign_in_blocked: signin::sign_in_blocked(d),
                });
            }
            let mut sessions: Vec<SessionRow> = all.into_iter().filter(|s| in_inbox(s, now)).collect();
            sessions.sort_by(inbox_order);
            let you = self.you(feeds);
            let prs = quick::all_prs(feeds, &you);
            let projects = session_projects(feeds, &prs);
            let pr_projects = lists::pr_projects(&prs, now);
            Snapshot { devices, sessions, prs, projects, todo_project_version: todos::project_version(feeds), due: todos::due_rows(feeds), queue_order: queue::queue_order(feeds), pr_projects, github: you.accounts }
        })
    }

    /// The rows of the sessions `keys` that the Macs have, archived ones too: a search finds
    /// sessions the snapshot's list leaves out (older ones, ones in worktrees in no project, and
    /// archived ones when it's asked to), and a page opened from there shows one of them.
    ///
    /// A Mac that keeps its archived sessions off its feed is asked for the ones it doesn't list,
    /// and Swift is told when it answers, so this is asked again (`archive`).
    pub fn sessions(&self, keys: Vec<String>) -> Vec<SessionRow> {
        if keys.is_empty() {
            return Vec::new();
        }
        self.ask_archived(&keys);
        self.client.with_feeds(|feeds| session_rows_with(feeds, true, &self.kept_archive()).into_iter().filter(|r| keys.contains(&r.key)).collect())
    }

    /// The session a link to one names (`codealong://session/<name>`, as an agent writes one), by
    /// its key here; None for any other link, and when it names none or more than one. `on` is
    /// the Mac (`DeviceRow::key`) whose conversation has the link: a key there is that Mac's own,
    /// written without the `@<short>:` it has here, so only its sessions are named, unless it's
    /// written with one. Without `on` (a link opened from elsewhere), any Mac's.
    ///
    /// A link that names a session by its whole key, on a Mac that keeps its archived sessions off
    /// its feed and doesn't list it, has that Mac asked for it: Swift is told when it answers.
    ///
    /// A link to a bot (`codealong://bot/<slug>`) names the session it keeps going now on that Mac
    /// (`bot_session_in`), none where that Mac isn't linked, and on any Mac without `on` where only
    /// one bot fits. One on a PR's page goes by the PR's Mac; one in a conversation by `bot_named`,
    /// which takes the Mac from the conversation's own session.
    pub fn session_named(&self, url: String, on: Option<String>) -> Option<String> {
        if let Some(bot) = md::bot_link_name(&url) {
            return self.client.with_feeds(|feeds| match on {
                Some(key) => feeds.iter().find(|(d, _)| d.key == key).and_then(|(d, _)| bot_session_in(feeds, &bot, Some(&d.short))),
                None => bot_session_in(feeds, &bot, None),
            });
        }
        let name = md::session_link_name(&url)?;
        let (named, wanted) = self.client.with_feeds(|feeds| {
            let Some(short) = link_mac(feeds, on.as_deref(), &name) else { return (None, Vec::new()) };
            let named = session_named_in(&session_rows_with(feeds, true, &self.kept_archive()), &name, short.as_deref());
            (named, archived_link_keys(feeds, &name, short.as_deref()))
        });
        if named.is_none() {
            self.ask_archived(&wanted);
        }
        named
    }

    /// The session a link to a bot (`codealong://bot/<slug>`) in the conversation of `page` (a
    /// session's key here) names: the one that bot keeps going on that session's Mac, as the Mac
    /// reads a link to a bot in another Mac's conversation (`bot_session_in`), never another Mac's,
    /// whether or not the list has `page` now. None for any other link, and when it names none.
    pub fn bot_named(&self, url: String, page: String) -> Option<String> {
        let bot = md::bot_link_name(&url)?;
        let (short, _) = split_remote(&page)?;
        self.client.with_feeds(|feeds| bot_session_in(feeds, &bot, Some(short)))
    }

    /// Asks the Macs that keep archived sessions off their feeds for the ones the pages `keys`
    /// show name (`ask_archived`), for pages of sessions the list has, whose rows come with it:
    /// what each was started from, helps or moved to. Swift is told when they come.
    pub fn read_archived(&self, keys: Vec<String>) {
        self.ask_archived(&keys);
    }

    /// Whether a Mac is being asked for the session a link names (`session_named` asks a Mac that
    /// keeps its archived sessions off its feed for one it doesn't list): it can be named once
    /// that Mac answers, and Swift is told when it does.
    pub fn session_named_asked(&self, url: String, on: Option<String>) -> bool {
        let Some(name) = md::session_link_name(&url) else { return false };
        self.client.with_feeds(|feeds| {
            let Some(short) = link_mac(feeds, on.as_deref(), &name) else { return false };
            self.kept_archive().asking_for(feeds, &archived_link_keys(feeds, &name, short.as_deref()))
        })
    }

    /// Whether the last ask of a Mac for the session a link names went unanswered
    /// (`session_named_asked`), as against its saying it has none.
    pub fn session_named_failed(&self, url: String, on: Option<String>) -> bool {
        let Some(name) = md::session_link_name(&url) else { return false };
        self.client.with_feeds(|feeds| {
            let Some(short) = link_mac(feeds, on.as_deref(), &name) else { return false };
            self.kept_archive().failed_for(feeds, &archived_link_keys(feeds, &name, short.as_deref()))
        })
    }

    /// The sound due for what came to wait on you since the last time this was asked, if any,
    /// of the kinds `on` (`sounds`): asked each time `Listener::changed` says something's new,
    /// sounds on or not, so what came while they were off isn't news later. With none on, as
    /// while the app is behind another, nothing comes due, so nothing holds back the next sound.
    pub fn sound(&self, on: Vec<Sound>) -> Option<Sound> {
        let now = now_ms();
        self.client.with_feeds(|feeds| {
            let devices: Vec<(codealong_peer::client::Device, i64)> = feeds.iter().map(|(d, r)| (d.clone(), r.generated_at)).collect();
            let rows = all_rows(feeds);
            // Any session listening on a Mac, listed or not (an archived one, one in no project).
            let listening: std::collections::HashSet<String> = feeds.iter().filter(|(_, r)| r.lanes.iter().any(|l| l.sessions.iter().any(|s| s.listening))).map(|(d, _)| d.key.clone()).collect();
            self.chimer.lock().unwrap_or_else(|e| e.into_inner()).due(&devices, &rows, &listening, now, &on)
        })
    }
}

impl Core {
    /// Sessions sorted here just now, which coming to wait on you then is no news (`sounds`).
    fn sorted(&self, keys: &[String]) {
        self.chimer.lock().unwrap_or_else(|e| e.into_inner()).sorted(keys, now_ms());
    }

    /// Who's who on GitHub in `feeds` (`github`).
    fn you(&self, feeds: &Feeds) -> github::You {
        self.github.lock().unwrap_or_else(|e| e.into_inner()).read(feeds)
    }
}

/// Does `act` once for each Mac the sessions `keys` are on, with their keys there; says the first
/// thing that went wrong, if anything did.
fn each_mac(keys: &[String], act: impl Fn(&str, &[String]) -> std::result::Result<(), String>) -> Result<(), CoreError> {
    let mut by_device: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for k in keys {
        if let Some((device, own)) = split_remote(k) {
            by_device.entry(device.to_string()).or_default().push(own.to_string());
        }
    }
    let mut failed = None;
    for (device, keys) in by_device {
        if let Err(why) = act(&device, &keys) {
            failed.get_or_insert(why);
        }
    }
    failed.map_or(Ok(()), |why| Err(CoreError::Failed(why)))
}

/// Where this week starts on the phone's calendar (`set_week_start`), as the Mac's days.ts
/// `weekStart` has it: midnight six days before today, where its Last 7 days heading starts.
static WEEK_START: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Tells the core where this week starts on the phone's calendar: midnight six days before today
/// (`week_start`). Swift says it as the app comes forward and as the day changes, since the core
/// has no calendar of its own (as with `SnoozeClock`).
#[uniffi::export]
pub fn set_week_start(at: i64) {
    WEEK_START.store(at, std::sync::atomic::Ordering::Relaxed);
}

/// Where this week starts (`set_week_start`): before Swift has said, or once what it said is more
/// than eight days old (seven, and a clock change's hour), seven days before `now`, which is at
/// most a day out.
fn week_start(now: i64) -> i64 {
    const DAY: i64 = 24 * 3_600_000;
    let said = WEEK_START.load(std::sync::atomic::Ordering::Relaxed);
    if said > now - 8 * DAY && said <= now { said } else { now - 7 * DAY }
}

/// What Mark as done keeps of a Done session, for the chip beside its row: how long until it goes,
/// or, past that, that its worktree is kept still (the Mac's LaneRow.tsx `DoneChip`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct DoneKeptChip {
    /// When what was made for it goes, while that's to come: the chip says how long until. None
    /// past it, while its worktree waits to go or something keeps it: the chip says Kept.
    pub until: Option<i64>,
    /// What the chip means, as its Mac's tooltip says it, with `{until:<ms>}` for the time to come,
    /// said as the chip rounds it (Clock.swift): "Done: what was made for it goes {until:…}, so
    /// until then it can come back as it was. Then it's cleaned up and archived."
    pub says: String,
}

/// Whether an archived session is Done rather than Archived, and what's kept of it
/// (`SessionRow::done`, `kept`). From a Mac of 0.54 or later (`knows_kept`), as its board says
/// (board/done.rs `is_done`, which lanes.ts `isDone` mirrors): marked done, within its days or
/// while the worktree made for it waits to go. One before kept no such record, and its own windows
/// called a session archived since this week began Recently done (lanes.ts `doneThisWeek` then),
/// which the phone goes on showing for its sessions as it did.
fn done_stage(s: &Session, knows_kept: bool, week_start: i64, now: i64) -> (bool, Option<DoneKeptChip>) {
    if !s.archived {
        return (false, None);
    }
    if !knows_kept {
        return (s.last_activity >= week_start, None);
    }
    let Some(d) = s.done.as_ref().filter(|d| d.waits || now < d.until) else { return (false, None) };
    let within = now < d.until;
    let says = if within {
        format!("Done: what was made for it goes {{until:{}}}, so until then it can come back as it was. Then it\u{2019}s cleaned up and archived.", d.until)
    } else if let Some(held) = &d.held {
        format!("Done: its worktree is kept ({held}). It\u{2019}s cleaned up and archived once nothing keeps it.")
    } else {
        "Done: its worktree goes at the next cleanup, unless something in it would be lost.".to_string()
    };
    (true, Some(DoneKeptChip { until: within.then_some(d.until), says }))
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

type Feed<'a> = (codealong_peer::client::Device, &'a codealong_peer::feed::Replica);
type Feeds<'a> = [Feed<'a>];

/// The Mac a link to a session (`name`, as the link writes it) in a conversation of the Mac `on`
/// (`DeviceRow::key`) is read on, by its short id: none for any Mac without `on`, and nothing at
/// all where `on` isn't linked now (unlinked while its page was open, say), as what it names is
/// that Mac's, never another's of the same name. One written with its Mac (`@<short>:…`) names it
/// itself.
pub(crate) fn link_mac(feeds: &Feeds, on: Option<&str>, name: &str) -> Option<Option<String>> {
    let Some(key) = on else { return Some(None) };
    match feeds.iter().find(|(d, _)| d.key == key) {
        Some((d, _)) => Some(Some(d.short.clone())),
        None if name.starts_with('@') => Some(None),
        None => None,
    }
}

/// The session `name` names among `rows`, as the Mac's command names one (codealongLinks.ts
/// `sessionNamed`, cli.rs `named`): the one whose key or id it is, else the only one whose key or
/// id starts with it. One written with its Mac (`@<short>:…`) is named among every Mac's; else,
/// with `on` (a Mac's short id), among that Mac's alone, and without it among every Mac's, each
/// key as its own Mac writes it.
pub(crate) fn session_named_in(rows: &[SessionRow], name: &str, on: Option<&str>) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    // A key as its own Mac writes it: without the `@<short>:` it has here.
    let own = |key: &str| -> String {
        match key.strip_prefix('@').and_then(|k| k.split_once(':')) {
            Some((_, rest)) if !name.starts_with('@') => rest.to_string(),
            _ => key.to_string(),
        }
    };
    let mine: Vec<&SessionRow> = match on {
        Some(short) if !name.starts_with('@') => rows.iter().filter(|r| r.key.starts_with(&format!("@{short}:"))).collect(),
        _ => rows.iter().collect(),
    };
    if let Some(r) = mine.iter().find(|r| own(&r.key) == name || r.id == name) {
        return Some(r.key.clone());
    }
    let mut hits = mine.iter().filter(|r| r.id.starts_with(name) || own(&r.key).starts_with(name));
    let hit = hits.next()?;
    hits.next().is_none().then(|| hit.key.clone())
}

/// The session the bot `name` names keeps going, by its key here (the Mac's codealongLinks.ts
/// `remoteBotSession`, which reads a link to a bot in a conversation from another Mac so): among
/// the sessions on the Mac `on` (a short id), or every Mac's without one, that are a bot's and
/// aren't archived, those of the bot whose id or slug it is, else whose id or slug starts with it,
/// else whose name it is, ignoring case. Of those, the one it keeps going now, where it has one; a
/// name that fits more than one bot names none.
pub(crate) fn bot_session_in(feeds: &Feeds, name: &str, on: Option<&str>) -> Option<String> {
    let raw = name.trim();
    let stripped = match raw.get(..4) {
        Some(head) if head.eq_ignore_ascii_case("bot:") => &raw[4..],
        _ => raw,
    };
    if stripped.is_empty() {
        return None;
    }
    let low = stripped.to_lowercase();
    let bots: Vec<(String, &codealong_peer::model::SessionBot)> = feeds
        .iter()
        .filter(|(d, _)| on.is_none_or(|s| s == d.short))
        .flat_map(|(d, r)| r.lanes.iter().flat_map(|l| l.sessions.iter()).filter(|s| !s.archived && s.visitor.is_none()).filter_map(|s| s.bot.as_ref().map(|b| (remote_key(&d.short, &s.key), b))))
        .collect();
    let pick = |fits: &dyn Fn(&codealong_peer::model::SessionBot) -> bool| -> Option<String> {
        let all: Vec<&(String, &codealong_peer::model::SessionBot)> = bots.iter().filter(|(_, b)| fits(b)).collect();
        let current: Vec<_> = all.iter().filter(|(_, b)| b.current).copied().collect();
        let pool = if current.is_empty() { all } else { current };
        let ids: std::collections::HashSet<&str> = pool.iter().map(|(_, b)| b.id.as_str()).collect();
        (ids.len() == 1).then(|| pool[0].0.clone())
    };
    pick(&|b| b.id == raw || b.id == stripped || b.slug.to_lowercase() == low)
        .or_else(|| pick(&|b| b.id.starts_with(stripped) || b.slug.to_lowercase().starts_with(&low)))
        .or_else(|| pick(&|b| b.name.trim().to_lowercase() == low))
}

/// Whether the inbox lists a session: what wants you or is running (or waits on its reporting
/// helpers, listed with what's working), what's pinned on its Mac, and the rest for three days
/// after you last prompted them. A pin keeps one however old, as the Mac's Sessions view does.
pub(crate) fn in_inbox(s: &SessionRow, now: i64) -> bool {
    matches!(s.status, Status::Needs | Status::Error | Status::Working | Status::Unread) || s.waits_on_helpers || s.pinned.is_some() || now - s.last_prompt_at <= RECENT_MS
}

/// Whether Codealong can name `s` where its harness keeps names (the Mac's harness.ts `renames`,
/// harness.rs `rename`): Cursor and Aside keep none, and Codex none for an archived thread.
fn renames(s: &Session) -> bool {
    match s.harness {
        Harness::Claude | Harness::Opencode | Harness::Antigravity => true,
        Harness::Codex => !s.archived,
        Harness::Cursor | Harness::Aside => false,
    }
}

/// What Rename… asks of a session (the Mac's RenameDialog.tsx).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct RenameAsk {
    pub title: String,
    /// What it's called now, to change: left as it is, nothing's asked of its Mac.
    pub called: String,
    pub says: String,
    /// It names its bot, and it with it.
    pub bot: bool,
}

/// `RenameAsk` of `s`: the session a bot keeps going is named with its bot, by the bot's own name,
/// where its Mac takes that from a phone (`names_bots`: from 0.60, with remote control on, as every
/// other change to a bot asks). Its harness needn't keep a name for that.
fn rename_ask(s: &Session, names_bots: bool) -> Option<RenameAsk> {
    let kept = renames(s).then_some("Its harness keeps the name, so it shows there too.");
    match s.bot.as_ref().filter(|b| names_bots && b.current && !s.archived) {
        Some(b) => {
            let with = format!("Its session is named with it, and it stays bot:{} in a command.", b.slug);
            Some(RenameAsk { title: "Rename bot".into(), called: b.name.clone(), says: std::iter::once(with.as_str()).chain(kept).collect::<Vec<_>>().join(" "), bot: true })
        }
        None => Some(RenameAsk { title: "Rename".into(), called: s.name.clone().unwrap_or_else(|| s.title.clone()), says: kept?.into(), bot: false }),
    }
}

/// Where to answer what `s` asks on `mac` when it can't be answered from here (SessionReply.tsx
/// `remoteAnswerWhere`): the app its Mac's config has it run in, else the one it's in (harness.ts
/// `HARNESS_APP`), else the terminal its Mac
/// says it runs in; just the Mac for one Codealong runs, or one in no terminal its Mac names.
fn answer_where(s: &Session, mac: &str) -> String {
    let place = if s.hosted {
        None
    } else if let Some(app) = &s.host_app {
        Some(app.name.as_str())
    } else if s.surface == codealong_peer::model::Surface::App {
        Some(match s.harness {
            Harness::Claude => "Claude app",
            Harness::Codex => "Codex",
            Harness::Opencode => "OpenCode",
            Harness::Antigravity => "Antigravity",
            Harness::Cursor => "Cursor",
            Harness::Aside => "Aside",
        })
    } else {
        s.terminal.as_deref().filter(|t| !t.trim().is_empty())
    };
    match place {
        Some(place) => format!("Answer in {place} on {mac}"),
        None => format!("Answer on {mac}"),
    }
}

/// What a Send to suggestion row says sending to `s` does (the Mac's route.ts `suggestionWords`):
/// resumed on its Mac when not running (the phone always asks its Mac to resume it, rather than
/// opening a local terminal or app), queued while working or stuck mid-turn (using `!left_running()`
/// as `turn_running` does, so a stalled session waiting on background work isn't called stuck), sent
/// as a message from another session in the Claude app, else its next message.
fn send_why(s: &Session, status: Status) -> String {
    if !s.live {
        "It isn\u{2019}t running: its Mac resumes it with this prompt."
    } else if status == Status::Working {
        "It\u{2019}s working, so this waits for its turn to end."
    } else if s.stalled_since.is_some() && !s.left_running() {
        "It looks stuck, so this waits for the step it\u{2019}s stuck on to end."
    } else if s.harness == Harness::Claude && s.surface == codealong_peer::model::Surface::App {
        "It gets this as a message from another session, in the Claude app."
    } else {
        "It gets this as its next message."
    }
    .to_string()
}

/// Every session on the linked Macs once, archived ones left out, in the projects the Macs line
/// up; unsorted.
pub(crate) fn all_rows(feeds: &Feeds) -> Vec<SessionRow> {
    session_rows(feeds, false)
}

/// Sessions includes worktrees outside the Mac's board, without reading archived conversations.
pub(crate) fn unarchived_rows(feeds: &Feeds) -> Vec<SessionRow> {
    session_rows_for(feeds, RowScope::Sessions, &archive::Archive::default(), None)
}

enum RowScope {
    Inbox,
    Sessions,
    Every,
}

/// Every session on the linked Macs once, as `all_rows` has them, then with `every` the ones it
/// leaves out too (archived ones, and those in worktrees in no project), as the Mac's search finds
/// them: for a search, and a page opened from one. Those come after, as they are, counting no runs.
pub(crate) fn session_rows(feeds: &Feeds, every: bool) -> Vec<SessionRow> {
    session_rows_with(feeds, every, &archive::Archive::default())
}

/// The keys a link's session name (`name`) could be, as a whole key, on the Macs that keep their
/// archived sessions off their feeds: on the one it's written with (`@<short>:…`), else on `on`
/// (a Mac's short id), else on any. None for a name that isn't a whole key (`harness:account:id`).
/// The sessions on the Mac `device` (its short id or key) as the phone knows them: what its feed
/// lists, then the archived ones read from it (`archive`), when it keeps those off its feed.
fn mac_sessions<'a>(feeds: &'a Feeds, archived: &'a archive::Archive, device: &str) -> Vec<&'a Session> {
    feeds
        .iter()
        .filter(|(d, _)| d.short == device || d.key == device)
        .flat_map(|(d, r)| {
            let kept = if archive::has_archived(r) { archived.of(&d.key) } else { Vec::new() };
            r.lanes.iter().flat_map(|l| l.sessions.iter()).chain(kept.into_iter().map(|e| &e.session))
        })
        .collect()
}

fn archived_link_keys(feeds: &Feeds, name: &str, on: Option<&str>) -> Vec<String> {
    if split_remote(name).is_some() {
        return vec![name.to_string()];
    }
    if name.split(':').count() < 3 {
        return Vec::new();
    }
    feeds.iter().filter(|(d, r)| r.archived_on_demand && on.is_none_or(|s| s == d.short)).map(|(d, _)| remote_key(&d.short, name)).collect()
}

/// `session_rows`, with `every` the archived sessions read from Macs that keep them off their
/// feeds (`archived`) too, after the ones their feeds list, each in the worktree its Mac lists
/// (else as its Mac sent it). Without `every` they're read only for what names them: where a
/// session moved, and what it was started from.
pub(crate) fn session_rows_with(feeds: &Feeds, every: bool, archived: &archive::Archive) -> Vec<SessionRow> {
    session_rows_for(feeds, if every { RowScope::Every } else { RowScope::Inbox }, archived, None)
}

/// `session_rows_with`, for `search`: once it's answered, the archived sessions other searches
/// found are left out (`Archive::of_for`).
fn session_rows_for(feeds: &Feeds, scope: RowScope, archived: &archive::Archive, search: Option<&archive::Search>) -> Vec<SessionRow> {
    let now = now_ms();
    let week_start = week_start(now);
    let projects = Projects::of_feeds(feeds);
    let parents = Parents::of(feeds);
    let open_prs = session_prs::OpenPrs::of(feeds.iter().map(|(_, r)| *r));
    let mut sessions = Vec::new();
    let mut unlisted = Vec::new();
    for feed in feeds {
        let (d, replica) = feed;
        // A Mac gone back to a build that lists its archived sessions, or with none left,
        // says what it has itself.
        let kept: Vec<&archive::Entry> = if archive::has_archived(replica) { archived.of_for(&d.key, d.online, search) } else { Vec::new() };
        // What the feed lists goes over what was read of it before.
        let by_key: std::collections::HashMap<&str, &Session> = kept.iter().map(|e| &e.session).chain(replica.lanes.iter().flat_map(|l| l.sessions.iter())).map(|s| (s.key.as_str(), s)).collect();
        // By the feed these lanes came in, not the Mac as it's connected now: lanes kept from
        // before it updated, or read by a build of this app that dropped the field, say nothing
        // of moves.
        let said = builds_since(&replica.device.app, MOVED_TO_SINCE) && replica.reads >= MOVED_TO_READS;
        let moved = moved_targets(&by_key, said);
        // The sessions a held message from another names, as its card links them: this Mac's.
        let named = |key: &str| by_key.get(key).map(|s| s.title.clone());
        // Whether its accounts can be signed in there from here now (`signin`).
        let signs_in_here = signin::sign_in_blocked(d).is_none();
        let mut account_limits = limits::Board::new(&replica.lanes, &replica.usage, now);
        let linked = session_prs::SessionPrs::of(&replica.prs, &open_prs);
        let mut seen = std::collections::HashSet::new();
        // A session shows under every lane it worked in; its own lane lists it without a
        // visitor note, so that one goes first.
        let mut all: Vec<(&Lane, &Session)> = replica.lanes.iter().flat_map(|l| l.sessions.iter().map(move |s| (l, s))).collect();
        all.sort_by_key(|(_, s)| s.visitor.is_some());
        all.extend(kept.iter().map(|e| (replica.lanes.iter().find(|l| l.id == e.lane.id).unwrap_or(&e.lane), &e.session)));
        for (lane, s) in all {
            if !seen.insert(s.key.as_str()) {
                continue;
            }
            // The queue follows the Mac's board. Sessions also lists worktrees in no project.
            let project = projects.lane(lane);
            let hidden = lane.hidden && project.is_none() && !matches!(s.status, PeerStatus::Needs | PeerStatus::Error) && s.pin.is_none();
            let listed = !s.archived && (!hidden || matches!(scope, RowScope::Sessions));
            if !listed && !matches!(scope, RowScope::Every) {
                continue;
            }
            let status: Status = s.status.into();
            let snoozed_now = s.snoozed_until.is_some_and(|t| t > now);
            let snoozed_until = s.snoozed_until.filter(|_| snoozed_now && status != Status::Working);
            let aside = s.aside.is_some() && status == Status::Needs;
            let reading = s.reading.is_some() && status == Status::Unread;
            let helpers = helpers_waited_on(s);
            // It paged you with its turn still going: listed with what needs you, since then.
            let paged_at = s.paged.as_ref().filter(|_| s.paged_midturn()).map(|p| p.at);
            // Or its bot asked you something and works on: with what needs you too, since the latest.
            let waits_midturn = s.midturn_wait();
            let raised = s.raised.as_ref().map(|r| Raised::of(r, r.by.as_deref().and_then(|k| raiser(feeds, feed, &by_key, k)), &s.key));
            let (done, kept) = done_stage(s, builds_since(&d.app, DONE_KEPT_SINCE), week_start, now);
            // Signed out, its account is signed in from beside that, where its Mac can for the phone.
            let sign_in = s
                .signed_out
                .as_ref()
                .filter(|_| status != Status::Working && signs_in_here)
                .and_then(|_| replica.usage.iter().find(|u| u.account == s.account && signin::signs_in_elsewhere(u.harness)))
                .map(signin::account_of);
            // Listed with what's working (lanes.ts `listedStatus`), its time is how long it has
            // worked on what you last asked, which its detail no longer leads with; waiting on its
            // helpers, how long since the earliest began (`workingSince`).
            let working_since = match helpers {
                _ if waits_midturn.is_some() => None,
                Some(w) => Some(w.since).filter(|t| *t > 0),
                None => s.status_since.map(|t| t.max(s.last_prompt_at)).filter(|_| status == Status::Working || aside || reading),
            };
            let (place, place_across) = place_words(lane, project.as_deref().unwrap_or(&lane.project));
            // On its worktree's branch, or its record names none.
            let on_branch = s.branch.as_deref().is_none_or(|b| lane.branch.as_deref() == Some(b));
            let talk = peer_talk(&s.peers, &d.short, |k| by_key.get(k).map(|f| f.title.clone()));
            // The end of any chain of moves, as the row's chip has it, so both go to one copy.
            let goes_on_as = s.moved_to.as_deref().and_then(|k| by_key.get(k)).filter(|to| to.key != s.key).map(|&to| MovedTo::of(&d.short, moved.get(s.key.as_str()).copied().filter(|_| said).unwrap_or(to)));
            let row = SessionRow {
                key: remote_key(&d.short, &s.key),
                device: d.key.clone(),
                device_name: d.name.clone(),
                device_online: d.online,
                title: s.title.clone(),
                headline: s.headline.clone(),
                detail: s.detail.clone(),
                list_detail: if let Some(asks) = bots::wants(s, &replica.bots) { Some(asks) } else if working_since.is_some() { without_working_for(s.detail.as_deref()) } else { s.detail.clone() },
                status,
                stalled: s.stalled_since.is_some(),
                harness: s.harness.word().to_string(),
                account: s.account.clone(),
                project: project.unwrap_or_else(|| lane.project.clone()),
                repo: lane.repo.clone(),
                worktree: lane.callsign.clone(),
                place,
                place_across,
                worktree_id: lane.id.clone(),
                pinned: s.pin,
                branch: s.branch.clone().or_else(|| lane.branch.clone()),
                last_prompt_at: s.last_prompt_at,
                last_activity: s.last_activity,
                status_since: waits_midturn.or(s.status_since),
                since: working_since.or(waits_midturn).or(s.status_since).unwrap_or(s.last_activity),
                waits_on_helpers: helpers.is_some(),
                at_work: working_since.is_some(),
                hosted: s.hosted,
                section: if waits_midturn.is_some() { InboxSection::NeedsYou } else { section(status, snoozed_until, aside || reading || helpers.is_some()) },
                snoozed_until,
                snoozed_for_room: s.snoozed_for_room && snoozed_until.is_some(),
                snoozed: snoozed_now,
                snoozed_wake: snoozed_now.then(|| s.snoozed_wake.map(SnoozeWake::from).or(s.snoozed_for_room.then_some(SnoozeWake::Room))).flatten(),
                started_at: s.started_at,
                live: s.live,
                in_app: s.surface == codealong_peer::model::Surface::App,
                answer_where: answer_where(s, &d.name),
                send_why: send_why(s, status),
                asks: s.asks,
                pr: lane.pr.as_ref().map(|p| format!("#{} {}", p.number, p.title)),
                // Keyed as the PRs listed key a worktree's (quick.rs `all_prs`), so its page is found.
                worktree_pr: lane.pr.as_ref().map(|p| WorktreePr { key: quick::pr_key(&p.url, &format!("{}#{}", lane.repo_slug.as_deref().unwrap_or(&lane.repo), p.number)), number: p.number, url: p.url.clone(), its: on_branch }),
                prs: linked.page(&s.key, lane, on_branch),
                row_prs: linked.row(&s.key, lane),
                prs_in_worktree: linked.row_in_worktree(&s.key, lane),
                seenable: status == Status::Unread || s.asks || paged_at.is_some() || (status == Status::Error && s.cut_off.is_some()),
                unreadable: !s.asks && !s.archived && matches!(status, Status::Idle | Status::Stopped),
                // Macs before 2026-09-29 don't say, and stop only the sessions Codealong runs.
                stoppable: s.stoppable || (s.hosted && status == Status::Working),
                steerable: s.steerable,
                model: s.model.clone(),
                effort: s.effort.clone(),
                mode: s.mode.as_ref().map(ModeChoice::from),
                modes: s.modes.iter().map(ModeChoice::from).collect(),
                accepts_all: s.accept_all,
                takes_accept_all: takes_accept_all(s, &d.app),
                queued: s.queued.iter().map(|m| HeldMessage::of(m, &named)).collect(),
                unqueues: s.steerable || s.hosted,
                returned: s.returned_queued.iter().map(|m| HeldMessage { id: m.id.clone(), at: m.at, text: m.text.clone(), words: held_words(&m.text), not_yours: None }).collect(),
                queued_at: s.queued_at,
                flagged: blocked::flagged(s, status, &d.app),
                blocked: blocked::turn(s, status),
                blocked_replies: blocked::replies(s),
                incognito: s.incognito.is_some(),
                cut_off: s.cut_off.filter(|_| status != Status::Working).map(|_| CUT_OFF.to_string()),
                carries_on: s.hosted && s.cut_off.is_some() && status != Status::Working && !s.live && s.moved_to.is_none() && builds_since(&d.app, CARRIES_ON_SINCE),
                mid_turn: status == Status::Working || (s.stalled_since.is_some() && !s.left_running()),
                remote_control: s.remote_control.as_deref().filter(|_| s.live).map(remote_control_url),
                edits: forks::copies(s.harness),
                fork: forks::session_fork(&d.app, s),
                sides: matches!(s.harness, Harness::Claude | Harness::Codex | Harness::Antigravity),
                rename: rename_ask(s, d.remote_control && builds_since(&d.app, BOT_NAMED_SINCE)),
                host_app: s.host_app.as_ref().map(|a| a.name.clone()),
                origin: origin_of(s, &by_key, &d.short, &parents),
                // Where its Mac says where it went, that copy; else, from a Mac that says nothing
                // of moves, as its lineage reads, as that Mac's row's chip does. So the menu and
                // the line in place of its box go to one. A headless run's row has no chip where
                // its Mac says, as the Mac's `movedTargets` skips it, though its page has the line.
                moved_to: goes_on_as.clone().filter(|_| !(said && s.headless)).or_else(|| moved.get(s.key.as_str()).map(|to| MovedTo::of(&d.short, to))),
                goes_on_as,
                // One that goes on as its copy takes no new turn here.
                account_limit: account_limits.note(s, status, snoozed_until.is_some()).filter(|_| s.moved_to.is_none()).map(|n| limits::AccountLimitNote { snooze: n.snooze.filter(|_| snoozes(s, &d.app)), ..n }),
                peers: talk.0,
                chatter: talk.1,
                queues_switches: s.hosted && builds_since(&d.app, QUEUES_SWITCHES_SINCE),
                switches_stopped: s.hosted && builds_since(&d.app, SWITCHES_STOPPED_SINCE),
                limit: limit_note(s, status, matches!(s.harness, Harness::Claude) || builds_since(&d.app, MOVES_ANY_SINCE), now),
                api_error: api_error_note(s, status),
                signed_out: signed_out_words(s, status, sign_in.is_some()),
                sign_in,
                quiet: s.bot.as_ref().filter(|b| b.current).map_or(s.quiet, |b| b.heard == codealong_peer::bots::Heard::Quiet),
                quieted: s.quiet,
                unattended: s.unattended(),
                helper_of: parents.parent(&d.short, s),
                helpers: Vec::new(),
                headless: s.headless,
                runs: None,
                // One another app runs takes no reply from here.
                suggestions: s.suggestions.as_ref().filter(|g| !g.replies.is_empty() && s.host_app.is_none()).map(|g| SuggestedReplies { replies: g.replies.clone(), note: g.note.clone(), by: g.by_title.clone() }),
                emblem: s.emblem.as_ref().map(Emblem::from),
                id: s.id.clone(),
                archived: s.archived,
                done,
                kept,
                done_after: done_after::note(s),
                arms_done: done_after::offered(s, &d.app),
                sends_done: done_after::sends_done(s, &d.app),
                ahead: ahead(s, raised.as_ref()),
                out_of_line: raised.as_ref().is_some_and(|r| !matches!(r.kind, RaisedAs::Urgent | RaisedAs::Loud)),
                raised,
                paged_midturn: paged_at.is_some(),
                asked_midturn: paged_at.is_none() && waits_midturn.is_some(),
                calls: talks(s, &d.app, &replica.bots),
                listens: talks(s, &d.app, &replica.bots) && !(s.archived && scheduled::at_a_prompt(s)),
                helps_an_agent: s.helps_an_agent(),
                clears_urgent: s.urgent.is_some() && !s.archived && !s.helps_an_agent(),
                loud: s.is_loud(),
                can_be_loud: !s.archived && !s.helps_an_agent() && s.bot.as_ref().map_or(s.orchestrator.is_none(), |b| b.current),
                labels: s.labels.iter().map(SessionLabel::from).collect(),
                agent_seen: s.agent_seen.as_ref().map(agent_seen_words),
                side_answer: s.side_answer.as_ref().map(|a| SideAnswer { id: a.id.clone(), open: a.open, at: a.at }),
                waits_on: waits_on(s),
                works_on: works_on(s, d.online),
                aside,
                reading,
                finished: finished_words(s, status),
                waits_finished: s.waits_finished(),
                listening: s.listening,
                at_a_prompt: scheduled::at_a_prompt(s),
                schedule_asks: scheduled::only_schedule_asks(s),
                mark: mark_of(s, status, snoozed_until.is_some(), aside, reading, done),
                // Snoozed, working or not, as its Mac has it.
                suggested_snooze: suggested_snooze(s, status == Status::Working, s.snoozed_until.is_some_and(|t| t > now), now, builds_since(&d.app, ROOM_SNOOZE_SINCE)).filter(|_| snoozes(s, &d.app)),
                background: background_commands(s),
                input_asked: input_note(s),
                helper_waits: start_note(s),
                waits_elsewhere: waits_elsewhere(s),
                orchestrator: s.orchestrator.as_ref().map(|o| orchestrator_of(o, |p| projects.orchestrated(&replica.lanes, p))),
                snoozes: snoozes(s, &d.app),
                kept_by_orchestrator: s.orchestrator.is_some() && s.bot.is_none(),
                bot: s.bot.as_ref().map(|b| BotOf::on(b, &d.app)),
                started_by: bots::started_by(s, &by_key, &replica.bots, &d.short),
                held_stamp: s.held_stamp.clone(),
                browser_tabs: s.browser_tabs.iter().map(BrowserTab::from).collect(),
            };
            if listed { sessions.push(row) } else { unlisted.push(row) }
        }
    }
    count_runs(&mut sessions);
    sessions.extend(unlisted);
    sessions
}

/// Each headless run counted on the row of the session it came from, as the Mac's Sessions view
/// counts them (its boardLists.ts `runCounts`), and the ones whose session isn't on a linked
/// Mac's board listed as sessions of their own (its `placeHelpers`): a script in a terminal ran
/// it, its session was archived, or it ended before its Mac saw it running.
fn count_runs(rows: &mut [SessionRow]) {
    let keys: std::collections::HashSet<String> = rows.iter().map(|r| r.key.clone()).collect();
    // How many, how many at work, and how many wait on you.
    let mut runs: std::collections::HashMap<String, (u32, u32, u32)> = std::collections::HashMap::new();
    for r in rows.iter_mut().filter(|r| r.headless) {
        match r.origin.as_ref().map(|o| o.key.clone()).filter(|k| keys.contains(k)) {
            Some(parent) => {
                let c = runs.entry(parent).or_default();
                c.0 += 1;
                // At work as it's listed: one waiting on its own reporting helpers too.
                c.1 += u32::from(r.listed_status() == Status::Working || r.waits_on_helpers);
                c.2 += u32::from(matches!(r.listed_status(), Status::Needs | Status::Error));
            }
            None => r.unattended = false,
        }
    }
    for r in rows.iter_mut() {
        if let Some(&(count, working, waiting)) = runs.get(&r.key) {
            r.runs = runs_words(count, working, waiting);
        }
    }
}

/// What a session's row says of the headless runs its commands started, as the Mac's chip does
/// (LaneRow.tsx `RunsChip`): none while none of them is at work or waits on you (rowSignal.ts
/// `hasActiveRuns`), since one that's done says nothing you need. The Mac's chip turns the color
/// that asks for you while one waits; the words say it here.
fn runs_words(count: u32, working: u32, waiting: u32) -> Option<String> {
    if working == 0 && waiting == 0 {
        return None;
    }
    let mut words = if count == 1 { "1 run".to_string() } else { format!("{count} runs") };
    if working > 0 {
        words += &format!(", {working} at work");
    }
    if waiting > 0 {
        words += &format!(", {waiting} {} on you", if waiting == 1 { "waits" } else { "wait" });
    }
    Some(words)
}

/// What a session's row calls its worktree, in a list of one project and in a list of every
/// project, as the Mac's worktree chip says it on a row (rowSignal.ts `worktreeChipParts`, short,
/// and ProjectSaid.tsx `ProjectPrefix`): a reusable worktree (`Lane::reuse`) by its own name,
/// else its repo, since a worktree made for one piece of work has a made-up name, and a main
/// checkout is its repo's; in a list of every project, after its project, or as the project
/// where the repo has the project's name.
fn place_words(lane: &Lane, project: &str) -> (String, String) {
    let own = lane.origin != codealong_peer::model::Origin::Main && lane.reuse.is_some() && lane.callsign != lane.repo;
    let name = if own { lane.callsign.clone() } else { lane.repo.clone() };
    // As the Mac's `toLowerCase` compares them, past ASCII too.
    let across = if project.is_empty() || name.to_lowercase() == project.to_lowercase() {
        // A repo named as its project is said once, as the project.
        if own || project.is_empty() { name.clone() } else { project.to_string() }
    } else {
        format!("{project} / {name}")
    };
    (name, across)
}

/// A working session's detail without the time it leads with (`{for:<ms>} · …`), which its row's
/// time says (the Mac's rowSignal.ts `stripWorkingFor`); none where nothing else is left.
fn without_working_for(detail: Option<&str>) -> Option<String> {
    let d = detail?;
    let rest = d
        .strip_prefix("{for:")
        .and_then(|r| {
            let end = r.find('}')?;
            let digits = r[..end].strip_prefix('-').unwrap_or(&r[..end]);
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| &r[end + 1..])
        })
        .map(|r| r.strip_prefix(" \u{b7} ").unwrap_or(r));
    match rest {
        Some("") => None,
        Some(r) => Some(r.to_string()),
        None => Some(d.to_string()),
    }
}

/// What a cut-off turn comes to, as the Mac's session header says it (lanes.ts `cutOffWords`).
const CUT_OFF: &str = "Its last turn was cut off partway: what ran it ended (its terminal closed, Codealong or the machine restarted, or it was killed). Resume it, or send it something, to carry on.";

/// The page that opens a session in the Claude app by its Remote Control session (`session_…`),
/// as the Mac's Open in Claude app does with `claude://code/<id>`: on the phone, the web's address
/// for it, which opens the Claude app where it's installed, and claude.ai where it isn't.
fn remote_control_url(id: &str) -> String {
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    format!("https://claude.ai/code/{safe}")
}

/// That an API error ended a session's last turn and nothing has gone on since, as the Mac's
/// session header says it, with Try again beside it (lanes.ts `apiErrorWords`, menus.ts
/// `tryAgain`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct ApiErrorNote {
    /// What ended it, in its harness's words where it said them, and that Codealong carries it on
    /// where it does: for beside the button.
    pub says: String,
    /// The same where there's no button (this device can't act on it there), which ends telling
    /// you to send it something.
    pub says_alone: String,
    /// It couldn't reach its API (the machine slept, the network dropped, the connection was refused),
    /// rather than the API answering with an error.
    pub lost: bool,
    /// The button: "Try again", or "Try now" where its Mac carries it on by itself once the API can
    /// be reached. None for an archived one, which the Mac offers none for.
    pub button: Option<String>,
    /// What the button sends it, as yours, as the Mac's does (menus.ts `TRY_AGAIN`).
    pub message: String,
}

/// What Try again sends a session whose turn an API error ended, as yours (menus.ts `TRY_AGAIN`):
/// it says why, whether or not the harness hands its agent the error.
const TRY_AGAIN: &str = "Your last turn ended on an API error. Try again, carrying on where you left off.";

/// What an API error that ended a session's turn comes to (`ApiErrorNote`), while it isn't
/// working (lanes.ts `endedOnApiError`): `Session::api_error` from Macs since 2026-11-11, which
/// says what went wrong, else `connection_lost`, the only one older Macs send.
fn api_error_note(s: &Session, status: Status) -> Option<ApiErrorNote> {
    if status == Status::Working || (s.api_error.is_none() && s.connection_lost.is_none()) {
        return None;
    }
    let said = s.api_error.as_ref().map(|e| e.said.trim().trim_end_matches(|c: char| c.is_whitespace() || c == '.')).filter(|w| !w.is_empty());
    let what = match said {
        Some(said) => format!("Its last turn ended on an API error: {said}."),
        None => "Its last turn ended because it couldn\u{2019}t reach its API: the machine slept, or the network dropped.".to_string(),
    };
    let continues = s.connection_lost.as_ref().is_some_and(|l| l.continues);
    // One its Mac says moved on as a copy takes nothing sent here, and its Mac carries it on no
    // more: it's only said what ended its turn.
    if s.moved_to.is_some() {
        return Some(ApiErrorNote { says: what.clone(), says_alone: what, lost: s.connection_lost.is_some(), button: None, message: TRY_AGAIN.to_string() });
    }
    let (says, says_alone) = if continues {
        let words = format!("{what} Codealong tells it to carry on once the API can be reached again.");
        (words.clone(), words)
    } else {
        (what.clone(), format!("{what} Send it something to try again."))
    };
    Some(ApiErrorNote {
        says,
        says_alone,
        lost: s.connection_lost.is_some(),
        button: (!s.archived).then(|| if continues { "Try now" } else { "Try again" }.to_string()),
        message: TRY_AGAIN.to_string(),
    })
}

/// What a turn its account's sign-in was turned down for comes to, while it isn't working, as the
/// Mac's session header says it of a session on another Mac (lanes.ts `endedSignedOut`,
/// `signedOutWords`): in its harness's words, and that Codealong carries it on once the account is
/// signed in again where its Mac will, else that it signs in on its Mac, or, `offered` a Sign in…
/// beside it (`SessionRow::sign_in`), that it's sent something once it is.
fn signed_out_words(s: &Session, status: Status, offered: bool) -> Option<String> {
    let out = s.signed_out.as_ref().filter(|_| status != Status::Working)?;
    let said = out.said.trim().trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    let what = if said.is_empty() {
        format!("Its last turn ended because {}\u{2019}s sign-in was turned down.", s.account)
    } else {
        format!("Its last turn ended because {}\u{2019}s sign-in was turned down: {said}.", s.account)
    };
    let then = if out.continues {
        " Codealong tells it to carry on once the account is signed in again, which often comes right by itself in a minute or two."
    } else if offered {
        " Once you\u{2019}ve signed in, send it something to go on."
    } else {
        " Sign in to it on the Mac it runs on, then send it something to go on."
    };
    Some(format!("{what}{then}"))
}

/// That a usage limit stopped a session's last turn and nothing has been said since, as the Mac's
/// session header says it (lanes.ts `limitWords`), with Carry on beside it once the limit has
/// lifted: a tap tells it to carry on, as its Mac does a few minutes after the limit lifts where it
/// will (reconnect.rs), without waiting for that or typing it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct LimitNote {
    /// Which limit, when it lifts and whether another account has room, with `{in:<ms>}` for when
    /// it lifts: for beside the button.
    pub says: String,
    /// The same where there's no button (this device can't act on it there), which ends telling
    /// you to send it something once the limit has lifted.
    pub says_alone: String,
    /// "Carry on", once the limit has lifted; "Carry on now" for the few minutes its Mac waits
    /// before carrying it on by itself (`LIMIT_CARRY_ON_GRACE_MS`), as the Mac's card has it. None
    /// before it lifts, when it would only stop at the limit again, where its harness didn't say
    /// when it lifts, and for an archived one.
    pub button: Option<String>,
    /// What Carry on sends it, as yours: what its Mac sends it once the limit lifts (reconnect.rs
    /// `Why::Limit`).
    pub message: String,
    /// When what it says next changes, while it hasn't yet: as it lifts, and then, where its Mac
    /// carries it on by itself, as those few minutes are up. Its page reads its row again then, so
    /// Carry on comes as it lifts rather than with whatever its Mac next sends, which may be a
    /// while from a quiet one, and the countdown gives way.
    pub changes_at: Option<i64>,
    /// When its turn stopped at the limit, by its Mac's clock: which stop this is, so Carry on
    /// pressed for one isn't taken as pressed for a later one that reads the same.
    pub at: i64,
}

/// What Carry on sends a session its usage limit stopped, once the limit has lifted, as yours: what
/// its Mac tells it then (reconnect.rs `Why::Limit`).
const CARRY_ON_LIMIT: &str = "Your last turn stopped at your account's usage limit, which has lifted now, so carry on where you left off.";

/// How long after a usage limit lifts its Mac waits before telling a session it stopped to carry on
/// (reconnect.rs `LIFTED_GRACE_MS`, lanes.ts `LIMIT_CARRY_ON_GRACE_MS`), so Claude Code's own
/// carrying on goes first.
const LIMIT_CARRY_ON_GRACE_MS: i64 = 3 * 60_000;

/// When its Mac tells a session a usage limit stopped to carry on, where it will
/// (`SessionLimit::continues`) and its harness said when the limit lifts.
fn carries_on_at(limit: &SessionLimit) -> Option<i64> {
    limit.resets_at.filter(|_| limit.continues).map(|t| t + LIMIT_CARRY_ON_GRACE_MS)
}

/// What a usage limit that stopped a session comes to (`LimitNote`), while it isn't working.
/// `moves` says its Mac moves it to another account: any session on a Mac of 0.33 or later, which
/// hands one off to another provider where its own has no account with room (start.rs
/// `limit_moves`), and only Claude Code's on one before (its harness.ts `MOVES_ACCOUNTS`). One its
/// Mac says moved on as a copy (`Session::moved_to`) moves no further, as its Mac offers it no
/// move, and takes nothing sent here, so it's told nothing of room, nor to send it something, and
/// has no Carry on.
fn limit_note(s: &Session, status: Status, moves: bool, now: i64) -> Option<LimitNote> {
    let limit = s.limit.as_ref().filter(|_| status != Status::Working)?;
    let lifted = limit.resets_at.is_some_and(|t| t <= now);
    let moved_on = s.moved_to.is_some();
    let (says, says_alone) = limit_words(&s.account, limit, moves && !moved_on, now);
    let carries_on = carries_on_at(limit).filter(|t| *t > now);
    Some(LimitNote {
        says_alone: if moved_on { says.clone() } else { says_alone },
        says,
        button: (lifted && !s.archived && !moved_on).then(|| if carries_on.is_some() { "Carry on now" } else { "Carry on" }.to_string()),
        message: CARRY_ON_LIMIT.to_string(),
        changes_at: limit.resets_at.filter(|t| *t > now).or(carries_on),
        at: limit.at,
    })
}

/// What a usage limit that stopped a session comes to, as the Mac's session header says it
/// (lanes.ts `limitWords`): which limit, when it lifts, and whether another account has room where
/// its harness `moves` to another account, for beside Carry on and where there's none. A move to
/// that account is made on the Mac, which opens a terminal there.
fn limit_words(account: &str, limit: &SessionLimit, moves: bool, now: i64) -> (String, String) {
    let lifted = limit.resets_at.is_some_and(|t| t <= now);
    let name = limit_name(limit.meter.as_deref());
    let spent = if limit.spend_capped { ", with no extra usage to carry it" } else { "" };
    let then = if limit.continues { ", and Codealong tells it to carry on then" } else { "" };
    let stopped = format!("It stopped at {account}\u{2019}s {name}{spent}.");
    if lifted {
        // Its Mac tells it to carry on a few minutes after it lifts, where it will, which the
        // button doesn't wait for; past that, it's yours to send it something, and beside Carry on
        // that's what to do.
        if let Some(at) = carries_on_at(limit).filter(|t| *t > now) {
            let words = format!("{stopped} It has lifted since: Codealong carries it on {{in:{at}}}.");
            return (words.clone(), words);
        }
        return (format!("{stopped} It has lifted since."), format!("{stopped} It has lifted since: send it something to go on."));
    }
    let when = limit.resets_at.map(|t| format!(" It lifts {{in:{t}}}{then}.")).unwrap_or_default();
    let room = match &limit.move_to {
        _ if !moves => String::new(),
        Some(to) => format!(" {to} has room: move it there on its Mac to go on now."),
        None => " No other account has room.".to_string(),
    };
    let words = format!("{stopped}{when}{room}");
    (words.clone(), words)
}

/// A limit in words, by its meter's key (lanes.ts `limitName`): `session` is the 5-hour limit,
/// `model:Opus` Opus's own week.
pub(crate) fn limit_name(meter: Option<&str>) -> String {
    match meter {
        Some("session") => "5-hour limit".to_string(),
        Some("week") => "weekly limit".to_string(),
        Some(m) if m.starts_with("model:") => format!("weekly {} limit", &m["model:".len()..]),
        _ => "usage limit".to_string(),
    }
}

/// Projects lined up across Macs, as a Mac lines another device's worktrees up with its own
/// (peers.rs, `project_here`): by repo, since a repo is the same everywhere while what each Mac
/// calls its project is its own. A worktree goes into the project a Mac has its repo in (the
/// first Mac that does, in the order they're listed); failing that, into a project of the same
/// name on any Mac, spelled as the first one spells it; failing that, it's in no project. So a
/// worktree its own Mac has in no project shows in another Mac's project of its repo.
struct Projects {
    /// Lowercase `owner/name` to project.
    by_repo: std::collections::HashMap<String, String>,
    names: Vec<String>,
}

impl Projects {
    fn new<'a>(lanes: impl IntoIterator<Item = (&'a str, Vec<String>)>) -> Projects {
        let mut by_repo = std::collections::HashMap::new();
        let mut names: Vec<String> = Vec::new();
        for (project, slugs) in lanes.into_iter().filter(|(p, _)| *p != ELSEWHERE) {
            for slug in slugs {
                by_repo.entry(slug).or_insert_with(|| project.to_string());
            }
            if !names.iter().any(|n| n.eq_ignore_ascii_case(project)) {
                names.push(project.to_string());
            }
        }
        Projects { by_repo, names }
    }

    fn of_feeds(feeds: &[(codealong_peer::client::Device, &codealong_peer::feed::Replica)]) -> Projects {
        Projects::new(feeds.iter().flat_map(|(_, r)| r.lanes.iter()).map(|l| (l.project.as_str(), slugs(l))))
    }

    /// The project a worktree shows in, or none when it's in none on any Mac.
    fn of(&self, project: &str, slugs: &[String]) -> Option<String> {
        slugs.iter().find_map(|s| self.by_repo.get(s)).or_else(|| self.names.iter().find(|n| n.eq_ignore_ascii_case(project))).cloned()
    }

    fn lane(&self, lane: &Lane) -> Option<String> {
        self.of(&lane.project, &slugs(lane))
    }

    /// The project an orchestrator on a Mac whose worktrees are `lanes` keeps watch over, by
    /// that Mac's name for it (`project`), as the list has it: where that Mac's worktrees in it
    /// go here, since what each Mac calls a project is its own; failing that, a project of the
    /// same name; failing that, its own name.
    fn orchestrated(&self, lanes: &[Lane], project: &str) -> String {
        lanes.iter().filter(|l| l.project.eq_ignore_ascii_case(project)).find_map(|l| self.lane(l)).or_else(|| self.of(project, &[])).unwrap_or_else(|| project.to_string())
    }
}

/// What the Mac `short` calls the project this phone lists as `project`: the names its worktrees in
/// it are in there, the same name first, then the latest active, and never those it has in no
/// project, whose settings aren't that project's. The phone's own where it has no other.
pub(crate) fn project_names(feeds: &Feeds, short: &str, project: &str) -> Vec<String> {
    let projects = Projects::of_feeds(feeds);
    let mut lanes: Vec<&Lane> = feeds.iter().filter(|(d, _)| d.short == short).flat_map(|(_, r)| r.lanes.iter()).filter(|l| l.project != ELSEWHERE && projects.lane(l).as_deref() == Some(project)).collect();
    lanes.sort_by_key(|l| (!l.project.eq_ignore_ascii_case(project), std::cmp::Reverse(l.last_activity)));
    let mut names: Vec<String> = Vec::new();
    for l in lanes {
        if !names.contains(&l.project) {
            names.push(l.project.clone());
        }
    }
    if names.is_empty() { vec![project.to_string()] } else { names }
}

/// The projects a bot is of, as the Mac `short` calls them (quickBots.ts `botInProject`): the one it
/// starts in, the one its session is in, and the one that keeps watch over; none for one that keeps
/// watch over all of them. A Mac's own bots are told by its own names, and another's by what the
/// phone lines them up with.
pub(crate) fn bot_projects(feeds: &Feeds, short: &str, bot: &bots::BotRow) -> Option<Vec<String>> {
    let Some((d, replica)) = feeds.iter().find(|(d, _)| d.key == bot.device) else { return Some(Vec::new()) };
    let own = bot.session.as_deref().and_then(split_remote).map(|(_, key)| key);
    let home = replica.lanes.iter().flat_map(|l| l.sessions.iter().map(move |s| (l, s))).find(|(_, s)| own == Some(&s.key) && s.visitor.is_none());
    let mut theirs: Vec<String> = replica.bots.iter().find(|b| b.id == bot.id).and_then(|b| b.project.clone()).into_iter().collect();
    if let Some((lane, session)) = home {
        theirs.extend(Some(lane.project.clone()).filter(|_| !lane.starts_chats));
        if let Some(o) = &session.orchestrator {
            theirs.push(o.project.clone().filter(|p| !p.trim().is_empty())?);
        }
    }
    if d.short == short {
        return Some(theirs);
    }
    let projects = Projects::of_feeds(feeds);
    Some(theirs.iter().flat_map(|p| project_names(feeds, short, &projects.orchestrated(&replica.lanes, p))).collect())
}

/// The pills must also reach projects whose only sessions are older than the inbox keeps, or that
/// have only a PR or a todo in Queue.
fn session_projects(feeds: &Feeds, prs: &[PrRow]) -> Vec<String> {
    let due = todos::due_rows(feeds);
    let projects = Projects::of_feeds(feeds);
    let lanes = feeds.iter().flat_map(|(_, replica)| &replica.lanes)
        .filter(|lane| lane.sessions.iter().any(|s| !s.archived && s.visitor.is_none()))
        .map(|lane| projects.lane(lane).unwrap_or_else(|| lane.project.clone())).collect::<Vec<_>>();
    project_list(lanes.iter().map(String::as_str).chain(prs.iter().filter(|p| (p.waits || p.queued.is_some()) && !p.project.is_empty()).map(|p| p.project.as_str())).chain(due.iter().map(|t| t.project.as_str())))
}

/// Projects by name, each once, with worktrees in no project last.
pub(crate) fn project_list<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = names.map(String::from).collect();
    out.sort_by_key(|n| (n == ELSEWHERE, n.to_lowercase()));
    out.dedup();
    out
}

/// Every name a worktree's repo goes by: its remote's, and the one GitHub gives it now.
fn slugs(lane: &Lane) -> Vec<String> {
    [&lane.repo_slug, &lane.repo_slug_now].into_iter().flatten().map(|s| s.to_lowercase()).collect()
}

/// The inbox section a session goes in: a snoozed one waits apart unless it's running, as on the
/// Mac (SessionsView.tsx `snoozedApart`), and one set aside for its side conversation, whose
/// reply its Mac waits to have read, or whose turn is over while its reporting helpers work, is
/// listed with what's working until that's done (lanes.ts `listedStatus`): `held` says it's one of
/// them (`SessionRow::aside`, `SessionRow::reading`, `SessionRow::waits_on_helpers`).
fn section(status: Status, snoozed_until: Option<i64>, held: bool) -> InboxSection {
    match (status, snoozed_until) {
        (Status::Working, _) => InboxSection::Working,
        (_, Some(_)) => InboxSection::Snoozed,
        (Status::Needs | Status::Unread | Status::Idle | Status::Stopped, None) if held => InboxSection::Working,
        (Status::Needs | Status::Error, None) => InboxSection::NeedsYou,
        (Status::Unread, None) => InboxSection::YourTurn,
        (Status::Idle | Status::Stopped, None) => InboxSection::Recent,
    }
}

/// The inbox's order, the Mac's Sessions view's (SessionsView.tsx `timeSections`): section by
/// section, the ones ahead of the rest first in theirs (`raised_order`), then the finished turns
/// that are only yours to read after the rest (lanes.ts `finishedLast`), then Needs you, Your turn
/// and Working each the longest first (`byStatusTime`), so a new one joins the end and can't keep
/// pushing an old one down, and what waits on you is listed as the queue goes through it
/// (queue.rs `by_place`); snoozed ones the soonest back first; the rest by the one you last sent a
/// prompt. When a row under Working began can move while it stays there: the list holds its place
/// (`Working`).
fn inbox_order(a: &SessionRow, b: &SessionRow) -> std::cmp::Ordering {
    inbox_order_by(a, b, false)
}

/// The inbox's order (`inbox_order`), with Needs you and Your turn the latest first where the queue
/// goes that way (`QueueOrder::newest_first`), as the Mac's Sessions has them then.
pub(crate) fn inbox_order_by(a: &SessionRow, b: &SessionRow, newest_first: bool) -> std::cmp::Ordering {
    let since = status_at;
    let rank = |s: &SessionRow| s.section as u8;
    rank(a)
        .cmp(&rank(b))
        .then_with(|| raised_order(a.raised.as_ref(), b.raised.as_ref()))
        .then_with(|| a.waits_finished.cmp(&b.waits_finished))
        .then_with(|| match a.section {
            InboxSection::NeedsYou | InboxSection::YourTurn if newest_first => since(b).cmp(&since(a)),
            InboxSection::NeedsYou | InboxSection::YourTurn | InboxSection::Working => since(a).cmp(&since(b)),
            InboxSection::Snoozed => a.snoozed_until.cmp(&b.snoozed_until),
            InboxSection::Recent => b.last_prompt_at.cmp(&a.last_prompt_at).then(b.last_activity.cmp(&a.last_activity)),
        })
        .then_with(|| a.key.cmp(&b.key))
}

/// When a session's status began, or when it paged you while its turn goes on
/// (`SessionRow::status_since`), or while it waits on its reporting helpers, when the earliest of
/// them did, as its time says (lanes.ts `statusAt`).
pub(crate) fn status_at(s: &SessionRow) -> i64 {
    if s.waits_on_helpers { s.since } else { s.status_since.unwrap_or(s.last_activity) }
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    You,
    Agent,
    Tool,
    Note,
    /// Another session's message, whole, with who sent it (`Item::from`).
    Peer,
    /// What Codealong sent the session by itself: a review handed back, a PR's news.
    Codealong,
    /// The prompt the session was started with, where you didn't write it (briefs.rs), though its
    /// record has it as yours: its `card` says whose it is.
    Brief,
    /// Your answers to the questions a call asked, where you gave them (the call's result, which
    /// the Mac's conversation shows as a message of yours, its answers row), though the call is
    /// further back than what's been read: `Item::answers` says them.
    Answers,
}

/// One thing said or done in a session. A tool call carries its output once it's in: the Mac
/// records a result as a line of its own, and the conversation puts the two together.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Item {
    /// Unique in the session.
    pub id: String,
    /// A tool call's id as its harness keeps it (`api::Item::id`), which the call the card below
    /// shows shares where both keep the same one (ACP's `toolCallId`): `card_shows` knows the
    /// call's line by it first.
    pub call: Option<String>,
    pub at: i64,
    pub kind: ItemKind,
    /// Prose for you, the agent, notes and messages (Markdown); a one-line label for a tool call.
    pub text: String,
    /// Who sent another session's message: that session's name, where its record says.
    pub from: Option<String>,
    /// A tool call's whole input; on a prompt of yours, a command you ran in the session's shell
    /// (Claude Code's `!`), whose `output` is what it printed.
    pub input: Option<String>,
    pub output: Option<String>,
    /// A call that failed; on a reply of the agent's, the error that ended its turn, which its
    /// harness writes as one (from Macs of 0.61 or later).
    pub failed: bool,
    /// On a tool call, what its line says (steps.rs).
    pub line: Option<steps::CallLine>,
    /// The agent went on from it: it said or ran something once it had what came of it, in its turn
    /// (`gone_on`). A call that failed is on a line of its own until then.
    pub gone_on: bool,
    /// A tool call's result is in, or it says what came of it itself: one that isn't is what the
    /// session runs, or waits on you for, at the conversation's end. Always for what isn't a call.
    pub done: bool,
    /// When a call's result came, where its Mac records it as a line of its own (when you
    /// answered the questions it asked, say); 0 where it didn't, or hasn't.
    pub result_at: i64,
    /// A prompt of yours the session took back before its agent answered, so the agent never saw
    /// it.
    pub withdrawn: bool,
    /// The questions a call asks you, in place of its input, with what you answered once it's in.
    pub questions: Vec<Question>,
    /// An `Answers` item's: what you answered, as you'd have said it, a line a question, in the
    /// order its call asks them, then any answered that it doesn't ask (`answer_lines`).
    pub answers: Vec<AnswerLine>,
    /// A page on the web the call made or opened: an artifact Claude Code published.
    pub link: Option<WebLink>,
    /// The files the call handed you to look at (Claude Code's `SendUserFile`, Antigravity
    /// artifacts) or local files linked in an agent reply's Markdown, on its Mac.
    pub files: Vec<SentFile>,
    /// What the agent said with them.
    pub caption: Option<String>,
    /// It handed you files and that's all there is to it: its files show in its line's place, under
    /// what it said of them (ThreadRows.tsx `presentsFiles`). One still running, gone wrong, or that
    /// made a page too keeps its line, with them under it.
    pub presents: bool,
    /// A prompt of yours that Edit from here can go back to (`Conversation::edit`), as the Mac's
    /// thread had them before 0.58 (SessionThread.tsx `editablePrompts`): one you wrote, not a
    /// command you ran nor one the session took back, with something of the agent's before it,
    /// which there may be above a page that doesn't begin at the session's start. Not one said in
    /// the session this one was copied from, read on back past where the copy starts
    /// (`api::Item::earlier`): its place is in that session's record, not this one's. None where
    /// `fork` is offered, which does it on a Mac of 0.58 or later.
    pub editable: bool,
    /// Fork from here on it, from a Mac of 0.58 or later and a harness that copies from a message
    /// (`forks::message_fork`, `Core::fork_at`).
    pub fork: Option<MessageFork>,
    /// The card a message that's neither yours nor the agent's shows as (`Card`): Codealong's own
    /// and another session's. One the session took back (`withdrawn`) shows whole, saying so.
    pub card: Option<Card>,
    /// Under a command you ran (`input` on a prompt of yours), what came of it as its Mac says,
    /// where it says anything: "Exited with status 1 · Last 2 lines · …", "Printed nothing"
    /// (ThreadRows.tsx `RanCommand`, the result's text). A Mac of 0.47 or later says it of a
    /// command run in its terminal too, which it shows as one you ran (transcript.rs `ran_items`).
    pub ran_note: Option<String>,
    /// Its provider's safety filter blocked a reply here (`api::Item::blocked`, Macs from 0.68): a note
    /// says so where its agent was told to go on, and what's left of a reply it blocked, or the error
    /// that ended the turn, is marked with it. Notes in a row are one line (`RowKind::Blocked`).
    pub blocked: Option<blocked::BlockedReply>,
    /// `output` is the start and end of a longer one its Mac cut for the page
    /// (`api::Item::output_clipped`): where it has the whole, which `Conversation::full_output`
    /// reads. Macs before 2026-12-10 cut it without saying so.
    pub clipped: Option<Clipped>,
}

/// The item in a conversation whose output its Mac cut for the page, by its place there: how its
/// Mac is asked for the whole of it (`api::params::ToolOutput`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Clipped {
    pub cursor: u64,
    pub n: u32,
    /// The record the place is in, as the page was read: the session's whose record it showed
    /// until it wrote its own (`Session::continues`), none for its own. Its Mac reads the place in
    /// the record it has now, so one that has gone on in another since isn't asked.
    pub record: Option<String>,
}

/// The whole of an output its Mac cut for the page, as `Conversation::full_output` reads it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct FullOutput {
    /// What it shows, in pieces of lines (`output_pieces`) for a list to lay out only those in
    /// view: as much as a megabyte is too much to lay out at once.
    pub pieces: Vec<String>,
    /// All of it, as its Mac sent it, for Copy.
    pub output: String,
    /// What to say under it: how big it is, or that it's still only its start and end, the whole
    /// being more than its Mac sends.
    pub note: String,
}

impl FullOutput {
    fn of(said: api::ToolOutput) -> FullOutput {
        let note = if said.clipped {
            "Showing its start and end: the whole is over 1 MB.".to_string()
        } else {
            format!("The whole output · {}", output_size(said.output.chars().count()))
        };
        FullOutput { pieces: output_pieces(&said.output), output: said.output, note }
    }
}

/// How many lines, and characters, a piece of a whole output holds at most (`output_pieces`).
const PIECE_LINES: usize = 200;
const PIECE_CHARS: usize = 16_000;

/// An output as pieces of whole lines, each without the line break that ends its last line,
/// which the next piece's first line follows: up to `PIECE_LINES` lines a piece, fewer where
/// they'd be over `PIECE_CHARS`. A line longer than that is in pieces of its own, each cut after
/// the last character in it that ends a link (`md::ends_output_link`), so its links are whole in
/// one piece. A run of more than `PIECE_CHARS` with none is cut where it must be, but not in a
/// link: before it, or after it where it starts the piece, however long that piece is then.
fn output_pieces(output: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let (mut piece, mut lines, mut chars) = (String::new(), 0, 0);
    for line in output.split_inclusive('\n') {
        let ends = if line.ends_with("\r\n") { 2 } else { usize::from(line.ends_with('\n')) };
        let mut said = &line[..line.len() - ends];
        let len = said.chars().count();
        if lines > 0 && (lines == PIECE_LINES || chars + len > PIECE_CHARS) {
            pieces.push(std::mem::take(&mut piece));
            (lines, chars) = (0, 0);
        }
        // Too long for a piece: what fits goes alone, up to where no link runs across.
        while let Some((end, _)) = said.char_indices().nth(PIECE_CHARS) {
            let cut = match said[..end].char_indices().rev().find(|(_, c)| md::ends_output_link(*c)) {
                Some((i, c)) => i + c.len_utf8(),
                None => match md::output_link_across(said, end) {
                    Some((0, link_end)) => link_end,
                    Some((start, _)) => start,
                    None => end,
                },
            };
            // A link to the line's end: it's the line's last piece.
            if cut == said.len() {
                break;
            }
            pieces.push(said[..cut].to_string());
            said = &said[cut..];
        }
        // The line break between this line and the one before goes in the piece; the one after
        // its last line doesn't.
        if lines > 0 {
            piece.push('\n');
        }
        piece.push_str(said);
        lines += 1;
        chars += said.chars().count();
    }
    if lines > 0 {
        pieces.push(piece);
    }
    pieces
}

/// The wholes of cut outputs read from the Macs (`Conversation::full_output`), shared by every
/// conversation: the last few read, so one opened again isn't read again, and the reads going,
/// so one opened again while it's read waits for that read rather than reading it twice.
#[derive(Default)]
struct Wholes {
    kept: Mutex<Vec<(WholeOf, FullOutput)>>,
    /// The reads going, each with where what came of it goes for those waiting on it.
    reading: Mutex<std::collections::HashMap<WholeOf, Arc<Reading>>>,
}

/// What came of a read, for those that asked while it went: a failed one too, which a later ask
/// tries again.
type Reading = Mutex<Option<Result<FullOutput, String>>>;

/// Which whole it is: the session's key here and its Mac's build, as its kept conversation is told
/// apart (`kept::Kept::get`), and the output's place, with the record that's in.
type WholeOf = (String, String, Clipped);

impl Wholes {
    /// How many it keeps: each can be a megabyte.
    const KEEP: usize = 4;

    /// The whole `of` is: what came of the read going for it, kept, or read with `read`. It's
    /// looked for in what's kept only once no read for it goes, so only one that was read is
    /// kept.
    fn get(&self, of: WholeOf, read: impl FnOnce() -> Result<FullOutput, CoreError>) -> Result<FullOutput, CoreError> {
        let mut reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(going) = reading.get(&of).cloned() {
            drop(reading);
            let came = going.lock().unwrap_or_else(|e| e.into_inner());
            return came.clone().unwrap_or_else(|| Err("The read stopped before it ended.".into())).map_err(CoreError::Failed);
        }
        let going: Arc<Reading> = Arc::default();
        // Held from before it's listed, so whoever finds it waits for what comes of it.
        let mut came = going.lock().unwrap_or_else(|e| e.into_inner());
        reading.insert(of.clone(), going.clone());
        drop(reading);
        let was_kept = self.kept.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(o, _)| *o == of).map(|(_, full)| full.clone());
        let said = match was_kept {
            Some(full) => Ok(full),
            None => read().map_err(|e| e.to_string()).inspect(|full| {
                let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
                kept.push((of.clone(), full.clone()));
                if kept.len() > Self::KEEP {
                    kept.remove(0);
                }
            }),
        };
        *came = Some(said.clone());
        // Unlisted while what came of it is held, so an ask after this reads afresh where it failed.
        let mut reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        if reading.get(&of).is_some_and(|listed| Arc::ptr_eq(listed, &going)) {
            reading.remove(&of);
        }
        drop(reading);
        drop(came);
        said.map_err(CoreError::Failed)
    }
}

/// An output's size as the Mac's conversation says it under one loaded whole (ThreadRows.tsx
/// `formatOutputSize`).
fn output_size(chars: usize) -> String {
    if chars < 1000 {
        return format!("{chars} characters");
    }
    let kb = chars as f64 / 1024.0;
    if kb >= 100.0 {
        format!("{} KB", kb.round() as u64)
    } else {
        format!("{:.1} KB", kb).replace(".0 KB", " KB")
    }
}

/// A message that's neither yours nor the agent's, as the Mac's conversation draws it
/// (MessageCard.tsx): a quiet card whose head is one line, an icon, `title` and when, and under
/// it the message. Codealong's own with the line its Mac wrote for it (`api::Item::glance`) is
/// its head alone until it's opened, the message being written for the agent; one from a Mac
/// before that line shows the message's first lines under the head, a long one cut until it's
/// opened. Another session's is one line (asked 2026-12-04): who it's from, FYI where it was sent
/// as one, and as much of the message as fits (`line`), until it's opened to the whole.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Card {
    pub icon: CardIcon,
    /// What it is and who it's from, as one line of inline Markdown, with what it names as links:
    /// the PR (its page on GitHub), and each session it names and the one it's from
    /// (`codealong://session/<key>`, the key as the session's Mac writes it). Another session's
    /// is its sender's name alone.
    pub title: String,
    /// It shows its head alone until it's opened, with `start` under it where it has one, not the
    /// message's first lines.
    pub head_only: bool,
    /// What shows under its head until it's opened, in the message's place, as Markdown: the PR
    /// Codealong asks a review of, and the files it gave with it.
    pub start: Option<String>,
    /// How many of the message's lines show under its head until it's opened, where they do.
    pub first_lines: u8,
    /// Another session's message on a line, after its sender, as it reads laid out (md.rs
    /// `one_line`): what its head shows of it until it's opened. None for Codealong's.
    pub line: Option<String>,
    /// `line` is the message as written, so it opens only where the head's width cuts the line,
    /// or it has a link (`links`).
    pub whole: bool,
    /// The message has a link (a page, a session), which works only in the message itself: it
    /// opens to it, however short its line.
    pub links: bool,
    /// Its sender sent it as an FYI (`codealong session send --fyi`): it waits on no answer.
    /// False from Macs before 2026-12-04.
    pub fyi: bool,
    /// What you said out loud to a session that talks with you, which this carried to it
    /// (`listening::said_to_it`): your words show as yours, in place of the card.
    pub said: Option<String>,
}

/// The lines of a message's start a card shows, but for a brief's (`briefs::card`).
const FIRST_LINES: u8 = 10;

/// What a card's icon shows: what Codealong's message is about, or that another session sent it.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardIcon {
    /// What happened on a PR.
    Pr,
    /// A helper's news.
    Helper,
    /// A schedule's run.
    Schedule,
    /// A review handed back.
    Review,
    /// Carrying on after what stopped its last turn.
    CarryOn,
    /// Anything else Codealong sent.
    Codealong,
    /// Another session's message.
    Peer,
}

/// The sessions a card can link to: a key as the session's Mac writes it, to that session's title
/// now, where this phone lists it on that Mac (`Conversation::shown`).
type Named<'a> = &'a dyn Fn(&str) -> Option<String>;

impl Card {
    /// The card `i` shows as, if it's one, naming the sessions `named` has as links; `at` is when
    /// it came, or the item before it did where it doesn't say.
    fn of(i: &api::Item, at: i64, named: Named) -> Option<Card> {
        match i.kind.as_str() {
            // A line that says nothing (a Mac's build that wrote it otherwise, for a while) is
            // none: the card shows the message's first lines.
            "codealong" => Some(Card { said: listening::said_to_it(&i.text), ..Card::codealong(i.glance.as_ref(), named) }),
            "peer" => Some(Card::peer(&i.text, Sender { from: i.from.as_deref(), from_key: i.from_key.as_deref(), from_side: i.from_side.as_deref() }, at, i.fyi, named)),
            _ => None,
        }
    }

    /// Codealong's own message, by the line its Mac wrote for it, `glance` (the Mac's
    /// MessageCard.tsx `CodealongCard`): its head alone until it's opened. A line that says
    /// nothing (a Mac's build that wrote it otherwise, for a while), or none, is a card that shows
    /// the message's first lines. One that names only the schedule it came from says its name.
    fn codealong(glance: Option<&codealong_peer::glance::Glance>, named: Named) -> Card {
        match glance.filter(|g| g.pr.is_some() || g.schedule.is_some() || !g.parts.is_empty()) {
            Some(g) => Card { icon: CardIcon::of(g.about), title: glance_title(g, named), head_only: true, start: None, first_lines: FIRST_LINES, line: None, whole: false, links: false, fyi: false, said: None },
            None => Card { icon: CardIcon::Codealong, title: "Codealong".into(), head_only: false, start: None, first_lines: FIRST_LINES, line: None, whole: false, links: false, fyi: false, said: None },
        }
    }

    /// Another session's message, `text`, on one line (the Mac's MessageCard.tsx `PeerCard`).
    fn peer(text: &str, from: Sender, at: i64, fyi: bool, named: Named) -> Card {
        let (line, links) = md::one_line(text);
        Card { icon: CardIcon::Peer, title: peer_title(from, at, named), head_only: true, start: None, first_lines: FIRST_LINES, whole: line == text.trim() && !md::keeps_entity(&line), line: Some(line), links, fyi, said: None }
    }
}

/// Who another session's message says it's from (`api::Item::from`, `from_key`, `from_side`).
#[derive(Clone, Copy)]
struct Sender<'a> {
    from: Option<&'a str>,
    from_key: Option<&'a str>,
    from_side: Option<&'a str>,
}

impl CardIcon {
    fn of(about: codealong_peer::glance::About) -> CardIcon {
        use codealong_peer::glance::About;
        match about {
            About::Pr => CardIcon::Pr,
            About::Helper => CardIcon::Helper,
            About::Schedule => CardIcon::Schedule,
            About::Review => CardIcon::Review,
            About::CarryOn => CardIcon::CarryOn,
            About::Other => CardIcon::Codealong,
        }
    }
}

/// A link to the session `key` names on its Mac, as an agent writes one, which the conversation
/// opens as it opens those (`Core::session_named`).
fn session_link(key: &str) -> String {
    format!("{}{key}", md::SESSION_LINK)
}

/// What Codealong's message comes to, as its card's head reads (the Mac's MessageCard.tsx
/// `GlanceLine`, since 2026-11-23; its schedules and batches since 2026-12-06): about a PR,
/// `#<number>` (a link to it where its address is a PR's; the card's icon already says it's a PR,
/// and its page has the title) woven into the first happening ("ken approved #430", "#430
/// conflicts with main"), each happening said short (`concise_pr_part`), then the rest; reviews
/// asked of several PRs at once, "2 reviews: #7, #8"; otherwise the schedule it came from, where
/// it names one, then each part, what it names before its words: a schedule by its name, a PR by
/// its number (with its repo where two in it share one), a session by its title. Parts are apart
/// by " · ". A session listed here is a link under its title now (a helper renamed since reads as
/// it's called now); one that isn't is the title the message gave it, as words. A schedule is its
/// name as words: the phone shows no schedules.
fn glance_title(g: &codealong_peer::glance::Glance, named: Named) -> String {
    use codealong_peer::glance::{pr_label, strip_pr_lead, strip_schedule_lead, About, Part, Pr};
    let g = legacy_schedule(g);
    let batch: Vec<&Pr> = g.parts.iter().filter_map(|p| p.pr.as_ref()).collect();
    if g.about == About::Review && g.pr.is_none() && g.parts.len() > 1 && batch.len() == g.parts.len() && g.parts.iter().all(|p| is_review_batch_part(p, &batch)) {
        let prs: Vec<String> = batch.iter().map(|pr| pr_said(pr, &pr_label(pr, &batch))).collect();
        return format!("{} reviews: {}", batch.len(), prs.join(", "));
    }
    let part = |p: &Part, concise: bool| {
        if let Some(s) = &p.schedule {
            return match strip_schedule_lead(&p.line, &s.title) {
                "" => md::escaped(&s.title),
                tail => format!("{} · {}", md::escaped(&s.title), md::escaped(tail)),
            };
        }
        if let Some(pr) = &p.pr {
            let label = pr_label(pr, &batch);
            return match concise_pr_part(strip_pr_lead(&p.line, &label)) {
                text if text.is_empty() => pr_said(pr, &label),
                text => format!("{} {}", pr_said(pr, &label), md::escaped(&text)),
            };
        }
        let line = if concise { concise_pr_part(&p.line) } else { p.line.clone() };
        match &p.session {
            Some(n) => match named(&n.key) {
                Some(now) => format!("[“{}”]({}) {}", md::escaped(&now), session_link(&n.key), md::escaped(&line)),
                None => format!("“{}” {}", md::escaped(&n.title), md::escaped(&line)),
            },
            None => md::escaped(&line),
        }
    };
    if let Some(pr) = &g.pr {
        let said = pr_said(pr, &format!("#{}", pr.number));
        match g.parts.split_first() {
            None => return said,
            Some((first, rest)) if first.session.is_none() => {
                let (before, after) = place_pr(&concise_pr_part(&first.line));
                let mut out = format!("{}{said}{}", md::escaped(&before), md::escaped(&after));
                for p in rest {
                    out.push_str(" · ");
                    out.push_str(&part(p, true));
                }
                return out;
            }
            Some(_) => {}
        }
    }
    let head = g.pr.as_ref().map(|pr| pr_said(pr, &format!("#{}", pr.number))).or_else(|| g.schedule.as_ref().map(|s| md::escaped(&s.title)));
    // A schedule's first part says why it ran, after its name, which a Mac of 0.43 or earlier
    // reads it by and a newer one leaves out where it names the schedule.
    let mut parts: Vec<Part> = g.parts.clone();
    if let (Some(s), Some(first)) = (&g.schedule, g.parts.first()) {
        if first.session.is_none() && first.schedule.is_none() && first.pr.is_none() {
            match strip_schedule_lead(&first.line, &s.title) {
                "" => {
                    parts.remove(0);
                }
                tail => parts[0].line = tail.to_string(),
            }
        }
    }
    let said: Vec<String> = parts.iter().map(|p| part(p, false)).collect();
    match head {
        Some(head) if said.is_empty() => head,
        Some(head) => format!("{head} · {}", said.join(" · ")),
        None => said.join(" · "),
    }
}

/// A PR named on a card, `label` its words: a link to it where its address is a PR's.
fn pr_said(pr: &codealong_peer::glance::Pr, label: &str) -> String {
    match pr.url.as_deref().filter(|u| md::pr_label(u).is_some()) {
        Some(url) => format!("[{}]({url})", md::escaped(label)),
        None => md::escaped(label),
    }
}

/// A part of a batch of reviews asked for at once, which the card counts (MessageCard.tsx
/// `isReviewBatchPart`): a PR, its line saying no more than which.
fn is_review_batch_part(p: &codealong_peer::glance::Part, all: &[&codealong_peer::glance::Pr]) -> bool {
    let Some(pr) = &p.pr else { return false };
    let label = codealong_peer::glance::pr_label(pr, all);
    p.line.is_empty() || p.line == label || p.line == format!("Review {label}")
}

/// A schedule's message as a Mac before its glance named the schedule wrote it (MessageCard.tsx
/// `legacySchedule`): its one part `“Main CI” ran` or `“Main CI”: new output`, read as the schedule
/// and why it ran.
fn legacy_schedule(g: &codealong_peer::glance::Glance) -> std::borrow::Cow<'_, codealong_peer::glance::Glance> {
    use codealong_peer::glance::{About, Glance, Named, Part};
    use std::borrow::Cow;
    if g.about != About::Schedule || g.schedule.is_some() || g.parts.len() != 1 {
        return Cow::Borrowed(g);
    }
    let named = |title: &str| Some(Named { key: String::new(), title: title.to_string() });
    let line = &g.parts[0].line;
    let Some(rest) = line.strip_prefix('“') else { return Cow::Borrowed(g) };
    if let Some(title) = rest.strip_suffix("” ran").filter(|t| !t.is_empty()) {
        return Cow::Owned(Glance { schedule: named(title), parts: vec![], ..g.clone() });
    }
    // The name runs to the last `”: ` with words after it, as the Mac's greedy match takes it.
    match rest.rfind("”: ").filter(|&at| at > 0 && at + "”: ".len() < rest.len()) {
        Some(at) => Cow::Owned(Glance { schedule: named(&rest[..at]), parts: vec![Part { line: rest[at + "”: ".len()..].to_string(), ..Part::default() }], ..g.clone() }),
        None => Cow::Borrowed(g),
    }
}

/// A PR's happening as its card's head says it, short (MessageCard.tsx `concisePrPart`, which the
/// Mac's nudges.rs `glance` writes so since 2026-11-23): what a Mac before that wrote in full
/// ("Its branch now conflicts with main, its base", "It was merged") reads as a newer one's, and
/// since 2026-12-06 a review says what came with it after a dot ("ana reviewed it · 2 comments").
fn concise_pr_part(line: &str) -> String {
    if let Some(base) = line.strip_prefix("Its branch now conflicts with ").and_then(|r| r.strip_suffix(", its base")).filter(|b| !b.is_empty()) {
        return format!("conflicts with {base}");
    }
    if line == "Its branch now conflicts with its base" || line == "conflicts with its base" {
        return "conflicts".into();
    }
    if let Some(rest) = ["Its branch now ", "Its "].iter().find_map(|p| line.strip_prefix(p)) {
        return rest.to_string();
    }
    if line == "It was closed without being merged" {
        return "closed".into();
    }
    if let Some(rest) = line.strip_prefix("It was ") {
        return rest.to_string();
    }
    if line == "Changes were asked for" || line == "changes asked for" {
        return "changes requested".into();
    }
    if let Some(who) = line.strip_suffix(" asked for changes") {
        return format!("{who} requested changes");
    }
    if let Some(who) = line.strip_suffix(" had a review dismissed") {
        return format!("{who}'s review dismissed");
    }
    if let Some(who) = line.strip_suffix(", with a comment on a line").filter(|w| w.ends_with(" reviewed it")) {
        return format!("{who} · 1 comment");
    }
    if let Some((who, n)) = line.strip_suffix(" comments on lines").and_then(|r| r.rsplit_once(", with ")).filter(|(w, n)| w.len() > " reviewed it".len() && w.ends_with(" reviewed it") && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        return format!("{who} · {n} comments");
    }
    line.to_string()
}

/// Where `#<number>` goes in a PR card's first happening (MessageCard.tsx `placePr`), as the words
/// before it and after it: in place of "it" ("ken approved #430"), after an action ("ana
/// requested changes on #430", "ana commented on src/a.ts in #430"), ahead of a state ("#430
/// conflicts with main", "#430 merged"), or ahead of the rest, apart by " · ".
fn place_pr(line: &str) -> (String, String) {
    if let Some(who) = line.strip_suffix(" approved it").map(|w| format!("{w} approved ")).or_else(|| line.strip_suffix(" reviewed it").map(|w| format!("{w} reviewed "))) {
        return (who, String::new());
    }
    for mark in [" reviewed it · ", " reviewed it,"] {
        if let Some(at) = line.find(mark) {
            return (line[..at + " reviewed ".len()].to_string(), line[at + " reviewed it".len()..].to_string());
        }
    }
    if [" requested changes", " asked for changes", " commented", "'s review dismissed", " had a review dismissed"].iter().any(|end| line.ends_with(end)) {
        return (format!("{line} on "), String::new());
    }
    if line.contains(" commented on ") {
        return (format!("{line} in "), String::new());
    }
    if line == "changes requested" || line == "changes asked for" {
        return ("Changes requested on ".into(), String::new());
    }
    if matches!(line, "approved" | "merged" | "closed" | "conflicts") || line.starts_with("conflicts with ") || line.starts_with("checks failed") {
        return (String::new(), format!(" {line}"));
    }
    (String::new(), format!(" · {line}"))
}

/// Who another session's message is from, as its card's head reads (the Mac's MessageCard.tsx
/// `PeerLabel`), by the name it goes by: a link to its session where the message said which one
/// sent it and this phone lists it; or, for one from this session's side conversation, a link to
/// that side conversation (`md::side_link`), by its id where the message gave one (Macs since
/// 2026-11-20), else by when it came (`at`), which the side sheet goes by (`side_for_message`).
fn peer_title(i: Sender, at: i64, named: Named) -> String {
    if i.from_key.is_none() && (i.from_side.is_some() || i.from == Some(SIDE_SENDER)) {
        let name = md::escaped(i.from.filter(|f| !f.is_empty()).unwrap_or(SIDE_SENDER));
        let link = match i.from_side {
            Some(id) => md::side_link_to(id),
            None => md::side_link_at(at),
        };
        return format!("[{name}]({link})");
    }
    let name = md::escaped(i.from.filter(|f| !f.is_empty()).unwrap_or("Another session"));
    match i.from_key.filter(|key| named(key).is_some()) {
        Some(key) => format!("[{name}]({})", session_link(key)),
        None => name,
    }
}

/// Who a message from a session's side conversation says it's from (the Mac's side.rs byline).
const SIDE_SENDER: &str = "Side conversation";

/// Which of a session's side conversations a message from one came from where the message didn't
/// say (a Mac before 2026-11-20): the one started last at or before it came (`at`), of the open
/// one and those its Mac keeps, or with no time, the only one; none when every one started after
/// it, or there are several and no time to choose by, which leaves them listed. As the Mac's
/// side.ts `sideForMessage` finds one.
#[uniffi::export]
pub fn side_for_message(open: Option<SideConversation>, kept: Vec<SideKept>, at: i64) -> Option<String> {
    let mut all: Vec<(String, i64)> = kept.iter().map(|k| (k.id.clone(), k.started_at)).collect();
    // One whose first turn hasn't ended isn't kept yet.
    if let Some(o) = open.as_ref().filter(|o| !kept.iter().any(|k| k.id == o.id)) {
        all.push((o.id.clone(), o.turns.first().map_or(0, |t| t.at)));
    }
    if at > 0 {
        return all.into_iter().filter(|(_, started)| *started > 0 && *started <= at).max_by_key(|(_, started)| *started).map(|(id, _)| id);
    }
    match all.as_slice() {
        [(id, _)] => Some(id.clone()),
        _ => None,
    }
}

/// A question an agent asks you (Claude Code's `AskUserQuestion`), with its choices, and, once
/// answered, what you picked.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Question {
    /// Its text, which its answer is keyed by.
    pub question: String,
    /// A word or two naming it.
    pub header: Option<String>,
    pub options: Vec<QuestionChoice>,
    /// More than one choice can be picked.
    pub multi_select: bool,
    /// It was answered (in the conversation; never for one that waits on you).
    pub answered: bool,
    /// The choices picked.
    pub picked: Vec<String>,
    /// Words of your own, in place of a choice or beside them.
    pub own: Vec<String>,
    /// It takes only its choices, with no field for words of your own: a form's field that says
    /// so (`api::FormField::choices_only`), and each question of what an exit asks or a dialog of
    /// its harness's own (`Pending::exiting`, `::dialog`), whose Mac refuses words of your own (the
    /// Mac's QuestionList.tsx `onlyChoices`).
    pub only_choices: bool,
    /// The form it's a field of doesn't go without an answer to it (`api::FormField::required`):
    /// Answer waits until it has one (`answers_missing`).
    pub required: bool,
    /// What words its field takes, in the field before you write: "A whole number from 1 to 5",
    /// "An email address" (`api::FormField::hint`).
    pub hint: Option<String>,
    /// What's written for it is hidden as it's typed: a key, a password (`api::FormField::secret`).
    pub secret: bool,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QuestionChoice {
    pub label: String,
    /// What it says about itself, as inline Markdown with its links settled (`choice_says`). On a
    /// button that picks it, its links are only words.
    pub description: Option<String>,
    /// What it would look like, to see before picking it. Macs before 0.52 send none.
    pub preview: Option<ChoicePreview>,
}

/// What a choice would look like (`api::Choice::preview`: a mockup drawn in characters, a draft's
/// words, a snippet), shown under it as written, where its words can be selected without picking
/// it, as the Mac's QuestionList.tsx `ChoicePreview` has it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ChoicePreview {
    pub text: String,
    /// Its lines wrap to the screen's width: a draft's paragraph is often one line. A mockup's or
    /// a snippet's are kept whole, to scroll sideways, since a phone is narrower than they're drawn
    /// for and they line up by their columns.
    pub wraps: bool,
}

impl ChoicePreview {
    /// A line longer than this is prose: what's drawn in characters or written as code keeps to a
    /// terminal's width, or a little past it.
    const DRAWN: usize = 120;

    pub(crate) fn of(c: &api::Choice) -> Option<ChoicePreview> {
        let text = c.preview.clone().filter(|p| !p.trim().is_empty())?;
        let wraps = text.lines().any(|l| l.chars().count() > Self::DRAWN);
        Some(ChoicePreview { text, wraps })
    }
}

/// What a choice says about itself: Markdown's marks inside its line, as agents write them.
pub(crate) fn choice_says(c: &api::Choice) -> Option<String> {
    c.description.as_deref().filter(|d| !d.trim().is_empty()).map(md::inline)
}

/// Your answer to one of the questions a session waits on you for: the choices picked, or your
/// own words.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QuestionAnswer {
    pub question: String,
    pub multi_select: bool,
    pub picks: Vec<String>,
}

/// A file an agent handed you, on its session's Mac, as its line in the Mac's conversation lists it:
/// by its name and the folder it's in. `Conversation::sent_file` reads it from there.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SentFile {
    /// Its full path on its session's Mac, as the session's record gave it.
    pub path: String,
    pub name: String,
    /// Its folder on its Mac, `~` for the home folder there.
    pub folder: String,
    pub kind: FileKind,
    /// The item that handed it over, by its place in the conversation, and which of the item's
    /// files it is: how its Mac is asked for it (`api::params::SentFile`).
    pub cursor: u64,
    pub n: u32,
    pub index: u32,
    /// A picture the reply shows (`![alt](/full/path.png)`), or a file it only names (named.rs),
    /// rather than one it handed you or linked: its Mac is asked for it by its path, which only a Mac
    /// of 0.53 or later answers (`proto::SENT_PICTURES`). Its `index` is past the item's other
    /// files, for it to be told apart from them here.
    pub shown: bool,
    /// Its path as the reply writes it (`drafts/rooms.json`, `~/notes.md`), where that's how its Mac
    /// is asked for it: a file it only names, once its Mac has said it's there. Empty for the rest.
    pub written: String,
    /// Inside the folder at `path`, which its session named: the way there from it, by which its
    /// Mac is asked for it (`api::params::SentFile::entry`); `index` is its place in its folder.
    /// Empty for the rest.
    pub entry: String,
    /// When it last changed on its Mac, where that's been said (`FileLook`): what's kept of it here
    /// is of that version. 0 where it hasn't.
    pub changed: i64,
    /// You said to show it, or the folder it's in, where macOS protects it: its Mac reads it then,
    /// though macOS may ask about it on its screen first (`params::SentFile::asked`).
    pub asked: bool,
}

/// What a file an agent handed you is, by its name: a picture shows in place, and any other is a
/// line that opens it.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Picture,
    Film,
    Recording,
    Html,
    Other,
    /// A folder, which opens to what's in it (`Conversation::folder`).
    Folder,
}

impl FileKind {
    /// As the Mac's conversation tells them apart (the main repo's src/sentFiles.ts `mediaKind`).
    fn of(name: &str) -> FileKind {
        let ext = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "heic" => FileKind::Picture,
            "mp4" | "m4v" | "mov" | "webm" => FileKind::Film,
            "mp3" | "m4a" | "aac" | "wav" | "flac" => FileKind::Recording,
            "html" | "htm" => FileKind::Html,
            _ => FileKind::Other,
        }
    }
}

/// A part of a file an agent handed you, as its Mac has it (`Conversation::sent_file`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SentPart {
    /// None past the file's end.
    pub bytes: Vec<u8>,
    /// How big the whole file is.
    pub size: u64,
    /// When it last changed there: another in a later part than in the first means it changed
    /// while it was read, to read again from the start.
    pub changed: i64,
}

/// A path on a Mac with `/Users/<you>` as `~`, as the Mac writes a home folder.
pub(crate) fn home_as_tilde(path: &str) -> String {
    let mut parts = path.splitn(4, '/');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(""), Some("Users"), Some(_), rest) => format!("~{}", rest.map(|r| format!("/{r}")).unwrap_or_default()),
        _ => path.to_string(),
    }
}

impl SentFile {
    /// The files the call `i` handed you, in its order.
    fn of_call(i: &api::Item) -> Vec<SentFile> {
        let files = i.sent.as_ref().map(|s| s.files.as_slice()).unwrap_or_default();
        files.iter().zip(0..).map(|(path, index)| SentFile { cursor: i.cursor, n: i.n, index, ..SentFile::of(path) }).collect()
    }

    /// A file at `path`, told by its name; a path that ends in a slash is a folder's.
    fn of(path: &str) -> SentFile {
        let bare = path.trim_end_matches('/');
        let (folder, name) = bare.rsplit_once('/').unwrap_or(("", bare));
        let kind = if bare.len() < path.len() { FileKind::Folder } else { FileKind::of(name) };
        SentFile { path: path.to_string(), name: name.to_string(), folder: home_as_tilde(folder), kind, cursor: 0, n: 0, index: 0, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false }
    }

    /// How its Mac is asked for it in the conversation `key`: by its place among its item's files,
    /// which any Mac reads, or by its path where it's a picture a reply shows or in a folder. A Mac
    /// from before that took a path would go by `file`, and there's none so far along.
    fn request(&self, key: &str) -> params::SentFile {
        let by_path = self.shown || !self.entry.is_empty();
        params::SentFile {
            key: key.to_string(),
            cursor: self.cursor,
            n: self.n,
            file: if by_path { u32::MAX } else { self.index },
            path: if by_path { self.named().to_string() } else { String::new() },
            entry: self.entry.clone(),
            asked: self.asked,
            ..Default::default()
        }
    }

    /// The path its Mac knows it by: as its item writes it, where that's said, else its full path.
    fn named(&self) -> &str {
        if self.written.is_empty() { &self.path } else { &self.written }
    }

    /// The pictures an agent's reply `i` shows from its Mac (`md::shown_pictures`) that aren't
    /// among the files it already has (`files`), after them, as its Mac lists them, for its Mac to
    /// be asked for by their paths.
    fn shown_in(i: &api::Item, files: &mut Vec<SentFile>) {
        for path in md::shown_pictures(&i.text) {
            if !files.iter().any(|f| f.path == path) {
                let index = files.len() as u32;
                files.push(SentFile { cursor: i.cursor, n: i.n, index, shown: true, ..SentFile::of(&path) });
            }
        }
    }
}

/// A page on the web that a tool call made or opened.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct WebLink {
    pub url: String,
    pub title: String,
    /// What the call did with it, in a word or two: "Published · version 3".
    pub note: Option<String>,
}

/// What a session waits on you for: a tool call to allow, a plan to approve, or questions.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Pending {
    pub id: String,
    /// What it asks, as inline Markdown: a held message's says who it's from, the sender a link to
    /// its session where its Mac knows which (`pending_label`).
    pub label: String,
    pub input: Option<String>,
    /// Why it can't be answered from here, when it can't.
    pub cannot: Option<String>,
    /// It can be allowed from now on too (`Choice::Always`).
    pub always: bool,
    /// What allowing it from now on adds, in a sentence, where its Mac can say (the rule it
    /// writes, or the mode it switches the session to), for Always allow's hint.
    pub always_rule: Option<String>,
    /// It can't be allowed just this once: its agent offers no answer that does, so there's no
    /// Allow, only Always where `always` says so.
    pub no_once: bool,
    /// Accept all is offered beside its answers: it allows this call and those like it that come
    /// after in this session (`Conversation::set_accept_all`), so only a tool call Codealong would
    /// then answer for you, in a session that takes it and hasn't it on (`accept_all_answers`).
    pub accept_all: bool,
    /// It's a plan to approve: `input` is the plan, in Markdown, to read as prose.
    pub plan: bool,
    /// It's another session's message the session holds for you (Claude Code): `input` is the
    /// message, to read as prose. Allow delivers it; Deny drops it, and its sender is told.
    pub message: bool,
    /// Questions it asks you: answered with your picks (`answer_questions`), or declined.
    pub questions: Vec<Question>,
    /// It's its harness asking, as the session exits, whether to keep the worktree it made for it
    /// (`Pending::exiting`): its choices are all it takes, words of your own are refused, and
    /// declining calls the exit off, leaving it at its prompt. False from Macs before 2026-11-10,
    /// which don't offer it.
    pub exiting: bool,
    /// It's a dialog of its harness's own, read off the terminal it runs in (Claude Code's offer to
    /// make auto mode the default, a command's list of choices: `Pending::dialog`): its one
    /// question's choices are all it takes, picked there as you'd pick one, and declining presses
    /// Escape, which closes it as its own cancel does. Macs before 2026-11-18 offer no such
    /// dialog; a phone older than this field shows one from a newer Mac as questions with a field
    /// for your own words, which that Mac refuses.
    pub dialog: bool,
    /// It's a form its agent asks a session Codealong runs to fill in (the Agent Client Protocol's
    /// form elicitation, the Mac's acp/forms.rs): its fields are `questions`, each saying what it
    /// takes, and declining tells its agent you didn't answer, and it goes on, where declining
    /// other questions stops the turn. Only from Macs since 0.32 (2026-11-24); before, a session
    /// Codealong ran asked no questions.
    pub form: bool,
    /// Its session's record keeps your answers to these questions as yours, so its conversation
    /// shows them as you give them (the Mac's SessionApproval.tsx `recordedQuestions`): not a dialog
    /// of its harness's own, nor a form's to fill in, whose fields can take a secret and none your
    /// words as a message (`no_message_answer`).
    pub keeps_answers: bool,
    /// What a form says it's for, in Markdown, to read above its questions, where it says more
    /// than they do (its `input`, the Mac's SessionReply.tsx `form.says`).
    pub says: Option<String>,
    /// It's the session's own agent asking to move it to another account (`api::Pending::move_to`,
    /// Macs from 0.38): `input` is what it means to do there, to read as prose; Allow (Move) moves
    /// it, and Deny keeps it where it is. Only you allow it, at its Mac or from a phone. A phone
    /// older than this shows it as a call to allow, which comes to the same.
    pub move_to: Option<MoveAsk>,
    /// It's another session's message Codealong holds because this session isn't running, for you
    /// to resume it with (`api::Pending::wake`, Macs from 0.45): `input` is the message, `message`
    /// is set too, Allow resumes it and sends the message as that session's words (or delivers it,
    /// where it's running again), and Deny drops it and tells its sender. Only you allow it, at its
    /// Mac or from a phone. A phone older than this shows it as a held message to deliver, which
    /// comes to the same, its label saying it resumes the session.
    pub wake: Option<WakeAsk>,
    /// It's the session's own agent asking to read another session a boundary group keeps from it,
    /// or to send a message out of the boundary group it's in to a session outside
    /// (`api::Pending::read`, `leaves`, Macs from 0.50): Allow lets it read that one from then on,
    /// or Send lets the message (`input`, to read as prose) out in Codealong's name, and Deny keeps
    /// it in the group. Only you allow it, at its Mac or from a phone. A phone older than this
    /// shows it as a call to allow, which comes to the same.
    pub crossing: Option<CrossingAsk>,
    /// It's a tool asking to run code, in a session Codealong runs, that says what the code does
    /// (`code_ask`): that leads, with the code as written, and `input`, the whole request, is a tap
    /// away.
    pub code: Option<CodeAsk>,
    /// It's an MCP server asking you to open a link before its agent goes on (`api::Pending::link`,
    /// Macs from 0.55: Codex's ChatGPT apps asking you to sign in to one, or to reconnect it):
    /// `label` is what the server says of it, words to show as they are, not Markdown (a link in
    /// them would open somewhere the card doesn't follow), and `input` the link. Allow opens it first, and only
    /// then tells its agent you've been there (`LinkAsk`). A phone older than this shows it as a
    /// call to allow, whose Allow answers without opening it.
    pub link: Option<LinkAsk>,
    /// It's the shell commands the session's agent gave a schedule (`api::Pending::schedule`, Macs
    /// from 0.70): Allow lets it run them by itself from then on, and Deny keeps it off. Its turn is
    /// over, so what you write doesn't answer it (`SessionRow::schedule_asks`). A phone older than
    /// this shows it as a call to allow, which comes to the same.
    pub schedule: Option<ScheduleAsk>,
    /// Messages Codealong holds for it while it waits on you (`api::Pending::held`, Macs from
    /// 0.41): another session's, its side conversation's or Codealong's, which would answer what
    /// it asks if typed into it now. They go once it's answered, as they'd have gone then; until
    /// then each can be discarded (`Conversation::discard_held`), or used as the answer where
    /// `held_answers` says so, as the Mac's card has them (HeldMessages.tsx).
    pub held: Vec<OutboxMessage>,
    /// A held message can answer what it asks (`Conversation::use_held`): questions answered here
    /// that take words of your own, not what an exit or a dialog of its harness's asks, nor a
    /// form's field that takes only its choices, hides what's typed or says what words it takes,
    /// nor one its Mac says no message answers (`api::Pending::no_message_answer`), as the Mac's
    /// SessionApproval.tsx offers Use as answer.
    pub held_answers: bool,
    /// Which asking of it this is, where its Mac stamps one (`api::Pending::instance`: a form a
    /// session Codealong runs asks again under the same id), sent with a held message used as its
    /// answer so an asking that replaced it isn't answered instead.
    pub instance: Option<i64>,
}

/// A message Codealong holds for a session while it waits on you (`Pending::held`), in its
/// outbox on the session's Mac: not one its harness holds until a turn ends (`HeldMessage`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct OutboxMessage {
    pub id: String,
    /// Who it's from and when, as inline Markdown with a live time (`{ago:<ms>}`), as the Mac's
    /// card heads it: "Held from [Fix the build](…) · {ago:…}", the sending session a link to it
    /// where its Mac named it and this phone lists it.
    pub from: String,
    /// What it says, in Markdown.
    pub text: String,
}

/// A held message as its card heads it (`OutboxMessage::from`).
fn held_of(m: &api::HeldMessage, named: Named) -> OutboxMessage {
    let who = match m.from_key.as_deref().filter(|key| named(key).is_some()) {
        Some(key) => format!("[{}]({})", md::escaped(&m.from), session_link(key)),
        None => md::escaped(&m.from),
    };
    let when = if m.at > 0 { format!(" · {{ago:{}}}", m.at) } else { String::new() };
    OutboxMessage { id: m.id.clone(), from: format!("Held from {who}{when}"), text: m.text.clone() }
}

/// Where a session's agent asks to move it (`Pending::move_to`), as the Mac's approval box says it
/// (SessionApproval.tsx).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MoveAsk {
    /// The account it would go on under.
    pub account: String,
    /// What moving it does, in a sentence: the conversation carried over, or handed off with a
    /// brief and its transcript; first, where it would skip the permission prompts this session
    /// asks you, that.
    pub says: String,
    /// The account it would go to skips permission prompts where this session doesn't: `says`
    /// is a warning.
    pub escalates: bool,
}

/// Another session's message held for you to resume a stopped session with (`Pending::wake`), as
/// the Mac's approval box says it (SessionApproval.tsx `approvalCopy`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct WakeAsk {
    /// What answering it does, in a sentence, for under the buttons: that it isn't running and
    /// where Allow resumes it, or that it's running again; first, where it skips the permission
    /// prompts its sender asks, that.
    pub says: String,
    /// Allow's label: "Resume & send", or "Deliver" once it's running again.
    pub button: String,
    /// Allow's label while the answer goes: "Resuming…", "Delivering…".
    pub busy: String,
    /// What Allow does, for its hint.
    pub does: String,
    /// The session skips permission prompts where its sender doesn't: `says` is a warning.
    pub escalates: bool,
}

/// A read or a message that would cross a boundary group, held for you (`Pending::crossing`), as
/// the Mac's approval box says it (SessionApproval.tsx `approvalCopy`, `leavesCopy`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CrossingAsk {
    /// It's a message to let out of the group (`Pending::input`), or a question to a teammate, not a
    /// read.
    pub sends: bool,
    /// The boundary group between them.
    pub group: String,
    /// What answering it comes to, in a sentence, for under the buttons.
    pub says: String,
    /// Allow's label: "Allow" for a read, "Send" for a message, "Resume & send" for one to a session
    /// that isn't running, "Ask" for a question to a teammate.
    pub button: String,
    /// Allow's label while the answer goes.
    pub busy: String,
    /// What Allow does, for its hint.
    pub does: String,
    /// What Deny does, for its hint.
    pub denies: String,
    /// The session a message would resume skips permission prompts where this one doesn't: `says` is a
    /// warning.
    pub escalates: bool,
    /// Deny's label: "Deny", or "Don\u{2019}t send" for a message to another Mac.
    pub deny: String,
    /// Its message is for a session on another of your Macs (Macs from 0.69), which only you send,
    /// here or at its own: what's read before it goes is in this, in place of `Pending::input`.
    pub there: Option<CrossingThere>,
}

/// A message leaving a boundary for a session on another of your Macs, as its card shows it (the
/// Mac's LetOutThere.tsx): exactly what goes, and where.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CrossingThere {
    /// Whether a boundary keeps that session there: "Also in northwind there".
    pub kept: String,
    /// It's in no boundary of the same name there, or that isn't known: `kept` is a warning.
    pub outside: bool,
    /// The account that session is on there; none for a bot's.
    pub account: Option<String>,
    /// The message as it's written, not as Markdown, each character that wouldn't show spelled out
    /// (`seen`).
    pub text: String,
    /// The pictures that go with it.
    pub pictures: Vec<PictureGoing>,
    /// It didn't go when you last sent it, and is held still: `CrossingAsk::says` says why, and until
    /// when as `{at:<ms>}`.
    pub failed: bool,
    /// How long it's held for you.
    pub until: i64,
}

/// A picture a held message takes with it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PictureGoing {
    pub name: String,
    /// Where its Mac keeps it (`Core::read_image`).
    pub path: String,
    /// How big it is: "214 KB".
    pub size: String,
}

impl CrossingThere {
    fn of(there: &api::CrossingThere, text: &str) -> CrossingThere {
        use api::KeptThere;
        let kept = match &there.kept {
            KeptThere::Same { name } => format!("Also in {name} there"),
            KeptThere::Other { name } => format!("In another boundary there, {name}"),
            KeptThere::None => "In no boundary there".into(),
            KeptThere::Unsaid => "Its boundary isn\u{2019}t known".into(),
        };
        CrossingThere {
            kept,
            outside: !matches!(there.kept, KeptThere::Same { .. }),
            account: Some(there.account.clone()).filter(|a| !a.trim().is_empty()),
            text: seen(text),
            pictures: there.files.iter().map(|f| PictureGoing { name: seen(&f.name), path: f.path.clone(), size: files::size_words(f.size) }).collect(),
            failed: there.failed.is_some(),
            until: there.until,
        }
    }
}

/// `text` with each character that shows as nothing, or turns the words around it about, spelled out
/// (the Mac's LetOutThere.tsx `seen`): soft hyphens, zero-width spaces and marks (but the joiner emoji
/// are made with), what sets a direction, and tags.
fn seen(text: &str) -> String {
    let unseen = |c: char| matches!(c, '\u{ad}' | '\u{200b}' | '\u{200c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}');
    text.chars().fold(String::with_capacity(text.len()), |mut out, c| {
        if unseen(c) {
            out.push_str(&format!("\u{27e8}U+{:04X}\u{27e9}", c as u32));
        } else {
            out.push(c);
        }
        out
    })
}

/// What an agent's ask to read across a boundary group (`sends` false), or to send a message out of
/// its own (`sends`), comes to (the Mac's SessionApproval.tsx `approvalCopy`, `leavesCopy`). One out of
/// it resumes the session it's for where that has stopped (`Crossing::wake`, Macs from 0.68), goes to
/// another of your Macs (`Crossing::there`, from 0.69; `text` is the message), or is a question to a
/// teammate, which names no session (letout.rs `Question`, from 0.68).
fn crossing_ask(c: &api::Crossing, sends: bool, text: &str) -> CrossingAsk {
    let group = c.group.clone();
    let ask = |says: String, button: &str, busy: &str, does: String, denies: &str| CrossingAsk { sends, group: c.group.clone(), says, button: button.into(), busy: busy.into(), does, denies: denies.into(), escalates: false, deny: "Deny".into(), there: None };
    let kept = "Keeps it in the boundary: its agent is told it wasn\u{2019}t sent, or write below what to do instead";
    if !sends {
        return ask(
            format!("It\u{2019}s in the boundary {group}, which this session isn\u{2019}t in. Allow lets this session read it from now on."),
            "Allow",
            "Allowing\u{2026}",
            "Lets this session read that session\u{2019}s conversation, from now on".into(),
            "Keeps it in the boundary: its agent is told no, or write below what to do instead",
        );
    }
    if c.key.is_empty() {
        return ask(
            format!("Your teammate is outside the boundary {group} this session is in. Ask sends them this question, as your agent\u{2019}s."),
            "Ask",
            "Asking\u{2026}",
            "Asks your teammate this".into(),
            "Keeps it in the boundary: its agent is told it wasn\u{2019}t asked, or write below what to do instead",
        );
    }
    if let Some(there) = &c.there {
        let on = &there.machine;
        let says = match &there.failed {
            Some(why) => format!("{why} It wasn\u{2019}t sent, and is held here until {{at:{}}}.", there.until),
            None => {
                let stopped = if there.stopped { format!("It isn\u{2019}t running, so {on} may ask you to resume it. ") } else { String::new() };
                format!("{stopped}Goes once, as this agent\u{2019}s message, not yours.")
            }
        };
        let button = if there.failed.is_some() { "Send again" } else { "Send" };
        let does = format!("Sends exactly this to that session on {on}, once");
        return CrossingAsk { deny: "Don\u{2019}t send".into(), there: Some(CrossingThere::of(there, text)), ..ask(says, button, "Sending\u{2026}", does, kept) };
    }
    if let Some(w) = &c.wake {
        let place = w.place.trim();
        let place = if place.is_empty() { String::new() } else { format!(" {place}") };
        let why = if w.escalates { "It skips permission prompts (this session doesn\u{2019}t)." } else { "It isn\u{2019}t running." };
        let says = format!("{why} Resumes{place} with this message, in Codealong\u{2019}s name.");
        let does = format!("Resumes that session{place} and sends it this message, out of the boundary");
        return CrossingAsk { escalates: w.escalates, ..ask(says, "Resume & send", "Resuming\u{2026}", does, kept) };
    }
    ask(
        format!("It\u{2019}s outside the boundary {group} this session is in. Send lets this message out to it, in Codealong\u{2019}s name."),
        "Send",
        "Sending\u{2026}",
        "Sends this message out of the boundary to that session".into(),
        kept,
    )
}

/// What a held wake comes to (`WakeAsk`), for a session that's `live` (running again since it was
/// held) or not, as the Mac's SessionApproval.tsx `approvalCopy` says it. `place` is the Mac's
/// phrase for where resuming opens it ("in the background", "in Codealong").
fn wake_ask(w: &api::WakeAsk, live: bool) -> WakeAsk {
    let place = w.place.trim();
    let place = if place.is_empty() { String::new() } else { format!(" {place}") };
    let skips = if w.escalates { "This session skips permission prompts (its sender doesn\u{2019}t). " } else { "" };
    let says = match (live, w.escalates) {
        (true, false) => "It\u{2019}s running again. Deliver to send it as that session\u{2019}s message.".to_string(),
        (true, true) => format!("{skips}Deliver to send it as that session\u{2019}s message."),
        (false, false) => format!("It isn\u{2019}t running. Resumes{place} with this message."),
        (false, true) => format!("{skips}Resumes{place} with this message."),
    };
    WakeAsk {
        says,
        button: if live { "Deliver" } else { "Resume & send" }.to_string(),
        busy: if live { "Delivering\u{2026}" } else { "Resuming\u{2026}" }.to_string(),
        does: if live { "Delivers it to the session as that session\u{2019}s words".to_string() } else { format!("Resumes this session{place} and sends it as that session\u{2019}s words") },
        escalates: w.escalates,
    }
}

/// A link an MCP server asks you to open (`Pending::link`), as the Mac's approval box has it
/// (SessionApproval.tsx `useLinkAsk`, `approvalCopy`): opening it is yours to do, not its agent's,
/// which tries the call again as soon as it's allowed, so Allow is Open link, which opens it here,
/// and once it's open Continue tells its agent, with Open again beside it. Deny declines. No
/// Always, which would skip opening it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct LinkAsk {
    /// The link: a web one, as its Mac only hands on.
    pub url: String,
    /// Which asking of it this is (its id, and its instance where its Mac stamps one), by which
    /// the phone keeps having opened it, as the Mac keeps it by session, request and instance: an
    /// asking again under the same id is opened anew.
    pub asked: String,
    /// The line under the buttons until it's opened, and once it is.
    pub says: String,
    pub says_opened: String,
    /// Allow's label, and what it does, until it's opened: it opens the link.
    pub open: String,
    pub open_does: String,
    /// Allow's label once it's opened, what it says while it goes, and what it does: it tells the
    /// agent, which tries again.
    pub go_on: String,
    pub going_on: String,
    pub go_on_does: String,
    /// What Deny does.
    pub denies: String,
}

/// What a link an MCP server asks you to open comes to (`LinkAsk`), in the Mac's words.
fn link_ask(url: &str, p: &api::Pending) -> LinkAsk {
    LinkAsk {
        url: url.to_string(),
        asked: match p.instance {
            Some(i) => format!("{}|{i}", p.id),
            None => p.id.clone(),
        },
        says: "Open it to sign in there, then continue here".into(),
        says_opened: "Continue once you\u{2019}re done there: its agent tries again".into(),
        open: "Open link".into(),
        open_does: "Opens the link in your browser".into(),
        go_on: "Continue".into(),
        going_on: "Answering\u{2026}".into(),
        go_on_does: "Tells its agent you\u{2019}ve been to the link, so it tries again".into(),
        denies: "Tells it no, and it carries on without it".into(),
    }
}

/// An MCP tool's call to run code in a session Codealong runs, as the Mac's card reads it
/// (SessionApproval.tsx `codeRequest`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CodeAsk {
    /// What its agent says the code does, as it wrote it: words, not Markdown.
    pub title: String,
    /// The tool that runs it, and how long it lets it, where the call says: "cua_repl: js ·
    /// 12000 ms timeout".
    pub tool: String,
    /// The code, as written.
    pub code: String,
}

/// The code a call labelled `label` asks to run, out of its whole request `input`, only where the
/// request is the label's own tool's and nothing in it would go unsaid: any other argument, and
/// it's shown whole.
fn code_ask(label: &str, input: &str) -> Option<CodeAsk> {
    if !label.contains(": ") || !input.starts_with('{') {
        return None;
    }
    let call: serde_json::Map<String, serde_json::Value> = serde_json::from_str(input).ok()?;
    let (server, tool) = (call.get("server")?.as_str()?, call.get("tool")?.as_str()?);
    if call.len() != 3 || label != format!("{server}: {tool}") {
        return None;
    }
    let args = call.get("arguments")?.as_object()?;
    if args.keys().any(|k| !matches!(k.as_str(), "code" | "title" | "timeout_ms")) {
        return None;
    }
    let said = |k: &str| args.get(k)?.as_str().filter(|t| !t.trim().is_empty());
    let (title, code) = (said("title")?, said("code")?);
    let tool = match args.get("timeout_ms") {
        // A whole number as JavaScript has one (`Number.isSafeInteger`): `12000.0` is one, and one
        // past what it can count to isn't.
        Some(t) => format!("{label} \u{b7} {} ms timeout", t.as_f64().filter(|n| n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0)? as i64),
        None => label.to_string(),
    };
    Some(CodeAsk { title: title.trim().to_string(), tool, code: code.to_string() })
}

/// What an agent's ask to move its session comes to (the Mac's SessionApproval.tsx `says`).
fn move_ask(m: &api::MoveAsk) -> MoveAsk {
    let carries = if m.native { "Carries the conversation over.".to_string() } else { format!("Hands off to {} with a brief and its transcript.", m.harness) };
    let says = if m.escalates {
        format!("{} skips permission prompts, where this session asks you. {carries}", m.account)
    } else if m.native {
        format!("Carries the whole conversation over to {}.", m.account)
    } else {
        format!("Hands off to {} ({}) with a brief and its whole transcript.", m.account, m.harness)
    };
    MoveAsk { account: m.account.clone(), says, escalates: m.escalates }
}

/// Whether Accept all answers `p` in a session Codealong runs: a tool call that can be allowed just
/// this once, and none of what always waits on you, plans, questions, links and what Codealong
/// itself asks you before it lets an agent do it, a schedule's commands among that (the Mac's
/// SessionApproval.tsx `canOfferAcceptAll`). A form its agent asks for ("Asks you \u{b7} Go on?", board.rs `asks_you`) can
/// have no questions, only a yes or no, and waits as any form does (`auto_accept_eligible`).
fn accept_all_answers(p: &api::Pending) -> bool {
    let asks = matches!(p.label.split(" \u{b7} ").next(), Some("ask_question" | "AskUserQuestion" | "Asks you"));
    p.cannot.is_none() && !p.no_once && !p.plan && p.link.is_none() && p.questions.is_empty() && !asks && p.terminal.is_none() && p.move_to.is_none() && p.read.is_none() && p.leaves.is_none() && p.wake.is_none() && p.schedule.is_none() && !p.message
}

/// What a session waits on you for, as the card shows it; `hosted`: Codealong runs the session,
/// whose agent's questions all come to Codealong (a form, or Codex's asked without waiting), and
/// declining them tells it you didn't answer, and it goes on, as the Mac's SessionReply.tsx
/// `form` goes by `Session::hosted`; `live`: it's running, which a held wake says (`WakeAsk`); `mac`:
/// its Mac's name, where a schedule's commands run.
fn pending_of(p: api::Pending, hosted: bool, live: bool, mac: &str, named: Named) -> Pending {
    let keeps_answers = !p.questions.is_empty() && !p.exiting && !p.dialog && !p.no_message_answer && p.questions.iter().all(|q| q.form.as_ref().is_none_or(|f| *f == api::FormField::default()));
    let form = !p.questions.is_empty() && (hosted || p.questions.iter().any(|q| q.form.is_some()));
    // As the Mac's engine takes it (actions/prompts.rs `is_answerable_question`), which refuses
    // any other: a form field with a hint at all, even a blank one, wants particular words.
    let takes_words = |q: &api::Question| q.form.as_ref().is_none_or(|f| !f.choices_only && !f.secret && f.hint.is_none());
    let held_answers = !p.questions.is_empty() && p.cannot.is_none() && !p.exiting && !p.dialog && !p.no_message_answer && p.terminal.is_none() && p.move_to.is_none() && p.wake.is_none() && p.read.is_none() && p.leaves.is_none() && p.schedule.is_none() && !p.plan && !p.message && p.questions.iter().all(takes_words);
    // Only a call to allow: what reads as prose, or has a head of its own, isn't one.
    let call = hosted && p.questions.is_empty() && !p.plan && !p.message && p.move_to.is_none() && p.wake.is_none() && p.read.is_none() && p.leaves.is_none() && p.schedule.is_none();
    Pending {
        code: p.input.as_deref().filter(|_| call && p.link.is_none()).and_then(|input| code_ask(&p.label, input)),
        // One its Mac can't answer from here is only to read, as the Mac's box leaves it.
        link: p.link.as_deref().filter(|_| p.cannot.is_none()).map(|url| link_ask(url, &p)),
        schedule: p.schedule.as_ref().map(|a| scheduled::schedule_ask(a, mac)),
        held: p.held.iter().map(|m| held_of(m, named)).collect(),
        held_answers,
        instance: p.instance,
        // What an exit or a dialog of its harness's asks takes only its choices, as a form's field
        // can say of itself.
        questions: p.questions.iter().map(|q| Question { only_choices: p.exiting || p.dialog || q.form.as_ref().is_some_and(|f| f.choices_only), ..question_of(q, None) }).collect(),
        form,
        says: p.input.clone().filter(|says| form && !says.trim().is_empty()),
        label: pending_label(&p, named),
        move_to: p.move_to.as_ref().map(move_ask),
        wake: p.wake.as_ref().map(|w| wake_ask(w, live)),
        crossing: p.read.as_ref().map(|c| crossing_ask(c, false, "")).or_else(|| p.leaves.as_ref().map(|c| crossing_ask(c, true, p.input.as_deref().unwrap_or_default()))),
        id: p.id,
        input: p.input,
        cannot: p.cannot,
        // A link to open is opened before it's allowed, which Always would skip: its Mac offers
        // none, and a phone doesn't either.
        always: p.always && p.link.is_none(),
        always_rule: p.always_rule,
        no_once: p.no_once,
        accept_all: false,
        keeps_answers,
        plan: p.plan,
        message: p.message,
        exiting: p.exiting,
        dialog: p.dialog,
    }
}

/// What a request asks, as its card says it: a held message's label with the session it's from
/// (what's from its first quote on, “its title”) a link to that session, where its Mac named it
/// (`api::Pending::from_key`) and this phone lists it, as the Mac's SessionReply.tsx
/// `PendingLabel` does; the same for the session across a boundary group from this one, that its
/// agent asks to read or send to (`read`, `leaves`).
fn pending_label(p: &api::Pending, named: Named) -> String {
    let Some(at) = p.label.find('“') else { return p.label.clone() };
    // The name ends at its closing quote: a held wake's label goes on after it (" · skips
    // permission prompts"), which stays words, as the Mac's `PendingLabel` has it since 0.45. The
    // last one, since the Mac quotes a title as it is, and a title can quote something itself.
    let from = at + '“'.len_utf8();
    let end = p.label[from..].rfind('”').map_or(p.label.len(), |i| from + i + '”'.len_utf8());
    let (head, name, tail) = (&p.label[..at], &p.label[at..end], &p.label[end..]);
    let across = p.read.as_ref().or(p.leaves.as_ref()).map(|c| c.key.as_str());
    match p.from_key.as_deref().or(across).filter(|key| named(key).is_some()) {
        Some(key) => format!("{head}[{}]({}){tail}", md::escaped(name), session_link(key)),
        // Its sender's name, or the session across, as written, though not a link.
        None if p.message || across.is_some() => format!("{head}{}{tail}", md::escaped(name)),
        None => p.label.clone(),
    }
}

/// What you answered one question a session or a bot asked, as your answer's bubble has it
/// (QuestionList.tsx `answeredOf`): its header where it has one (the whole question for
/// VoiceOver), else its words, then what you picked or wrote, joined.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct AnswerLine {
    pub question: String,
    pub header: Option<String>,
    pub answer: String,
}

/// Your answers (`answers`, by question) to the questions `asked` asks (a call's, or a bot's ask), those first in its order,
/// then any it doesn't ask (QuestionList.tsx `answeredOf`); an answer with nothing in it is left out.
pub(crate) fn answer_lines(asked: &[api::Question], answers: &std::collections::BTreeMap<String, Vec<String>>) -> Vec<AnswerLine> {
    let given = |q: &str| answers.get(q).filter(|a| !a.is_empty()).map(|a| a.join(", "));
    let listed = asked.iter().filter_map(|q| {
        given(&q.question).map(|answer| AnswerLine { question: q.question.clone(), header: q.header.clone().filter(|h| !h.trim().is_empty()), answer })
    });
    let rest = answers
        .iter()
        .filter(|(q, a)| !a.is_empty() && !asked.iter().any(|k| &k.question == *q))
        .map(|(q, a)| AnswerLine { question: q.clone(), header: None, answer: a.join(", ") });
    listed.chain(rest).collect()
}

/// A question as the session asks it, with what was answered (`answers`, from the call's result)
/// sorted into the choices picked and your own words, as the Mac's QuestionList.tsx `picksOf`
/// does. Claude Code records several picks as a list, or, in older versions, as one string joined
/// with commas.
fn question_of(q: &api::Question, answers: Option<&std::collections::BTreeMap<String, Vec<String>>>) -> Question {
    question_with(q, answers, true)
}

/// `question_of`, with `joined` saying whether an answer may be several picks joined with commas,
/// as older Claude Code records them: a bot's answers come a pick or your words to a string, so
/// words of yours with a comma in them stay whole (bots.rs).
pub(crate) fn question_with(q: &api::Question, answers: Option<&std::collections::BTreeMap<String, Vec<String>>>, joined: bool) -> Question {
    let labels: std::collections::HashSet<&str> = q.options.iter().map(|o| o.label.as_str()).collect();
    let given = answers.and_then(|a| a.get(&q.question));
    let (mut picked, mut own) = (Vec::<String>::new(), Vec::<String>::new());
    for a in given.into_iter().flatten() {
        if labels.contains(a.as_str()) {
            picked.push(a.clone());
            continue;
        }
        let parts: Vec<&str> = if q.multi_select && joined { a.split(", ").collect() } else { Vec::new() };
        let known: Vec<&str> = parts.iter().copied().filter(|p| labels.contains(p)).collect();
        if known.is_empty() {
            own.push(a.clone());
            continue;
        }
        picked.extend(known.iter().map(|p| p.to_string()));
        let rest: Vec<&str> = parts.iter().copied().filter(|p| !labels.contains(p)).collect();
        if !rest.is_empty() {
            own.push(rest.join(", "));
        }
    }
    Question {
        question: q.question.clone(),
        header: q.header.clone(),
        options: q.options.iter().map(|o| QuestionChoice { label: o.label.clone(), description: choice_says(o), preview: ChoicePreview::of(o) }).collect(),
        multi_select: q.multi_select,
        answered: given.is_some(),
        picked,
        own,
        only_choices: q.form.as_ref().is_some_and(|f| f.choices_only),
        required: q.form.as_ref().is_some_and(|f| f.required),
        hint: q.form.as_ref().and_then(|f| f.hint.clone()).filter(|h| !h.trim().is_empty()),
        secret: q.form.as_ref().is_some_and(|f| f.secret),
    }
}

/// Which question Next goes to from the one showing (`at`), or none, where Answer takes its place,
/// by which have an answer (`answered`): the next without one, coming round from the first, so
/// each is asked before answering, as the Mac's QuestionList.tsx `nextQuestion` finds it. A form's
/// fields it can go without needn't be answered, though, and coming round to them would never
/// reach Answer (as the Mac's panel, whose ⌘⏎ goes on to them too): for a form, Next goes on to the
/// next without an answer after this one, then to one it can't go without that has none, and
/// otherwise Answer shows.
#[uniffi::export]
pub fn question_after(questions: Vec<Question>, answered: Vec<bool>, at: u32, form: bool) -> Option<u32> {
    let n = questions.len().min(answered.len());
    if !form {
        return ask_question_after(answered[..n].to_vec(), at);
    }
    let at = at as usize;
    if n < 2 {
        return None;
    }
    let open = |i: usize| !answered[i];
    (at + 1..n).find(|&i| open(i)).or_else(|| (1..n).map(|k| (at + k) % n).find(|&i| open(i) && questions[i].required)).map(|i| i as u32)
}

/// The same for a bot's ask, none of whose questions can be left (BotAsk.tsx, whose Answer waits for
/// all of them): the next without an answer after the one showing (`at`), coming round from the
/// first, or none, where Answer takes Next's place.
#[uniffi::export]
pub fn ask_question_after(answered: Vec<bool>, at: u32) -> Option<u32> {
    let n = answered.len();
    (1..n).map(|k| (at as usize + k) % n).find(|&i| !answered[i]).map(|i| i as u32)
}

/// Whether a field's words went from `before` to `after` by Return alone, which one that grows with its
/// words takes as a line break rather than as being submitted: a line break came where the cursor was,
/// or in place of what was selected, and nothing else did. Words pasted with a line break in them are
/// words, whatever they replaced, and so is taking out some of those that have one already.
#[uniffi::export]
pub fn return_pressed(before: String, after: String) -> bool {
    let (before, after): (Vec<char>, Vec<char>) = (before.chars().collect(), after.chars().collect());
    let breaks = |words: &[char]| words.iter().filter(|&&c| c == '\n').count();
    breaks(&after) == breaks(&before) + 1
        && after.iter().enumerate().filter(|&(_, &c)| c == '\n').any(|(i, _)| {
            let (ahead, behind) = (&after[..i], &after[i + 1..]);
            before.starts_with(ahead) && before[ahead.len()..].ends_with(behind)
        })
}

/// What holds Answer back for a form's questions, as a sentence, or none: the fields it can't go
/// without (`Question::required`) that `answers` leaves unanswered, by their headers, as the Mac's
/// Answer button says under the pointer (QuestionList.tsx `missing`). Its Mac refuses such an
/// answer too, saying the same.
#[uniffi::export]
pub fn answers_missing(questions: Vec<Question>, answers: Vec<QuestionAnswer>) -> Option<String> {
    let answered = |q: &Question| answers.iter().any(|a| a.question == q.question && a.picks.iter().any(|p| !p.trim().is_empty()));
    let missing: Vec<String> = questions
        .iter()
        .filter(|q| q.required && !answered(q))
        .map(|q| format!("\u{201c}{}\u{201d}", q.header.as_deref().filter(|h| !h.is_empty()).unwrap_or(&q.question)))
        .collect();
    (!missing.is_empty()).then(|| format!("Answer {} first: the form needs it", missing.join(", ")))
}

/// Whether the conversation's last item is the line of the call the card below shows (`pending`),
/// questions to answer or a call to allow, as the Mac's questionsBox.ts `showsCall` tells it: a
/// call with no answer yet that asks the same. The conversation then leaves its line out, which
/// would say it again just above the card: the card stands in its place at the conversation's end,
/// and folded, its head still says the questions and opens them (the Mac's since 2026-11-13). Once
/// answered, it's a line like any other.
///
/// A call to allow is known by its id where the card's and the line's are the same one (ACP's
/// `toolCallId`), else by what it asks: a session can wait on two calls at once (a subagent's and
/// its own), and the card shows the one asked first where the conversation's last is the latest,
/// which keeps its line. Questions by their words and choices, not by headers nor by whether one
/// takes several, which a background job's record doesn't say (the engine's claude/registry.rs
/// `job_questions`), those its Mac can't answer for you too, which the card lists to read. A call
/// to allow by its tool and its input (`calledOf`): by the
/// tool's name rather than the whole label, since a permission prompt and the session's record
/// can word or cut it differently (`run_command · …` and `Run command · …`, `Bash` and `Shell`),
/// and the input as well, since an MCP tool's label is its name alone; one with no input by its
/// whole label. Where they differ, the line stays.
#[uniffi::export]
pub fn card_shows(last: Item, pending: Pending) -> bool {
    fn asked(questions: &[Question]) -> Vec<(&str, Vec<&str>)> {
        questions.iter().map(|q| (q.question.trim(), q.options.iter().map(|o| o.label.trim()).collect())).collect()
    }
    fn called(label: &str, input: &Option<String>) -> (String, String) {
        let input = input.as_deref().unwrap_or("").trim();
        (if input.is_empty() { label.trim().to_string() } else { tool_name(label) }, input.to_string())
    }
    // A result with no output (Codex's carry only the call's id) still ends the call.
    let waiting = last.kind == ItemKind::Tool && !last.done && !last.failed && !last.questions.iter().any(|q| q.answered);
    if !waiting {
        return false;
    }
    if !pending.questions.is_empty() {
        return asked(&last.questions) == asked(&pending.questions);
    }
    if !last.questions.is_empty() {
        return false;
    }
    last.call.as_deref().is_some_and(|id| !id.is_empty() && id == pending.id) || called(&last.text, &last.input) == called(&pending.label, &pending.input)
}

/// A tool's name from its line, without the summary or code after ` · `, so `run_command · …`
/// and `Run command · …` name the same tool while `linear · create_issue` and
/// `linear · delete_issue` stay apart; a shell's under one name, as the Mac's questionsBox.ts
/// `toolName` has it.
fn tool_name(label: &str) -> String {
    let label = label.trim();
    let word = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    // An MCP server's tool, `server · tool`, keeps both.
    let base = match label.split_once(" \u{b7} ") {
        Some((server, tool)) if word(server) && word(tool) => label,
        Some((name, _)) => name,
        None => label,
    };
    let base = match base.get(..5) {
        Some(head) if head.eq_ignore_ascii_case("mcp__") => &base[5..],
        _ => base,
    };
    let mut head = String::new();
    for c in base.replace("__", " \u{b7} ").chars() {
        let c = if c == '_' || c == '-' || c.is_whitespace() { ' ' } else { c };
        if !(c == ' ' && head.ends_with(' ')) {
            head.push(c);
        }
    }
    let head = head.to_lowercase();
    match head.as_str() {
        "bash" | "shell" | "run command" | "exec command" => "shell".into(),
        _ => head,
    }
}

/// How to answer what a session waits on.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Allow,
    /// Allow this, and calls like it from now on.
    Always,
    Deny,
}

/// A session's side conversation: a throwaway copy of its conversation on its Mac, answering
/// what's asked on the side while the session carries on and never hears of it (the Mac's
/// side.rs). A session has one open at a time; closed, it's kept on its Mac to read.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SideConversation {
    /// Which of the session's it is: a question goes on in it by this (`ask_side`'s `from`).
    pub id: String,
    pub turns: Vec<SideTurn>,
    /// Its copy is answering.
    pub running: bool,
    /// Its copy is gone (it sat idle, or stopped): the next question goes to a new one, told what
    /// was said.
    pub ended: bool,
    /// Closed while its copy answered: it answers what it was asked, and is only read after.
    pub closed: bool,
    /// Its copy answers, and its Mac stops it (`Conversation::stop_side`) and takes a question
    /// into the turn it's on (`ask_side`'s `now`) from here, as the Mac's side strip does since
    /// 0.47 (c5b4839e): the turn it's on carries an id, which only a Mac that knows those
    /// requests gives (`proto::SIDE_CONTROLS`). A Mac before then queues what's asked, and
    /// neither stops nor steers it from another device.
    pub controls: bool,
    /// Which change on its Mac this is (`Side::rev`, 0.47 and later; 0 from a Mac before), which
    /// tells it from what was read of it before (`side_past_shown`).
    pub rev: u64,
}

impl From<api::Side> for SideConversation {
    fn from(s: api::Side) -> SideConversation {
        let controls = side_controls(s.running, &s.turns);
        SideConversation { id: s.id, turns: s.turns.into_iter().map(SideTurn::from).collect(), running: s.running, ended: s.ended, closed: s.closed, controls, rev: s.rev }
    }
}

/// One question on the side, and its answer.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SideTurn {
    /// Its id on its Mac, which acts on it while it's queued by it (`Conversation::steer_side`,
    /// `unqueue_side`); none from a Mac before 0.47, which gives none.
    pub id: Option<String>,
    pub question: String,
    /// The answer so far, in Markdown.
    pub answer: String,
    /// What the copy did to answer: its tool calls, a line each, in order.
    pub tools: Vec<String>,
    /// The tool it's running now, as a line.
    pub tool: Option<String>,
    pub done: bool,
    /// Why it ended without an answer, or with half of one.
    pub error: Option<String>,
    /// When it was asked.
    pub at: i64,
}

impl From<api::SideTurn> for SideTurn {
    fn from(t: api::SideTurn) -> SideTurn {
        SideTurn { id: t.id, question: t.question, answer: t.answer, tools: t.tools, tool: t.tool, done: t.done, error: t.error, at: t.at }
    }
}

/// The line under a side conversation's turn that hasn't its answer yet, as the Mac's side.ts
/// `turnState` says it: the turn the copy is on works, under the tool it runs and the answer as it
/// comes, with how long since it was asked, until it's answered, so a copy minutes into a slow
/// command reads as working rather than stalled; one asked after it waits its turn.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SideTurnLine {
    /// It waits for the turn before it: said plainly ("Queued"), with no mark or clock.
    pub waits: bool,
    /// What it says before the clock: "Reading the conversation" until the copy has done or said
    /// anything, and nothing once it has, the mark and the clock saying it works (side.ts
    /// `turnState`).
    pub words: Option<String>,
    /// When it was asked, for the clock beside a turn at work: none for one kept from before its
    /// Mac noted the time.
    pub since: Option<i64>,
    /// A queued one's id, where its Mac sends it now, or takes it out to edit or drop, from here
    /// (SideStrip.tsx `QueuedRow`: Send now, Edit, Remove): none from a Mac before 0.47, which
    /// gives queued questions no id.
    pub queued: Option<String>,
}

/// What the line under `turn` says while its side conversation's copy answers. `current` is the
/// turn the copy is on, the first not answered. As the Mac's side.ts `turnState` says it, since
/// 2026-11-18 (82313c24, 18718361): that it reads the conversation until the copy has done or said
/// anything, then only the mark and how long since it was asked, the tool it runs and the answer
/// as it comes showing above; one asked after it is Queued.
#[uniffi::export]
pub fn side_turn_line(turn: SideTurn, current: bool) -> Option<SideTurnLine> {
    if turn.done {
        return None;
    }
    if !current {
        return Some(SideTurnLine { waits: true, words: Some("Queued".into()), since: None, queued: turn.id });
    }
    let begun = !turn.answer.is_empty() || turn.tool.is_some() || !turn.tools.is_empty();
    let words = (!begun).then(|| "Reading the conversation".to_string());
    Some(SideTurnLine { waits: false, words, since: (turn.at > 0).then_some(turn.at), queued: None })
}

/// A side conversation as its Mac keeps it, to read once it's closed: the latest first in the list
/// of a session's earlier ones.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SideKept {
    pub id: String,
    pub started_at: i64,
    /// When it was last asked or answered.
    pub last_at: i64,
    pub turns: Vec<SideTurn>,
    /// Closed while its copy answered, and answering still (`Conversation::side_closing`).
    pub answering: bool,
    /// Answering still, and its Mac stops and steers it from here, as `SideConversation::controls`
    /// says of one it told of: read before its Mac tells of it again, which a copy waiting on a
    /// long command may not for a while.
    pub controls: bool,
    /// The change its Mac had last told of it closed answering as the read of it set out
    /// (`SideConversation::rev`, `told_before`), 0 where it had told of none: one told of since,
    /// while the read was on its way too, is later than what was read, and one it told of before
    /// isn't (`side_past_shown`).
    pub told: u64,
}

/// Whether a side conversation's copy, answering, is stopped and steered from here: the turn it's
/// on carries an id, which only a Mac that knows those requests gives (`proto::SIDE_CONTROLS`).
fn side_controls(answering: bool, turns: &[api::SideTurn]) -> bool {
    answering && turns.iter().find(|t| !t.done).is_some_and(|t| t.id.is_some())
}

/// What its Mac had told of each side conversation (by id, the change it last told of) as a read
/// of the kept ones set out (`SideKept::told`), the ones it had told nothing of left out.
fn told_before(revs: impl Iterator<Item = (String, u64)>) -> std::collections::HashMap<String, u64> {
    revs.filter(|(_, rev)| *rev > 0).collect()
}

/// The kept side conversations a read can't place against what its Mac told of them, by id: ones
/// it lists answering that its Mac has told of (`cached`, the change it last told of), with
/// nothing noted of them as the read set out (`told`), since this phone didn't know their ids
/// then (closed elsewhere since the sheet last read them). What was told of one may be from before
/// the read or while it was on its way. The read is asked again with their ids known; where that
/// doesn't go through, the first read stands (`settle_unplaced`).
fn unsettled_sides(kept: &[api::SideKept], told: &std::collections::HashMap<String, u64>, cached: impl Fn(&str) -> u64) -> Vec<String> {
    kept.iter().filter(|k| k.answering && !told.contains_key(&k.id) && cached(&k.id) > 0).map(|k| k.id.clone()).collect()
}

/// A read that stands though some of it couldn't be placed (`unsettled_sides`) shows those as
/// read, what its Mac told of them by now taken for no later (`told`), and offers no Stop or Send
/// now for them until it tells of them again.
fn settle_unplaced(kept: &mut [SideKept], unplaced: &[String], cached: impl Fn(&str) -> u64) {
    for k in kept.iter_mut().filter(|k| unplaced.contains(&k.id)) {
        k.told = cached(&k.id);
        k.controls = false;
    }
}

/// What one of a session's side conversations from before shows as it's read (`side_past_shown`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SidePastShown {
    pub turns: Vec<SideTurn>,
    /// Its copy is answering still.
    pub running: bool,
    /// Its Mac stops and steers it from here (`SideConversation::controls`).
    pub controls: bool,
}

/// What one of a session's side conversations kept on its Mac shows as it's read: as kept
/// (`kept`, from `Conversation::earlier_sides`), or as its Mac last told of it closed while its
/// copy answered (`closing`, `Conversation::side_closing`), whichever is the later. What its Mac
/// told of since the read (a change it hadn't told of then, `SideKept::told`) is later, with the
/// answer as it comes; what it had told of by then is no later than the read, which a reconnect
/// can leave behind it (a question it took up or one taken out meanwhile). From a Mac before 0.47,
/// whose side conversations say no change and take no question out, the one told of is the later
/// where it has as many turns or more (the kept one read before it closed, as far as answered).
#[uniffi::export]
pub fn side_past_shown(kept: SideKept, closing: Option<SideConversation>) -> SidePastShown {
    if let Some(c) = closing {
        let at = |running, turns: &[SideTurn], rev| SideAt { running, turns: turns.len() as u32, rev };
        if told_later(at(kept.answering, &kept.turns, kept.told), at(c.running, &c.turns, c.rev)) {
            return SidePastShown { turns: c.turns, running: c.running, controls: c.controls };
        }
    }
    SidePastShown { turns: kept.turns, running: kept.answering, controls: kept.controls }
}

/// Where a side conversation stands, as its speech bubble draws it (the Mac's lanes.ts `sideStatus`):
/// with dots, filled, or an outline.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideStands {
    /// Its copy answers.
    Answering,
    /// It answered, and you haven't seen it.
    Unseen,
    Answered,
}

/// A side conversation as far as where it stands goes (`side_stands`), without what was said in it.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideAt {
    /// Its copy answers.
    pub running: bool,
    pub turns: u32,
    /// The change its Mac told of it (`SideConversation::rev`), or for one kept, had told of by then
    /// (`SideKept::told`).
    pub rev: u64,
}

/// Whether what its Mac told of a side conversation closed as it answered (`told`) is later than what was
/// read of it where the kept ones are (`side_past_shown` says why).
fn told_later(kept: SideAt, told: SideAt) -> bool {
    if told.rev > 0 { told.rev != kept.rev } else { told.turns >= kept.turns }
}

/// Where one of a session's side conversations kept on its Mac stands, by its `id`: as `kept`, or as its
/// Mac told of it (`told`): the open one always, and one closed as it answered where that's the later.
/// `unseen` is the answer the session waits on you to see (`SessionRow::side_answer`), which its Mac takes
/// off once you've seen the session. That's the latest: a Mac doesn't say of one before it whether you've
/// seen it.
#[uniffi::export]
pub fn side_stands(id: String, kept: SideAt, told: Option<SideAt>, is_open: bool, unseen: Option<SideAnswer>) -> SideStands {
    let now = told.filter(|t| is_open || told_later(kept, *t)).unwrap_or(kept);
    match now.running {
        true => SideStands::Answering,
        false if unseen.is_some_and(|a| a.id == id) => SideStands::Unseen,
        false => SideStands::Answered,
    }
}

/// A session's conversation as far as it's been read: a page back from the newest, older pages
/// as you scroll up, and what came after as the session goes on. Each call returns the whole of
/// it, oldest first, for the list to show as is.
#[derive(uniffi::Object)]
pub struct Conversation {
    client: Client,
    device: String,
    key: String,
    st: Mutex<Thread>,
    /// Where it's saved as it's read (`kept`), and the session's key here and record then.
    saved: PathBuf,
    remote: String,
    continues: Option<String>,
    /// Its Mac's build when it was opened (`kept::Saved::mac`).
    mac: String,
    watched: Watched,
    commands: run::Commands,
    /// The archived sessions read from Macs that keep them off their feeds, which a link can name,
    /// and Swift's change signal, for when one asked for comes.
    archive: Arc<Mutex<archive::Archive>>,
    nudge: archive::Nudge,
    put_back: returned::Shared,
    /// The side conversations the last read of its kept ones listed, by id (`earlier_sides`):
    /// what its Mac had told of each is noted before the next read asks.
    sides_read: Mutex<Vec<String>>,
    /// The wholes of cut outputs read, the core's (`Wholes`).
    wholes: Arc<Wholes>,
    /// The reply it's writing as each page that follows it showed it last, by its lease, and what
    /// left it (`live`).
    writing: Mutex<std::collections::HashMap<u64, live::LiveReply>>,
    /// The files its replies name, and which of them are there (`find_named`).
    looks: Mutex<named::Looks>,
}

#[derive(Default)]
struct Thread {
    loaded: bool,
    items: Vec<api::Item>,
    before: Option<u64>,
    after: u64,
    /// Pages read back looking for the prompt behind the oldest shown, by the place each was asked
    /// for: scrolling up takes them from here instead of asking the Mac again.
    read_back: std::collections::HashMap<u64, api::Page>,
    /// The prompt found behind the oldest read, for the place it was looked for from and whose the
    /// session's first prompt was taken to be then (`look_back`), which the feed may say only later.
    behind: Option<(Option<u64>, briefs::Opened, Option<Item>)>,
    /// When its Mac was last read.
    read_at: Option<std::time::Instant>,
    /// The steps messages sent from here were read back as, each that message's for good, so none
    /// sent after it is taken for it (`sent::read_back`).
    claimed: std::collections::HashSet<sent::Place>,
}

impl Thread {
    /// Which of the messages sent from here it has now, or went on past (`sent::read_back`), by its
    /// items as read: an orchestrator's run that found nothing folds Codealong's message into a line
    /// (`fold_quiet_runs`), and one sent from here (Send now) is in it all the same. Read off the
    /// items themselves, not the list they make (`shown`), which it would build again each time
    /// it's asked. The step each was read back as is its own from then on.
    fn sends_in_record(&mut self, sends: Vec<SentAt>, header: bool) -> Vec<String> {
        if !self.loaded {
            return Vec::new();
        }
        let found = sent::read_back(sends, &self.items, &self.claimed, header);
        self.claimed.extend(found.iter().filter_map(|(_, step)| *step));
        found.into_iter().map(|(id, _)| id).collect()
    }

    /// Takes a page in: older pages go in front, newer ones after, and anything already here
    /// (a page can overlap the last) isn't taken twice, but for a message the session has taken
    /// back since, which says so. Only that is taken: two reads can answer out of order, and once
    /// taken back, a message stays so.
    fn take(&mut self, page: api::Page, older: bool) {
        let have: std::collections::HashMap<(u64, u32), usize> = self.items.iter().enumerate().map(|(at, i)| ((i.cursor, i.n), at)).collect();
        let mut fresh: Vec<api::Item> = Vec::new();
        for i in page.items {
            match have.get(&(i.cursor, i.n)) {
                Some(&at) => self.items[at].withdrawn |= i.withdrawn,
                None => fresh.push(i),
            }
        }
        if older {
            self.items.splice(0..0, fresh);
            self.before = page.before;
        } else {
            self.items.extend(fresh);
            self.after = page.after.max(self.after);
            if !self.loaded {
                self.before = page.before;
            }
        }
        self.loaded = true;
    }

    /// The items as the list shows them: each result folded into the call it answers, when that
    /// call has been read; a result whose call is further back waits for it. Your answers on a
    /// result are an item of their own where it is, the call read or not (`Item::answers`).
    fn shown(&self, named: Named) -> Vec<Item> {
        let mut results: std::collections::HashMap<&str, &api::Item> = std::collections::HashMap::new();
        for i in self.items.iter().filter(|i| i.kind == "result") {
            if let Some(id) = &i.id {
                results.insert(id.as_str(), i);
            }
        }
        // The calls read, for the questions answers answer.
        let calls: std::collections::HashMap<&str, &api::Item> = self.items.iter().filter(|i| i.kind == "tool").filter_map(|i| Some((i.id.as_deref()?, i))).collect();
        let went_on = gone_on(&self.items);
        // Anything above what's been read may be the agent's.
        let mut answered = self.before.is_some();
        // When the last item that said when came: one that doesn't say goes by it, as the Mac's
        // thread does.
        let mut last_at = 0;
        self.items
            .iter()
            .filter_map(|i| {
                if matches!(i.kind.as_str(), "agent" | "tool") {
                    answered = true;
                }
                if i.at > 0 {
                    last_at = i.at;
                }
                let editable = i.kind == "you" && answered && !i.withdrawn && !i.earlier && i.input.is_none() && !i.text.trim().is_empty();
                if i.kind == "result" && !i.answers.is_empty() {
                    let asked = i.id.as_deref().and_then(|id| calls.get(id)).map_or(&[][..], |c| &c.questions[..]);
                    return Some(Item::answers(i, answer_lines(asked, &i.answers)));
                }
                let kind = item_kind(&i.kind)?;
                // A call's output is its result's; so is what a command you ran in the session's
                // shell (`!`) printed, which comes as a result of your prompt.
                let result = matches!(kind, ItemKind::Tool | ItemKind::You).then(|| i.id.as_deref().and_then(|id| results.get(id))).flatten();
                // Your answers to its questions are on the call's result.
                let answers = result.map(|r| &r.answers).filter(|a| !a.is_empty()).or(Some(&i.answers).filter(|a| !a.is_empty()));
                // What has the output it shows: its result, where that has one.
                let printed = result.copied().filter(|r| r.output.is_some()).unwrap_or(i);
                let failed = i.failed || result.is_some_and(|r| r.failed);
                let done = kind != ItemKind::Tool || result.is_some() || i.output.is_some();
                let link = i.link.as_ref().or(result.and_then(|r| r.link.as_ref()));
                Some(Item {
                    id: item_id(i),
                    call: i.id.clone().filter(|_| kind == ItemKind::Tool),
                    at: i.at,
                    kind,
                    text: i.text.clone(),
                    from: i.from.clone(),
                    input: i.input.clone(),
                    output: printed.output.clone(),
                    failed,
                    line: (kind == ItemKind::Tool).then(|| steps::call_line(&i.text, i.about.as_deref(), i.input.as_deref(), printed.output.as_deref(), failed)),
                    gone_on: went_on.contains(&(i.cursor, i.n)),
                    done,
                    result_at: result.map_or(0, |r| r.at),
                    withdrawn: i.withdrawn,
                    questions: i.questions.iter().map(|q| question_of(q, answers)).collect(),
                    answers: Vec::new(),
                    link: link.map(|l| WebLink { url: l.url.clone(), title: l.title.clone(), note: l.note.clone() }),
                    files: SentFile::of_call(i),
                    caption: i.sent.as_ref().and_then(|s| s.caption.clone()),
                    presents: kind == ItemKind::Tool && done && !failed && link.is_none() && i.sent.as_ref().is_some_and(|s| !s.files.is_empty()),
                    editable,
                    fork: None,
                    card: Card::of(i, last_at, named),
                    ran_note: result.filter(|_| kind == ItemKind::You && i.input.is_some()).map(|r| r.text.trim()).filter(|t| !t.is_empty()).map(String::from),
                    blocked: i.blocked.as_ref().map(blocked::BlockedReply::from),
                    clipped: (printed.output.is_some() && printed.output_clipped).then_some(Clipped { cursor: printed.cursor, n: printed.n, record: None }),
                })
            })
            .collect()
    }
}

/// The calls among `items` their agent went on from, by their place (turnFolds.ts `gotPast`): it
/// said or ran something once it had what came of them, in their turn, as it did after nearly every
/// one that failed. One its turn stops at, or that the turn under way is still at, isn't, nor is
/// one of several run together that it hadn't gone on from, which goes by where its result is.
fn gone_on(items: &[api::Item]) -> std::collections::HashSet<(u64, u32)> {
    let mut past = std::collections::HashSet::new();
    // Whether it went on after each call's result, by the call's id, where that's an item of its own.
    let mut after: std::collections::HashMap<&str, bool> = std::collections::HashMap::new();
    let mut more = false;
    for i in items.iter().rev() {
        match i.kind.as_str() {
            "result" if !i.answers.is_empty() => more = false,
            "result" => {
                if let Some(id) = i.id.as_deref() {
                    after.insert(id, more);
                }
            }
            "agent" | "tool" => {
                if i.id.as_deref().and_then(|id| after.get(id).copied()).unwrap_or(more) {
                    past.insert((i.cursor, i.n));
                }
                more = true;
            }
            _ => more = false,
        }
    }
    past
}

/// How a message sent from here went, as its Mac said.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SendOutcome {
    /// What happened, in a sentence; empty when there's nothing to say.
    pub message: String,
    /// The id its harness holds it under until the session's turn ends (the Codex app's queue):
    /// it's queued while the session's `queued` has that id.
    pub queued: Option<String>,
    /// The way in failed after it may have put it in the session (its terminal didn't confirm
    /// the typing), so it counts as sent without being sure, and `message` says where to look:
    /// sent again, the session could have it twice.
    pub uncertain: bool,
    /// It went to the session's bot instead, which takes it in the session it keeps going now, as
    /// `message` says: nothing comes of it in this one. Macs before 0.52 say so only in `message`.
    pub to_bot: bool,
}

impl From<api::Sent> for SendOutcome {
    fn from(s: api::Sent) -> SendOutcome {
        SendOutcome { message: s.message, queued: s.queued, uncertain: s.uncertain, to_bot: s.to_bot }
    }
}

/// How a switch of a session's mode went: what happened, in a sentence, and the mode it's in now,
/// by its id, which isn't always the one asked for (an agent puts a session whose model doesn't
/// take Auto in Accept edits instead).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ModeSwitch {
    pub message: String,
    pub mode: String,
}

impl Item {
    /// Your answers (`lines`) on the call's result `r`, where it is: an `Answers` item, a message of
    /// yours that says them, as the Mac's answers row does, though the call is further back.
    fn answers(r: &api::Item, lines: Vec<AnswerLine>) -> Item {
        Item {
            id: item_id(r),
            call: None,
            at: r.at,
            kind: ItemKind::Answers,
            text: String::new(),
            from: None,
            input: None,
            output: None,
            failed: false,
            line: None,
            gone_on: false,
            done: true,
            result_at: 0,
            withdrawn: false,
            questions: Vec::new(),
            answers: lines,
            link: None,
            files: Vec::new(),
            caption: None,
            presents: false,
            editable: false,
            fork: None,
            card: None,
            ran_note: None,
            blocked: None,
            clipped: None,
        }
    }
}

/// What a conversation's item of `kind` (`api::Item::kind`) shows as; none for a result, which
/// shows with its call, and one whose call is further back waits for it (your answers on one
/// are an item of their own, `Item::answers`).
fn item_kind(kind: &str) -> Option<ItemKind> {
    Some(match kind {
        "you" => ItemKind::You,
        "agent" => ItemKind::Agent,
        "tool" => ItemKind::Tool,
        "note" => ItemKind::Note,
        "peer" => ItemKind::Peer,
        "codealong" => ItemKind::Codealong,
        "result" => return None,
        _ => ItemKind::Note,
    })
}

/// How the line Codealong's own messages start with begins and ends, as its Mac words it (the
/// engine's glance.rs `header`: `[Codealong · PR news · not from your user; reply here]`).
const CODEALONG_HEADER_OPENS: &str = "[Codealong \u{b7} ";
const CODEALONG_HEADER_ENDS: &str = "not from your user; reply here]";

/// The first build whose record reads that line as Codealong's (ac25fcba, in 0.43.0); one before
/// records a prompt that starts with it as yours.
const CODEALONG_HEADER_SINCE: (u32, u32, u32) = (0, 43, 0);

/// The line over what you said out loud to a session that talks with you (marks.rs `OUT_LOUD`):
/// Codealong's message too, as its Mac's record has it.
const CODEALONG_OUT_LOUD: &str = "[Codealong \u{b7} your user, out loud; reply here]";

/// How the line over your own words that Codealong passes on to a helper begins and ends (marks.rs
/// `GIVEN_OPENS`, `given_header`, on Macs from 0.60): your answer to an ask a bot made for it, or
/// your go-ahead its parent handed on. Codealong's message too, as its Mac's record has it.
const CODEALONG_GIVEN_OPENS: &str = "[Codealong \u{b7} your user's words, given to ";
const CODEALONG_GIVEN_ENDS: &str = "; reply here]";

/// How that line was worded before 2026-12-05 (glance.rs `FROM_CODEALONG_ITSELF_BEFORE`, which
/// both its wordings start with), which a message held from before may still start with.
const BY_CODEALONG: &str = "Codealong sent this by itself, as your user set it up to; it isn't something your user wrote.";

/// Whether a Mac records `text` as Codealong's message: it starts with the line Codealong's own
/// messages start with, as worded before, or now where that Mac reads it (`header`), or the one
/// over what you said out loud or gave a helper, as its transcript.rs and the Mac's aheadModel.ts `fromCodealong`
/// tell. A prompt that only starts as the line does is yours.
fn from_codealong(text: &str, header: bool) -> bool {
    let t = text.trim_start();
    let line = t.split('\n').next().unwrap_or("").trim_end();
    // The lines over your words went in with talks and with passing them on themselves, so a message
    // held under one is held by a Mac that reads it.
    line == CODEALONG_OUT_LOUD || (line.starts_with(CODEALONG_GIVEN_OPENS) && line.ends_with(CODEALONG_GIVEN_ENDS)) || (header && line.starts_with(CODEALONG_HEADER_OPENS) && line.ends_with(CODEALONG_HEADER_ENDS)) || t.starts_with(BY_CODEALONG)
}

/// An item's id, the same whichever page it was read in.
fn item_id(i: &api::Item) -> String {
    format!("{}:{}", i.cursor, i.n)
}

/// Reads back from `at` a page at a time, through `read`, for your latest prompt there. Not the
/// session's very first prompt where it isn't yours (`opened`): a schedule's to an orchestrator,
/// whose run folds away where it found nothing (`fold_quiet_runs`), so pinned it would sit over a
/// line it can't be found in (the Mac's SessionThread.tsx, since 2026-11-29), or a brief. The first
/// page is the one with none before it, as the fold has it; a page a Mac's pager stopped at that
/// prompt, short of the record's header lines, still has one, on the Mac too.
fn look_back(mut at: Option<u64>, opened: &briefs::Opened, mut read: impl FnMut(u64) -> Result<api::Page, CoreError>) -> Result<Option<Item>, CoreError> {
    for _ in 0..LOOK_BACK {
        let Some(cursor) = at else { return Ok(None) };
        let page = read(cursor)?;
        if let Some(found) = prompt_in(&page, opened) {
            return Ok(Some(found));
        }
        at = page.before;
    }
    Ok(None)
}

/// What `prompt_before` found before from `before`, looked for in a session opened as `opened`;
/// None where it hasn't looked from there that way.
fn looked_for(behind: &Option<(Option<u64>, briefs::Opened, Option<Item>)>, before: Option<u64>, opened: &briefs::Opened) -> Option<Option<Item>> {
    behind.as_ref().filter(|(from, was, _)| *from == before && was == opened).map(|(_, _, found)| found.clone())
}

/// The latest of your prompts in a page; not the one that opened the session where it isn't yours
/// (`look_back`).
fn prompt_in(page: &api::Page, opened: &briefs::Opened) -> Option<Item> {
    let theirs = opened.place(&page.items, page.before.is_none());
    page.items.iter().enumerate().rev().find(|(n, i)| i.kind == "you" && theirs != Some(*n)).map(|(_, i)| Item {
        id: item_id(i),
        call: None,
        at: i.at,
        kind: ItemKind::You,
        text: i.text.clone(),
        from: None,
        // A command you ran is pinned as it was typed, led by its `!`, not as the report its Mac
        // keeps in its text (SessionThread.tsx `pinText`).
        input: i.input.clone(),
        output: None,
        failed: false,
        line: None,
        gone_on: false,
        done: true,
        result_at: 0,
        withdrawn: i.withdrawn,
        questions: Vec::new(),
        answers: Vec::new(),
        link: None,
        files: Vec::new(),
        caption: None,
        presents: false,
        editable: false,
        fork: None,
        card: None,
        ran_note: None,
        blocked: None,
        clipped: None,
    })
}

/// The paragraph that ends Codealong's message for a schedule's run, saying which schedule it's
/// from (the main repo's runner.rs `prompt_of`), whatever the schedule tells it before: a fresh
/// session's first prompt is recorded as yours, so a run that started it is told by this.
fn from_schedule(text: &str) -> bool {
    text.rfind("\n\nThis comes from the schedule \u{201c}").is_some_and(|at| !text[at + 2..].contains('\n'))
}

/// A reply that says there's nothing to say: a dash, as an orchestrator (or a session hearing a
/// meeting) is asked to answer when it has nothing for you (listening.ts `saysNothing`).
fn says_nothing(reply: &str) -> bool {
    let r = reply.trim().trim_matches(|c: char| matches!(c, '`' | '*' | '.')).trim();
    matches!(r, "" | "-" | "\u{2013}" | "\u{2014}" | "--")
}

/// An orchestrator's conversation with each run that found nothing to tell you folded into a
/// line, as the Mac's thread folds them (orchestrators.ts `foldQuietRuns`): Codealong's message
/// that woke it, what it did, and its reply, a dash (`says_nothing`). Such runs in a row fold
/// into one line. A run that told you something, asked you something (its questions and your
/// answers stay in view), or that's still going stays as it is. `from_start`: the items begin
/// with the session's first prompt, which is a run's where a schedule's run started it.
fn fold_quiet_runs(items: Vec<Item>, from_start: bool) -> Vec<Item> {
    let starts_run = |it: &Item, i: usize| it.kind == ItemKind::Codealong || (from_start && i == 0 && it.kind == ItemKind::You && from_schedule(&it.text));
    let mut out: Vec<Item> = Vec::new();
    // Where the line the last runs folded into is in `out`, and how many runs it holds, while
    // nothing has come after it.
    let mut fold: Option<(usize, u32)> = None;
    let mut i = 0;
    while i < items.len() {
        // A run is what Codealong told it and everything up to the next message to it.
        let mut end = i + 1;
        if starts_run(&items[i], i) {
            while end < items.len() && !matches!(items[end].kind, ItemKind::Codealong | ItemKind::You | ItemKind::Peer) {
                end += 1;
            }
        }
        let run = &items[i..end];
        // Its last step: a reply that ends it, or a call it's still making.
        let last = run.iter().rev().find(|x| matches!(x.kind, ItemKind::Agent | ItemKind::Tool));
        let asked = run.iter().any(|x| !x.questions.is_empty() || x.kind == ItemKind::Answers);
        let quiet = starts_run(&items[i], i) && !asked && last.is_some_and(|x| x.kind == ItemKind::Agent && says_nothing(&x.text));
        match (quiet, fold) {
            (false, _) => {
                out.extend(run.iter().cloned());
                fold = None;
            }
            (true, Some((at, runs))) => {
                out[at].text = format!("Looked {} times: nothing new", runs + 1);
                fold = Some((at, runs + 1));
            }
            (true, None) => {
                let first = &items[i];
                fold = Some((out.len(), 1));
                out.push(Item {
                    id: first.id.clone(),
                    call: None,
                    at: first.at,
                    kind: ItemKind::Note,
                    text: "Looked: nothing new".into(),
                    from: None,
                    input: None,
                    output: None,
                    failed: false,
                    line: None,
                    gone_on: false,
                    done: true,
                    result_at: 0,
                    withdrawn: false,
                    questions: Vec::new(),
                    answers: Vec::new(),
                    link: None,
                    files: Vec::new(),
                    caption: None,
                    presents: false,
                    editable: false,
                    fork: None,
                    card: None,
                    ran_note: None,
                    blocked: None,
                    clipped: None,
                });
            }
        }
        i = end;
    }
    out
}

impl Conversation {
    /// Whether it's an orchestrator's session (`Session::orchestrator`), whose runs that found
    /// nothing fold (`fold_quiet_runs`).
    fn orchestrating(&self) -> bool {
        self.client.with_feeds(|feeds| {
            feeds.iter().filter(|(d, _)| d.short == self.device || d.key == self.device).flat_map(|(_, r)| r.lanes.iter().flat_map(|l| l.sessions.iter())).any(|s| s.key == self.key && s.orchestrator.is_some())
        })
    }

    /// Whose its first prompt is, where it isn't one of yours, as its Mac's feed says of it now.
    fn opened(&self) -> briefs::Opened {
        self.client.with_feeds(|feeds| {
            feeds.iter().filter(|(d, _)| d.short == self.device || d.key == self.device).flat_map(|(_, r)| r.lanes.iter().flat_map(|l| l.sessions.iter())).find(|s| s.key == self.key).map(|s| briefs::Opened { orchestrator: s.orchestrator.is_some(), by: briefs::By::of(s) })
        })
        .unwrap_or_default()
    }

    /// Where its Mac opens a copy from a message and its harness makes one (`forks::session_fork`),
    /// where its turn stands, for a fork after it. Not for what was read from it before it could
    /// (`mac`, its build as this was opened): a Codex update read then doesn't say it's copied
    /// with the rest of its turn. Opened again on the build it's on, it's read anew.
    fn forks_here(&self) -> Option<forks::TurnNow> {
        if !builds_since(&self.mac, forks::FORK_POINT_SINCE) {
            return None;
        }
        self.client.with_feeds(|feeds| {
            let (d, replica) = feeds.iter().find(|(d, _)| d.short == self.device || d.key == self.device)?;
            let s = replica.lanes.iter().flat_map(|l| l.sessions.iter()).find(|s| s.key == self.key)?;
            (forks::session_fork(&d.app, s) == SessionFork::Opens).then(|| forks::TurnNow::of(s))
        })
    }

    /// Codealong runs it on its Mac (`Session::hosted`), it's running there, and Accept all can be
    /// turned on for it, as its Mac's feed says.
    fn hosted_and_live(&self) -> (bool, bool, bool) {
        self.client.with_feeds(|feeds| {
            let on_mac = feeds.iter().filter(|(d, _)| d.short == self.device || d.key == self.device);
            let found = on_mac.flat_map(|(d, r)| r.lanes.iter().flat_map(move |l| l.sessions.iter().map(move |s| (d, s)))).find(|(_, s)| s.key == self.key);
            found.map_or((false, false, false), |(d, s)| (s.hosted, s.live, takes_accept_all(s, &d.app) && !s.accept_all))
        })
    }

    /// The sessions this phone lists on its Mac, for what names one as a link (`Named`): a key as
    /// that Mac writes it, to the session's title now, as `session_named` finds it. They're read
    /// only once something asks.
    fn named(&self) -> impl Fn(&str) -> Option<String> + '_ {
        let rows: std::cell::OnceCell<Vec<SessionRow>> = std::cell::OnceCell::new();
        move |key: &str| {
            let rows = rows.get_or_init(|| self.client.with_feeds(|feeds| session_rows_with(feeds, true, &self.archive.lock().unwrap_or_else(|e| e.into_inner()))));
            let Some(listed) = session_named_in(rows, key, Some(&self.device)) else {
                // One archived on a Mac that keeps those off its feed is asked for, so it's
                // named the next time this reads.
                let wanted = self.client.with_feeds(|feeds| archived_link_keys(feeds, key, Some(&self.device)));
                archive::ask_keys(&self.client, &self.archive, &self.nudge, &wanted);
                return None;
            };
            rows.iter().find(|r| r.key == listed).map(|r| r.title.clone())
        }
    }

    /// Whether its Mac answers for a picture a reply shows by its path (`proto::SENT_PICTURES`),
    /// which Macs of 0.53 and later do: one from before shows such a picture as its words.
    fn shows_pictures(&self) -> bool {
        self.client.with_feeds(|feeds| feeds.iter().any(|(d, _)| (d.short == self.device || d.key == self.device) && builds_since(&d.app, SENT_PICTURES_SINCE)))
    }

    /// The items as the list shows them (`Thread::shown`), an orchestrator's runs that found
    /// nothing folded (`fold`).
    fn shown(&self, st: &Thread, fold: bool) -> Vec<Item> {
        let mut items = st.shown(&self.named());
        // The prompt it was started with, where you didn't write it.
        if let Some((by, i)) = self.opened().by.zip(st.before.is_none().then(|| briefs::opening(&st.items)).flatten().map(|at| &st.items[at])) {
            if let (Some(card), Some(item)) = (briefs::card(&by, i, &self.named()), items.iter_mut().find(|x| x.id == item_id(i))) {
                (item.kind, item.card, item.editable) = (ItemKind::Brief, Some(card), false);
            }
        }
        // The pictures its replies show, where its Mac answers for them.
        if self.shows_pictures() {
            let replies: std::collections::HashMap<String, &api::Item> = st.items.iter().filter(|i| i.kind == "agent").map(|i| (item_id(i), i)).collect();
            for item in items.iter_mut().filter(|i| i.kind == ItemKind::Agent) {
                if let Some(i) = replies.get(&item.id) {
                    SentFile::shown_in(i, &mut item.files);
                }
            }
        }
        // What its replies name that its Mac has said is there (`find_named`).
        {
            let looks = self.looks.lock().unwrap_or_else(|e| e.into_inner());
            let places: std::collections::HashMap<String, (u64, u32)> = st.items.iter().filter(|i| i.kind == "agent").map(|i| (item_id(i), (i.cursor, i.n))).collect();
            for item in items.iter_mut().filter(|i| i.kind == ItemKind::Agent) {
                if let Some(place) = places.get(&item.id) {
                    looks.found(*place, &mut item.files);
                }
            }
        }
        // What it read is in the record it was opened on (`Clipped::record`).
        for clipped in items.iter_mut().filter_map(|i| i.clipped.as_mut()) {
            clipped.record = self.continues.clone();
        }
        // Fork from here, where its Mac opens copies and its harness makes them, in place of Edit
        // from here, which is one of them.
        if let Some(turn) = self.forks_here() {
            let read: std::collections::HashMap<String, &api::Item> = st.items.iter().map(|i| (item_id(i), i)).collect();
            // The conversation's first message, where it's read from its start.
            let first = st.before.is_none().then(|| st.items.iter().find(|i| i.kind != "note")).flatten().map(item_id);
            for item in items.iter_mut() {
                item.editable = false;
                item.fork = read.get(&item.id).and_then(|i| forks::message_fork(i, first.as_ref() == Some(&item.id), &turn));
            }
        }
        if fold { fold_quiet_runs(items, st.before.is_none()) } else { items }
    }

    /// Asks its Mac for a switch of model or effort (`method`, with its `params`), waiting as
    /// long as a stopped session's pick-up takes (`SWITCH_WAIT`), and reads what it says
    /// happened. One not answered in time may still be done there, as the client says.
    fn switch(&self, method: &str, params: serde_json::Value) -> Result<String, String> {
        let said = self.client.ask(&self.device, method, params, SWITCH_WAIT)?;
        serde_json::from_value(said).map_err(|e| format!("The other device's answer didn't read: {e}"))
    }
}

#[uniffi::export]
impl Conversation {
    /// The newest page, the first time; afterwards what came since.
    pub fn refresh(&self) -> Result<Vec<Item>, CoreError> {
        let fold = self.orchestrating();
        let (loaded, after) = {
            let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            (st.loaded, st.after)
        };
        let page = if loaded { self.client.newer(&self.device, &self.key, after)? } else { self.client.page(&self.device, &self.key, None)? };
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        let grew = !page.items.is_empty() || !loaded;
        st.take(page, false);
        st.read_at = Some(std::time::Instant::now());
        if grew {
            self.save(&st);
        }
        Ok(self.shown(&st, fold))
    }

    /// Which of the messages sent from here what's read of the conversation has now, or went on
    /// past without (`Thread::sends_in_record`), as its Mac's build records them: they're no longer
    /// shown as on their way.
    pub fn sends_in_record(&self, sends: Vec<SentAt>) -> Vec<String> {
        let header = self.client.with_feeds(|feeds| feeds.iter().any(|(d, _)| (d.short == self.device || d.key == self.device) && builds_since(&d.app, CODEALONG_HEADER_SINCE)));
        self.st.lock().unwrap_or_else(|e| e.into_inner()).sends_in_record(sends, header)
    }

    /// What's been read so far, without asking its Mac: what was kept from before shows at once.
    pub fn kept(&self) -> Vec<Item> {
        let fold = self.orchestrating();
        let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if st.loaded { self.shown(&st, fold) } else { Vec::new() }
    }

    /// The page before the oldest read so far.
    pub fn older(&self) -> Result<Vec<Item>, CoreError> {
        let fold = self.orchestrating();
        let before = self.st.lock().unwrap_or_else(|e| e.into_inner()).before;
        let Some(before) = before else { return Ok(self.shown(&self.st.lock().unwrap_or_else(|e| e.into_inner()), fold)) };
        let kept = self.st.lock().unwrap_or_else(|e| e.into_inner()).read_back.remove(&before);
        let page = match kept {
            Some(page) => page,
            None => self.client.page(&self.device, &self.key, Some(before))?,
        };
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.take(page, true);
        self.save(&st);
        Ok(self.shown(&st, fold))
    }

    /// Your prompt behind the oldest item read so far, when what's read doesn't start with one: a
    /// long turn can write more than a page, and what you asked stays pinned over its reply. Reads
    /// back a page at a time, keeping the pages for scrolling up, and gives up after `LOOK_BACK`.
    pub fn prompt_before(&self) -> Result<Option<Item>, CoreError> {
        let opened = self.opened();
        let before = self.st.lock().unwrap_or_else(|e| e.into_inner()).before;
        // Looked for from here before, as the same kind of session: what was found then.
        if let Some(found) = looked_for(&self.st.lock().unwrap_or_else(|e| e.into_inner()).behind, before, &opened) {
            return Ok(found);
        }
        let found = look_back(before, &opened, |at| {
            let kept = self.st.lock().unwrap_or_else(|e| e.into_inner()).read_back.get(&at).cloned();
            let page = match kept {
                Some(page) => page,
                None => self.client.page(&self.device, &self.key, Some(at))?,
            };
            self.st.lock().unwrap_or_else(|e| e.into_inner()).read_back.insert(at, page.clone());
            Ok(page)
        })?;
        self.st.lock().unwrap_or_else(|e| e.into_inner()).behind = Some((before, opened, found.clone()));
        Ok(found)
    }

    /// There's more before the oldest read so far.
    pub fn has_older(&self) -> bool {
        self.st.lock().unwrap_or_else(|e| e.into_inner()).before.is_some()
    }

    pub fn pending(&self) -> Result<Option<Pending>, CoreError> {
        let Some(p) = self.client.pending(&self.device, &self.key)? else { return Ok(None) };
        let (hosted, live, may_accept) = self.hosted_and_live();
        let accept_all = may_accept && accept_all_answers(&p);
        Ok(Some(Pending { accept_all, ..pending_of(p, hosted, live, &mac_name(&self.client, &self.device), &self.named()) }))
    }

    /// Answers the tool call `id`, if it's still the one the session waits on.
    pub fn answer(&self, id: String, choice: Choice) -> Result<String, CoreError> {
        let answer = match choice {
            Choice::Allow => api::Answer::Allow,
            Choice::Always => api::Answer::Always,
            Choice::Deny => api::Answer::Deny,
        };
        Ok(self.client.answer(&self.device, &self.key, params::Answer { id, answer: Some(answer), ..Default::default() })?)
    }

    /// Answers the questions call `id` asks with your picks, if it's still the one the session
    /// waits on.
    pub fn answer_questions(&self, id: String, answers: Vec<QuestionAnswer>) -> Result<String, CoreError> {
        let answers = answers_json(&answers).ok_or_else(|| CoreError::Failed("Pick an answer first.".into()))?;
        Ok(self.client.answer(&self.device, &self.key, params::Answer { id, answer: Some(api::Answer::Allow), answers: Some(answers), ..Default::default() })?)
    }

    /// Denies call `id` and tells the agent what to do instead, as Claude Code's own "No, and
    /// tell Claude what to do differently" does. Macs before 2026-10-05 deny it and drop the
    /// words.
    pub fn deny_saying(&self, id: String, message: String) -> Result<String, CoreError> {
        Ok(self.client.answer(&self.device, &self.key, params::Answer { id, answer: Some(api::Answer::Deny), message: Some(message), ..Default::default() })?)
    }

    /// Asks the Mac to send this session's reply as it's written, while it's shown. Says false
    /// when the Mac doesn't know how (an older build), and the conversation then only moves as
    /// the feed says.
    /// `lease` is the page's own number: asked again (its Mac connected again), it's the same
    /// lease.
    pub fn watch(&self, lease: u64) -> bool {
        let mut watched = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        let keys = leased(watched.entry(self.device.clone()).or_default(), &self.key, lease, true);
        let on = self.client.watch(&self.device, &keys);
        // Not followed after all (its Mac is away, or doesn't know how): it's asked for again as
        // its Mac connects, and isn't in what's asked for meanwhile.
        if !on {
            leased(watched.entry(self.device.clone()).or_default(), &self.key, lease, false);
        }
        on
    }

    /// No more of its reply as it's written for the page with `lease`: it's not shown there any
    /// more. The Mac goes on sending those other pages follow, of this session too.
    pub fn unwatch(&self, lease: u64) {
        let mut watched = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        let keys = leased(watched.entry(self.device.clone()).or_default(), &self.key, lease, false);
        self.client.watch(&self.device, &keys);
        // What it writes until it's followed again isn't seen, so nothing shown now is gone on from.
        self.writing.lock().unwrap_or_else(|e| e.into_inner()).remove(&lease);
    }

    /// The reply it's writing now, if it's taking a turn and the Mac sends it, with the messages
    /// before it that the conversation doesn't have yet (`Live::left`). None once its turn
    /// is over, as its Mac's feed says: a reply kept from while this page followed it ends with
    /// its turn only on the devices following it then, so one followed again after its turn
    /// ended would show it still being written. `yours_on_the_way`: a message sent from here is
    /// on its way into it and not yet in what's read, so a reply like the last one may be anew.
    /// `shown`: the last item the page shows, which it goes by rather than what's read: a page is
    /// handed what was read a moment later, and a message let go of in between was gone for that
    /// long, the conversation dropping and rising again as it came back. `lease`: the page's own
    /// (`watch`), as one in another window can show less of it.
    pub fn live(&self, lease: u64, yours_on_the_way: bool, shown: Option<String>) -> Option<live::Live> {
        let busy = self.client.with_feeds(|feeds| {
            feeds.iter().filter(|(d, _)| d.key == self.device || d.short == self.device).flat_map(|(_, r)| r.lanes.iter().flat_map(|l| l.sessions.iter())).find(|x| x.key == self.key).map(turn_running)
        });
        let mut writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        // The page reads the conversation as its turn ends, and shows what it had until then.
        if busy == Some(false) {
            writing.clear();
            return None;
        }
        let page = writing.entry(lease).or_default();
        let stream = self.client.stream(&self.device, &self.key);
        if stream.is_none() && live::away(&self.client.devices(), &self.device) {
            page.broke_off();
        }
        let folds = self.orchestrating();
        let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        let newest = || if folds { self.shown(&st, true).pop().map(|i| i.id) } else { None };
        page.live(stream, live::as_shown(&st.items, shown.as_deref(), newest), yours_on_the_way)
    }

    /// What its Mac gave back of the messages Codealong held for it, `listed` (its row's
    /// `returned`, as the page that takes them shows it), that hasn't gone in its box here yet,
    /// as the box takes it: each once, though the app opens anew, the words of several a blank
    /// line apart. None when nothing's new. Its Mac isn't told (`returned`).
    pub fn take_returned(&self, listed: Vec<HeldMessage>) -> Option<String> {
        let (words, changed) = self.put_back.lock().unwrap_or_else(|e| e.into_inner()).take(&self.remote, &listed);
        if changed {
            returned::save_soon(&self.put_back);
        }
        words
    }

    /// Goes on with one Codealong runs whose turn was cut off (its row's `carries_on`): its Mac
    /// takes it up in Codealong again and tells it once to carry on, checking first what its last
    /// step did (start.rs `carry_on_hosted`). Says how it went, as a send does.
    pub fn carry_on(&self) -> Result<SendOutcome, CoreError> {
        let resume = api::ResumeIn { place: api::Place::Codealong, model: None, effort: None, mode: None };
        Ok(self.client.resume(&self.device, &self.key, resume, "")?.into())
    }

    /// Stops the turn it's taking (one whose row says `stoppable`; needs remote control there).
    /// Says what happened.
    pub fn stop(&self) -> Result<String, CoreError> {
        Ok(self.client.cancel(&self.device, &self.key)?.unwrap_or_else(|| "Stopped.".into()))
    }

    /// Sends the session a prompt, where it runs on its Mac; with `now`, into the turn it's taking
    /// at once (one whose row says `steerable`); with `done_after`, marked done by its Mac once
    /// the turn it starts finishes (one whose row says `sends_done`). Says how it went.
    pub fn send(&self, text: String, now: bool, done_after: bool) -> Result<SendOutcome, CoreError> {
        if done_after {
            return self.send_done(api::SESSION_SEND, params::Send { key: self.key.clone(), text, now, done_after, ..Default::default() });
        }
        Ok(self.client.send(&self.device, &self.key, &text, now)?.into())
    }

    /// Sends a message its harness holds until the turn ends (`id`, one of its row's `queued`)
    /// into the turn it's taking now, as Steer beside a queued message in the Codex app does.
    /// Says what happened. Macs before 2026-10-20 refuse it.
    pub fn steer(&self, id: String) -> Result<String, CoreError> {
        let params = serde_json::to_value(api::params::Steer { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_STEER, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "send a queued message now from here"))?;
        Ok(said.as_str().map(str::to_string).unwrap_or_else(|| "Sent into the turn.".into()))
    }

    /// Takes a message its harness holds until the turn ends (`id`, one of its row's `queued`) out
    /// of what it holds, so it never goes, as the trash beside a queued message in the Codex app
    /// does. Macs before 2026-10-29 refuse it.
    pub fn unqueue(&self, id: String) -> Result<Unqueued, CoreError> {
        let params = serde_json::to_value(api::params::Steer { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_UNQUEUE, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "take a queued message out from here"))?;
        let done: api::Unqueued = serde_json::from_value(said).map_err(|e| CoreError::Failed(e.to_string()))?;
        Ok(done.into())
    }

    /// Discards a message Codealong holds for it while it waits on you (`id`, one of
    /// `Pending::held`), so it isn't sent once it's answered. Says what came of it. Only Macs that
    /// hold them (0.41 on) list any.
    pub fn discard_held(&self, id: String) -> Result<String, CoreError> {
        let params = serde_json::to_value(api::params::DiscardHeld { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_DISCARD_HELD, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "discard a held message from here"))?;
        Ok(said.as_str().map(str::to_string).unwrap_or_else(|| "Discarded the held message.".into()))
    }

    /// Answers the questions `pending` asks (`Pending::id`, its `instance`) with a message
    /// Codealong holds for it (`held`, one of `Pending::held`), which then isn't sent again once
    /// they're answered. Says what came of it.
    pub fn use_held(&self, pending: String, instance: Option<i64>, held: String) -> Result<String, CoreError> {
        let params = serde_json::to_value(api::params::UseHeld { key: self.key.clone(), pending_id: pending, pending_instance: instance, held_id: held }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_USE_HELD, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "answer with a held message from here"))?;
        Ok(said.as_str().map(str::to_string).unwrap_or_else(|| "Answered with the held message.".into()))
    }

    /// The last of what a command it left running in the background printed (`id`, one of its
    /// row's `background`), as its Mac reads it: the last 40 lines, as the Mac's list shows them
    /// (BackgroundBits.tsx `OUTPUT_LINES`), without the blank ones it ends on. None when it hasn't
    /// printed anything yet. Any Mac answers it; Macs before 2026-11-12 refuse it, and list none.
    pub fn task_output(&self, id: String) -> Result<Option<String>, CoreError> {
        let params = serde_json::to_value(params::Task { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_TASK_OUTPUT, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "read what a background command printed from here"))?;
        Ok(last_lines(said.as_str().unwrap_or_default(), TASK_OUTPUT_LINES))
    }

    /// The whole of an output its Mac cut for the page (`clipped`, an item's `Item::clipped`), up
    /// to the megabyte it sends. Any Mac answers it that knows it; Macs before 2026-12-10 refuse
    /// it, and don't say an output was cut.
    pub fn full_output(&self, clipped: Clipped) -> Result<FullOutput, CoreError> {
        if clipped.record != self.continues {
            return Err(CoreError::Failed("This session has gone on in another record since this was read. Open it again to read the whole output.".into()));
        }
        self.wholes.get((self.remote.clone(), self.mac.clone(), clipped.clone()), || {
            let asked = serde_json::to_value(params::ToolOutput { key: self.key.clone(), cursor: clipped.cursor, n: clipped.n }).map_err(|e| CoreError::Failed(e.to_string()))?;
            let said = self.client.ask(&self.device, api::SESSION_TOOL_OUTPUT, asked, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "show the whole of what a call printed here"))?;
            let said: api::ToolOutput = serde_json::from_value(said).map_err(|e| CoreError::Failed(format!("The other device's answer didn't read: {e}")))?;
            Ok(FullOutput::of(said))
        })
    }

    /// A new origin and cache for each HTML page opened on the phone.
    pub fn html_assets(&self, file: SentFile) -> Arc<html::HtmlAssets> {
        Arc::new(html::HtmlAssets::new(self, file))
    }

    /// A part of a file an agent handed you or linked in its reply (`file`, one of `Item::files`), or
    /// one in its list or a folder of it (`FileLook::file`), from the byte `from`, as its Mac has it now. Any Mac answers it that knows it; Macs before
    /// 2026-12-11 refuse it.
    pub fn sent_file(&self, file: SentFile, from: u64) -> Result<SentPart, CoreError> {
        let asked = params::SentFile { from, ..file.request(&self.key) };
        let (bytes, part) = self.client.sent_file(&self.device, &asked).map_err(|e| older_mac(e, &self.client, &self.device, "show the files it sends you here"))?;
        Ok(SentPart { bytes, size: part.size, changed: part.changed })
    }

    /// Stops a command it left running in the background (`id`, one of its row's `background`):
    /// its Mac ends its process and what that started, and its harness tells the agent it ended.
    /// Says how it went. Needs remote control there; Macs before 2026-11-12 refuse it.
    pub fn task_stop(&self, id: String) -> Result<String, CoreError> {
        let params = serde_json::to_value(params::Task { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_TASK_STOP, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "stop a background command from here"))?;
        Ok(said.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| "Stopped.".into()))
    }

    /// Runs a command for it on its Mac, as `!` in its box or Run on a block in its conversation
    /// does there: in a terminal under it or a tab of the Mac's terminal app, as you, in the
    /// folder it works in, and it's told what the command printed once it ends. `block` is a
    /// shell block's text (`CodeRun::Block`, `IfCommands`), else it's led by `!` as typed. Says
    /// how it went. Needs remote control there; Macs before 2026-11-15 refuse it.
    pub fn run_command(&self, text: String, block: bool) -> Result<String, CoreError> {
        let params = serde_json::to_value(params::RunCommand { key: self.key.clone(), text, block, ..Default::default() }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_RUN, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "run commands from here"))?;
        Ok(said.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| "Running it. What it prints goes to the session when it ends.".into()))
    }

    /// Asks its Mac which commands its shell takes, for the blocks with no language in what it
    /// wrote (`CodeRun::IfCommands`), unless it was asked in the last minute. Says how many it's
    /// known to have: none while its Mac hasn't answered, or is from before 2026-11-15 and doesn't
    /// say, when such blocks have Copy alone.
    pub fn learn_commands(&self) -> u32 {
        if let Some((names, false)) = run::known(&self.commands, &self.device) {
            return names.len() as u32;
        }
        let names = self.client.ask(&self.device, api::SHELL_COMMANDS, serde_json::json!({}), READ_WAIT).ok().and_then(|v| serde_json::from_value::<Vec<String>>(v).ok());
        run::keep(&self.commands, &self.device, names) as u32
    }

    /// Whether a block with no language in what it wrote is commands its Mac's shell takes, as
    /// far as that's known (`learn_commands`).
    pub fn is_command_block(&self, text: String) -> bool {
        run::known(&self.commands, &self.device).is_some_and(|(names, _)| run::is_command_block(&text, &names))
    }

    /// How a message sent to it would reach it, as its Mac says; None for one Codealong runs. Fails
    /// where its Mac didn't answer, or is from before 2026-09-30 and can't, which says nothing of how:
    /// a page goes by what it was told last.
    pub fn way(&self) -> Result<Option<Way>, CoreError> {
        Ok(self.client.way(&self.device, &self.key)?.map(Way::from))
    }

    /// Goes on with it where `place` says (one of its account's `resumes`), on `model` and
    /// `effort` where that place takes them, in `mode` where you picked one (`ResumeMode::asked`),
    /// on `prompt`, marked done after it with `done_after`. Says how it went, as a send does.
    pub fn resume(&self, place: String, model: Option<String>, effort: Option<String>, mode: Option<String>, prompt: String, done_after: bool) -> Result<SendOutcome, CoreError> {
        let place = api::Place::from_word(&place).ok_or_else(|| CoreError::Failed(format!("{place} isn't a place a session can go on in.")))?;
        let takes = place_takes_model(place, true);
        // It can have gone back to an older Codealong since it offered the mode, which would go on
        // in another without a word.
        if mode.is_some() && !resume_mode::takes(&self.client, &self.device) {
            return Err(CoreError::Failed(format!("Update Codealong on {} to pick the mode this goes on in.", mac_name(&self.client, &self.device))));
        }
        let resume = api::ResumeIn { place, model: model.filter(|_| takes), effort: effort.filter(|_| takes), mode };
        if done_after {
            return self.send_done(api::SESSION_RESUME, params::Resume { key: self.key.clone(), resume, prompt, done_after });
        }
        Ok(self.client.resume(&self.device, &self.key, resume, &prompt)?.into())
    }

    /// Switches it to another of its account's models, for it alone: while it runs, or, in the
    /// Codex app, from its next turn. Says what happened.
    pub fn switch_model(&self, model: String) -> Result<String, CoreError> {
        Ok(self.switch(api::SESSION_MODEL, serde_json::to_value(params::Model { key: self.key.clone(), model }).unwrap_or_default())?)
    }

    /// Switches it to another of its account's effort levels, for it alone, as `switch_model`
    /// does. Says what happened. Macs before 2026-10-14 refuse it.
    pub fn switch_effort(&self, effort: String) -> Result<String, CoreError> {
        self.switch(api::SESSION_EFFORT, serde_json::to_value(params::Effort { key: self.key.clone(), effort }).unwrap_or_default())
            .map_err(|e| CoreError::Failed(older_mac(e, &self.client, &self.device, "switch effort from here")))
    }

    /// Switches it to another of the modes it offers (`id`, one of its row's `modes`), for it
    /// alone: one its Mac runs itself through its agent, one in a terminal or a background job by
    /// Shift+Tab pressed there (the Mac's cycle.rs), which its Mac refuses while it waits on you.
    /// Macs before 2026-10-14 refuse it.
    pub fn switch_mode(&self, id: String) -> Result<ModeSwitch, CoreError> {
        let switched = self.client.switch_mode(&self.device, &self.key, &id).map_err(|e| CoreError::Failed(older_mac(e, &self.client, &self.device, "switch modes from here")))?;
        Ok(ModeSwitch { message: switched.message, mode: switched.mode })
    }

    /// Turns Accept all on or off for it (`SessionRow::takes_accept_all`): on, its Mac's Codealong
    /// allows what it waits on now, where that's a tool call, and its tool calls from then on, for
    /// you; plans, questions and links still wait. Says what happened. Macs before 0.63 refuse it.
    pub fn set_accept_all(&self, on: bool) -> Result<String, CoreError> {
        self.client.set_accept_all(&self.device, &self.key, on).map_err(|e| CoreError::Failed(older_mac(e, &self.client, &self.device, "accept all from here")))
    }

    /// Its open side conversation, read from its Mac now; none when it has none. From then on its
    /// Mac tells the phone of each change to its side conversations while it's connected (`side`,
    /// `side_closing`), so it's read again after the two were apart. Macs before 2026-10-23
    /// refuse it.
    pub fn read_side(&self) -> Result<Option<SideConversation>, CoreError> {
        let side = self.client.side_get(&self.device, &self.key).map_err(|e| older_mac(e, &self.client, &self.device, "ask on the side from here"))?;
        Ok(side.filter(|s| !s.turns.is_empty()).map(SideConversation::from))
    }

    /// Its open side conversation as its Mac last said, once it's been read or asked here.
    pub fn side(&self) -> Option<SideConversation> {
        self.client.side(&self.device, &self.key).map(SideConversation::from)
    }

    /// One of its side conversations closed while its copy answered, as its Mac last said, by id.
    pub fn side_closing(&self, id: String) -> Option<SideConversation> {
        self.client.side_closing(&self.device, &id).map(SideConversation::from)
    }

    /// Asks it `text` on the side: a throwaway copy of its conversation answers on its Mac, which
    /// may do what the session may without asking, so it needs remote control there. It goes in
    /// the open side conversation, or a new one, or with `from`, in that one from before, which is
    /// the open one then. The answer comes as it's written (`side`). With `now`, while its copy
    /// answers, it goes into the turn the copy is on rather than after it (the Mac's ⌃⏎ in its side
    /// box), which only a side conversation with `controls` takes: a Mac before 0.47 would queue it.
    pub fn ask_side(&self, text: String, from: Option<String>, now: bool) -> Result<SideConversation, CoreError> {
        let refused = |e: String| match side_refused(&e, &mac_name(&self.client, &self.device)) {
            Some(why) => why,
            None => older_mac(e, &self.client, &self.device, "ask on the side from here"),
        };
        if !now {
            return Ok(self.client.side_ask(&self.device, &self.key, &text, from.as_deref()).map_err(refused)?.into());
        }
        // The client asks only to queue. What this changes comes back as its Mac tells of it
        // (`side`), as it tells of every change to a side conversation this phone asked about.
        let params = serde_json::to_value(params::Side { key: self.key.clone(), text, from, seen: false, now: true }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SIDE_ASK, params, ACT_WAIT).map_err(refused)?;
        let side: api::Side = serde_json::from_value(said).map_err(|e| CoreError::Failed(e.to_string()))?;
        Ok(side.into())
    }

    /// Stops the turn its side conversation's copy is on: the open one, or `from`, by id, the open
    /// one or one closed while it answers. Named by id, it's the one shown that stops, though
    /// another was opened on its Mac meanwhile. What was queued behind it comes back, the questions joined by blank
    /// lines, for the box (empty when nothing was), as the Mac's Stop puts them in its side box.
    /// A second stop while the copy is still stopping ends the copy. Only for a side conversation
    /// with `controls`.
    pub fn stop_side(&self, from: Option<String>) -> Result<String, CoreError> {
        let params = serde_json::to_value(params::SideStop { key: self.key.clone(), from }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SIDE_STOP, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "stop a side conversation from here"))?;
        let returned: Vec<String> = serde_json::from_value(said).map_err(|e| CoreError::Failed(e.to_string()))?;
        Ok(returned.join("\n\n"))
    }

    /// Takes a queued question (`id`, its line's `queued`) out of its side conversation, so it's
    /// never asked: its words come back, for Edit to put in the box.
    pub fn unqueue_side(&self, id: String) -> Result<String, CoreError> {
        let params = serde_json::to_value(params::SideTurnAct { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SIDE_UNQUEUE, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "take a question out of a side conversation's queue from here"))?;
        serde_json::from_value(said).map_err(|e| CoreError::Failed(e.to_string()))
    }

    /// Sends a queued question (`id`) into the turn its side conversation's copy is on, rather than
    /// after it.
    pub fn steer_side(&self, id: String) -> Result<(), CoreError> {
        let params = serde_json::to_value(params::SideTurnAct { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        self.client.ask(&self.device, api::SIDE_STEER, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "send a queued side question now from here"))?;
        Ok(())
    }

    /// Closes its open side conversation: a copy that's answering answers what it was asked
    /// before it ends (`side_closing`), and what was said is kept on its Mac to read.
    pub fn close_side(&self) -> Result<(), CoreError> {
        Ok(self.client.side_close(&self.device, &self.key)?)
    }

    /// Its side conversations kept on its Mac, the latest first: the open one too, as far as it's
    /// been answered.
    pub fn earlier_sides(&self) -> Result<Vec<SideKept>, CoreError> {
        // What its Mac had told of each before the read asks (`SideKept::told`): the ones the last
        // read listed, and the open one, which may close meanwhile. What it tells of while the
        // read is on its way counts as later than the read, as the next it tells of would be.
        let mut ids = self.sides_read.lock().unwrap_or_else(|e| e.into_inner()).clone();
        ids.extend(self.client.side(&self.device, &self.key).map(|s| s.id));
        let closing_rev = |id: &str| self.client.side_closing(&self.device, id).map_or(0, |c| c.rev);
        let read = |ids: Vec<String>| -> Result<_, CoreError> {
            let told = told_before(ids.into_iter().map(|id| {
                let rev = closing_rev(&id);
                (id, rev)
            }));
            let kept = self.client.side_past(&self.device, &self.key).map_err(|e| older_mac(e, &self.client, &self.device, "ask on the side from here"))?;
            Ok((kept, told))
        };
        let (mut kept, mut told) = read(ids)?;
        let mut unplaced = unsettled_sides(&kept, &told, closing_rev);
        if !unplaced.is_empty() {
            // The first read stands where the second doesn't go through: what's done in it was
            // never in doubt.
            if let Ok(again) = read(kept.iter().map(|k| k.id.clone()).collect()) {
                (kept, told) = again;
                unplaced.clear();
            }
        }
        *self.sides_read.lock().unwrap_or_else(|e| e.into_inner()) = kept.iter().map(|k| k.id.clone()).collect();
        let mut kept: Vec<SideKept> = kept
            .into_iter()
            .map(|k| SideKept {
                controls: side_controls(k.answering, &k.turns),
                told: told.get(&k.id).copied().unwrap_or(0),
                id: k.id,
                started_at: k.started_at,
                last_at: k.last_at,
                turns: k.turns.into_iter().map(SideTurn::from).collect(),
                answering: k.answering,
            })
            .collect();
        settle_unplaced(&mut kept, &unplaced, closing_rev);
        Ok(kept)
    }

    /// Deletes one of its side conversations kept on its Mac, stopping it if it was closed and is
    /// still answering.
    pub fn forget_side(&self, id: String) -> Result<(), CoreError> {
        Ok(self.client.side_forget(&self.device, &self.key, &id)?)
    }

    /// Forks it from just before a prompt of yours (`item`, an item's id here), your edit of it
    /// (`prompt`) in its place: a copy of its conversation up to there goes on without a window
    /// on its Mac, and the session itself is left as it is. Macs before 2026-10-20 refuse it.
    pub fn edit(&self, item: String, prompt: String) -> Result<StartedSession, CoreError> {
        let cursor = item.split(':').next().and_then(|c| c.parse::<u64>().ok()).ok_or_else(|| CoreError::Failed("That isn't a prompt in this session.".into()))?;
        let params = serde_json::to_value(api::params::Edit { key: self.key.clone(), cursor, prompt }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, api::SESSION_EDIT, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "edit a prompt from here"))?;
        let started: api::Started = serde_json::from_value(said).map_err(|e| CoreError::Failed(e.to_string()))?;
        let short = self.device.get(..10).unwrap_or(&self.device);
        Ok(StartedSession { key: started.key.map(|k| remote_key(short, &k)), message: started.message })
    }
}

impl Conversation {
    /// Saves what's been read (`kept`).
    fn save(&self, st: &Thread) {
        kept::save(&self.saved, &kept::Saved::of(&self.remote, self.continues.as_deref(), &self.mac, &st.items, st.before, st.after));
    }

    /// Its Mac was read moments ago: a prefetch needn't read it again.
    fn fresh(&self) -> bool {
        self.st.lock().unwrap_or_else(|e| e.into_inner()).read_at.is_some_and(|t| t.elapsed() < kept::FRESH)
    }
}

/// The questions' answers as a session takes them: each question's text to the choice picked or
/// the words written, or, where it takes several, to all of them. None when nothing's answered.
fn answers_json(answers: &[QuestionAnswer]) -> Option<serde_json::Value> {
    let mut out = serde_json::Map::new();
    for a in answers {
        let picks: Vec<&str> = a.picks.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if picks.is_empty() {
            continue;
        }
        let v = if a.multi_select { serde_json::json!(picks) } else { serde_json::json!(picks[0]) };
        out.insert(a.question.clone(), v);
    }
    (!out.is_empty()).then_some(serde_json::Value::Object(out))
}

/// Whether a session started there, or going on there (`resuming`), can be asked for a model
/// and effort, as the Mac's start.ts `placeTakesModel` has it: on the command line, of
/// Codealong's adapter, and a start in the Codex app, whose thread its Mac makes on them. The
/// apps choose their own otherwise.
fn place_takes_model(place: api::Place, resuming: bool) -> bool {
    matches!(place, api::Place::Terminal | api::Place::Background | api::Place::Codealong) || (place == api::Place::CodexApp && !resuming)
}

/// What a place is beyond its name, under it where it's picked (the Mac's start.ts `placeNote`,
/// which its box's place chip lists since 2026-11-29): said of its Mac, where it runs, and that
/// an app goes on its own model, as a model picked gives way there.
fn place_note(place: api::Place, behind: bool, resuming: bool) -> String {
    match place {
        api::Place::Terminal => "A new tab on its Mac, in front",
        api::Place::Background if behind => "A tab behind its Mac\u{2019}s windows",
        api::Place::Background => "No window; a terminal can attach any time",
        api::Place::Codealong => "Codealong runs it, with no terminal",
        _ if place_takes_model(place, resuming) => "A new thread there, on the model picked",
        _ => "On the app\u{2019}s own model",
    }
    .into()
}

/// How a message sent to a session would reach it, as its Mac says (the engine's send.rs
/// `way_in`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum Way {
    /// Typed into its tab or pane in this terminal app.
    Typed { app: String },
    /// Pasted into its background job by Claude Code's background service.
    Background,
    /// A message from Codealong on Claude Code's socket for messages between sessions.
    Message,
    /// It isn't running: it goes on with the prompt, in a new tab of this terminal app unless
    /// you pick another place.
    Resume { app: String },
    /// A Claude app session that isn't running: the app opens it with the prompt on the clipboard.
    ClaudeApp,
    /// The Codex app starts a turn, or the thread opens with the prompt filled in.
    CodexApp,
    /// Posted to OpenCode's service.
    Opencode,
    /// Nothing takes a prompt from outside: the app comes forward with it on the clipboard.
    Antigravity,
    /// Nothing takes a prompt from outside the Cursor app: it comes forward on the chat's folder
    /// with it on the clipboard.
    Cursor,
    /// Sent to Aside's own service with its `aside` command: it resumes one that's idle, and one
    /// that's working takes it once the step it's on ends (the Mac's aside/send.rs).
    Aside,
}

impl From<api::Way> for Way {
    fn from(w: api::Way) -> Way {
        match w {
            api::Way::Typed { app } => Way::Typed { app },
            api::Way::Background => Way::Background,
            api::Way::Message => Way::Message,
            api::Way::Resume { app } => Way::Resume { app },
            api::Way::ClaudeApp => Way::ClaudeApp,
            api::Way::CodexApp => Way::CodexApp,
            api::Way::Opencode => Way::Opencode,
            api::Way::Antigravity => Way::Antigravity,
            api::Way::Cursor => Way::Cursor,
            api::Way::Aside => Way::Aside,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item, and a call to allow, with nothing in them, for tests to fill in.
    pub(crate) fn blank_item() -> Item {
        Item::answers(&item("answers", 1, None, None), vec![])
    }

    pub(crate) fn blank_pending() -> Pending {
        Pending {
            id: "call-1".into(),
            label: String::new(),
            input: None,
            cannot: None,
            always: false,
            always_rule: None,
            no_once: false,
            accept_all: false,
            keeps_answers: false,
            plan: false,
            message: false,
            questions: vec![],
            exiting: false,
            dialog: false,
            form: false,
            says: None,
            move_to: None,
            wake: None,
            crossing: None,
            code: None,
            link: None,
            schedule: None,
            held: vec![],
            held_answers: false,
            instance: None,
        }
    }

    /// Cargo says which checkout it runs the tests in, and the core which it was built from: they
    /// differ when cargo took another worktree's build for this one's.
    #[test]
    fn the_core_is_built_from_the_checkout_cargo_runs_in() {
        let core = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it for tests");
        let here = std::path::Path::new(&core).parent().expect("core/ is in a checkout");
        let built = _CHECKOUT.expect("run cargo inside the checkout, where .cargo/config.toml names it");
        assert_eq!(std::fs::canonicalize(built).ok(), std::fs::canonicalize(here).ok());
    }

    #[test]
    fn manifests_declare_mitnc_1_0_consistently() {
        let core = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it for tests"));
        let root = core.parent().expect("core/ is in a checkout");
        let license = std::fs::read_to_string(root.join("LICENSE")).expect("LICENSE exists");
        assert!(license.contains("MIT + NO CLAUDE License (MITNC-1.0)"));
        assert!(license.contains("SPDX-License-Identifier: LicenseRef-MITNC-1.0"));
        let root_license = std::fs::canonicalize(root.join("LICENSE")).expect("LICENSE resolves");
        let root_manifest = std::fs::read_to_string(core.join("Cargo.toml")).expect("core/Cargo.toml exists");
        let members_line = root_manifest.lines()
            .find(|l| l.trim_start().starts_with("members"))
            .expect("core/Cargo.toml lists workspace members");
        let members: Vec<&str> = members_line.split('[').nth(1).and_then(|s| s.split(']').next())
            .expect("workspace members array")
            .split(',')
            .filter_map(|m| m.trim().strip_prefix('"')?.strip_suffix('"'))
            .collect();
        assert!(!members.is_empty());
        for member in members {
            let manifest = if member == "." { core.join("Cargo.toml") } else { core.join(member).join("Cargo.toml") };
            let text = std::fs::read_to_string(&manifest).expect("manifest exists");
            let pkg = text.split("\n[package]\n").nth(1).or_else(|| text.strip_prefix("[package]\n")).unwrap_or("");
            let pkg = pkg.split("\n[").next().unwrap_or(pkg);
            for line in pkg.lines() {
                if let Some((key, _)) = line.split_once('=') {
                    assert!(!matches!(key.trim(), "license" | "license.workspace"), "{manifest:?} should use license-file, not {key}");
                }
            }
            let rel = pkg.lines()
                .find_map(|l| {
                    let (k, v) = l.split_once('=')?;
                    (k.trim() == "license-file").then(|| v.trim().strip_prefix('"')?.strip_suffix('"'))?
                })
                .unwrap_or_else(|| panic!("{manifest:?} is missing license-file"));
            let resolved = std::fs::canonicalize(manifest.parent().unwrap().join(rel)).expect("license-file resolves");
            assert_eq!(resolved, root_license, "{manifest:?} license-file should resolve to root LICENSE");
        }
    }

    /// Where to answer what can't be answered from here names its Mac, and the app or terminal
    /// it's in where there's one, as the Mac's composer does for another device's session.
    #[test]
    fn rename_is_offered_where_its_harness_keeps_a_name() {
        let s = |h: Harness| Session::new(h, "a", "1");
        assert!(renames(&s(Harness::Claude)) && renames(&s(Harness::Opencode)) && renames(&s(Harness::Antigravity)) && renames(&s(Harness::Codex)));
        assert!(!renames(&s(Harness::Cursor)));
        assert!(!renames(&Session { archived: true, ..s(Harness::Codex) }));
        assert!(renames(&Session { archived: true, ..s(Harness::Claude) }));
    }

    #[test]
    fn what_cant_be_answered_here_says_where_to_answer_it() {
        let s = Session::new(Harness::Claude, "claude", "a");
        assert_eq!(answer_where(&Session { terminal: Some("Ghostty".into()), ..s.clone() }, "MacBook Pro"), "Answer in Ghostty on MacBook Pro");
        assert_eq!(answer_where(&s, "MacBook Pro"), "Answer on MacBook Pro");
        let app = Session { surface: codealong_peer::model::Surface::App, ..s.clone() };
        assert_eq!(answer_where(&app, "Mac mini"), "Answer in Claude app on Mac mini");
        assert_eq!(answer_where(&Session { harness: Harness::Codex, ..app }, "Mac mini"), "Answer in Codex on Mac mini");
        let owned = Session { host_app: Some(codealong_peer::model::SessionHostApp { name: "Atlas Desktop".into(), openable: false }), terminal: Some("Ghostty".into()), ..s.clone() };
        assert_eq!(answer_where(&owned, "Mac mini"), "Answer in Atlas Desktop on Mac mini");
        assert_eq!(answer_where(&Session { hosted: true, terminal: Some("Ghostty".into()), ..s }, "Mac mini"), "Answer on Mac mini");
    }

    #[test]
    fn a_send_to_row_says_how_the_prompt_reaches_the_session() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Lane, Surface};
        let live = Session { live: true, ..Session::new(Harness::Claude, "claude", "a") };
        assert_eq!(send_why(&Session { live: false, ..live.clone() }, Status::Stopped), "It isn\u{2019}t running: its Mac resumes it with this prompt.");
        assert_eq!(send_why(&Session { live: false, surface: Surface::App, ..live.clone() }, Status::Idle), "It isn\u{2019}t running: its Mac resumes it with this prompt.");
        assert_eq!(send_why(&live, Status::Working), "It\u{2019}s working, so this waits for its turn to end.");
        // Stuck mid-turn (not only waiting on what an ended turn left running in the background).
        assert_eq!(send_why(&Session { stalled_since: Some(5), ..live.clone() }, Status::Idle), "It looks stuck, so this waits for the step it\u{2019}s stuck on to end.");
        assert_eq!(
            send_why(&Session { stalled_since: Some(5), background: Some("sleep 9".into()), ..live.clone() }, Status::Idle),
            "It gets this as its next message."
        );
        // Live in the Claude app vs Codex app vs CLI.
        assert_eq!(
            send_why(&Session { surface: Surface::App, ..live.clone() }, Status::Idle),
            "It gets this as a message from another session, in the Claude app."
        );
        assert_eq!(
            send_why(&Session { harness: Harness::Codex, surface: Surface::App, ..live.clone() }, Status::Idle),
            "It gets this as its next message."
        );
        assert_eq!(send_why(&live, Status::Idle), "It gets this as its next message.");
        // Carried onto SessionRow by all_rows.
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut lane = Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { surface: Surface::App, ..live.clone() },
            Session { key: "codex:codex:b".into(), id: "b".into(), harness: Harness::Codex, surface: Surface::App, ..live },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac, &replica)]);
        let by = |id: &str| rows.iter().find(|r| r.id == id).unwrap().send_why.as_str();
        assert_eq!(by("a"), "It gets this as a message from another session, in the Claude app.");
        assert_eq!(by("b"), "It gets this as its next message.");
    }

    /// One an app its Mac's config names owns: it's read here, offered no reply its Mac would refuse,
    /// and answered there.
    #[test]
    fn a_session_another_app_runs_says_which() {
        let row = |s: Session| row_on("0.60.0", true, s);
        let app = codealong_peer::model::SessionHostApp { name: "Atlas Desktop".into(), openable: false };
        let said = codealong_peer::model::Suggestions { replies: vec!["Go on".into()], ..Default::default() };
        let plain = Session { suggestions: Some(said), ..Session::new(Harness::Claude, "claude", "a") };
        assert!(row(plain.clone()).host_app.is_none() && row(plain.clone()).suggestions.is_some());
        let owned = row(Session { host_app: Some(app), ..plain });
        assert_eq!((owned.host_app.as_deref(), owned.answer_where.as_str()), (Some("Atlas Desktop"), "Answer in Atlas Desktop on Mac"));
        assert!(owned.suggestions.is_none() && !owned.carries_on);
    }

    /// Rename on the session a bot keeps going names the bot, on a Mac that takes it so from a phone.
    #[test]
    fn a_bots_session_is_renamed_with_its_bot() {
        let bot = |current| codealong_peer::model::SessionBot { id: "b-1".into(), slug: "patrol".into(), name: "Patrol".into(), n: 1, current, ..Default::default() };
        let s = |h, current| Session { bot: Some(bot(current)), ..Session::new(h, "a", "1") };
        let ask = |app, control, s: Session| row_on(app, control, s).rename;
        let named = ask("0.60.0", true, s(Harness::Claude, true)).unwrap();
        assert_eq!((named.title.as_str(), named.called.as_str(), named.bot), ("Rename bot", "Patrol", true));
        assert_eq!(named.says, "Its session is named with it, and it stays bot:patrol in a command. Its harness keeps the name, so it shows there too.");
        // Its harness keeps no names, and the bot has one all the same.
        assert_eq!(ask("0.60.0", true, s(Harness::Aside, true)).unwrap().says, "Its session is named with it, and it stays bot:patrol in a command.");
        // Only the session's, from there: a Mac before, one with remote control off, and one another
        // took over from.
        for (app, control, current) in [("0.59.0", true, true), ("0.60.0", false, true), ("0.60.0", true, false)] {
            let own = ask(app, control, Session { name: Some("Watch".into()), ..s(Harness::Claude, current) }).unwrap();
            assert_eq!((own.title.as_str(), own.called.as_str(), own.bot), ("Rename", "Watch", false), "{app} {control} {current}");
        }
        assert!(ask("0.59.0", true, s(Harness::Aside, true)).is_none());
    }

    /// The row of `s`, on a Mac of `app` with remote control on or off (`control`).
    fn row_on(app: &str, control: bool, s: Session) -> SessionRow {
        let mac = codealong_peer::client::Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: control, app: app.into(), loading: false, linked_back: true };
        let mut lane = Lane::new("/src/app", "App", "app");
        lane.sessions = vec![s];
        all_rows(&[(mac, &codealong_peer::feed::Replica { lanes: vec![lane], ..Default::default() })]).remove(0)
    }

    #[test]
    fn a_session_pinned_in_a_worktree_in_no_project_stays_listed() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        // A worktree in no project on any Mac is off the list unless what's in it needs you, or
        // is pinned.
        let mut lane = codealong_peer::model::Lane::new("/scratch", "Elsewhere", "scratch");
        lane.hidden = true;
        let pinned = Session { pin: Some(0), ..Session::new(Harness::Claude, "claude", "a") };
        lane.sessions = vec![pinned, Session::new(Harness::Claude, "claude", "b")];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let keys: Vec<String> = all_rows(&[(mac, &replica)]).into_iter().map(|r| r.key).collect();
        assert_eq!(keys, ["@m:claude:claude:a"]);
    }

    #[test]
    fn a_sessions_row_has_its_id_and_its_worktrees_pr_as_the_prs_listed_have_it() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.repo_slug = Some("o/app".into());
        lane.pr = Some(serde_json::from_value(serde_json::json!({"number": 7, "title": "Fix it", "url": "https://github.com/O/App/pull/7", "state": "open", "checks": {"passed": 0, "failed": 0, "pending": 0, "skipped": 0, "failing": []}, "merge": "clean", "updatedAt": 0, "mergedAt": null, "closedAt": null})).unwrap());
        lane.sessions = vec![Session::new(Harness::Claude, "claude", "6e07c149")];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let feeds = [(mac, &replica)];
        let rows = all_rows(&feeds);
        assert_eq!((rows[0].key.as_str(), rows[0].id.as_str()), ("@m:claude:claude:6e07c149", "6e07c149"));
        let pr = rows[0].worktree_pr.clone().unwrap();
        assert_eq!((pr.number, pr.url.as_str()), (7, "https://github.com/O/App/pull/7"));
        // Its key is the PR's among the PRs listed, so Open PR finds its page here.
        let listed = all_prs(&feeds, &crate::github::You::default());
        assert_eq!(listed.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), [pr.key.as_str()]);
    }

    /// An emoji as its Mac sent it; a picture by the path its Mac reads it from, with the emoji
    /// it has beside it.
    #[test]
    fn an_emblem_is_an_emoji_or_a_picture_read_from_its_mac() {
        let sent = |emoji: Option<&str>, picture: Option<&str>| codealong_peer::model::Emblem { emoji: emoji.map(String::from), picture: picture.map(String::from), name: "t rex".into() };
        assert_eq!(Emblem::from(&sent(Some("🦖"), None)), Emblem { emoji: Some("🦖".into()), picture: None, name: "t rex".into() });
        let drawn = Emblem::from(&sent(Some("🦖"), Some("0123456789abcdef.png")));
        assert_eq!((drawn.emoji.as_deref(), drawn.picture.as_deref()), (Some("🦖"), Some("images/0123456789abcdef.png")));
        assert_eq!(Emblem::from(&sent(None, Some("0123456789abcdef.png"))).emoji, None);
    }

    fn item(kind: &str, cursor: u64, id: Option<&str>, output: Option<&str>) -> api::Item {
        api::Item { at: cursor as i64, kind: kind.into(), text: format!("{kind} {cursor}"), from: None, from_key: None, from_side: None, fyi: false, glance: None, id: id.map(String::from), input: None, about: None, output: output.map(String::from), output_clipped: false, failed: false, fork_after_turn: false, withdrawn: false, stop: false, blocked: None, questions: vec![], answers: Default::default(), link: None, sent: None, earlier: false, cursor, n: 0 }
    }

    /// A PR's card says `#<number>` in its first happening, each happening short, as the Mac's
    /// MessageCard.tsx `GlanceLine` does since 2026-11-23, older Macs' words included.
    #[test]
    fn a_pr_cards_head_weaves_its_number_into_what_happened() {
        use codealong_peer::glance::{About, Glance, Part, Pr};
        let none = |_: &str| None;
        let said = |parts: &[&str], number: u64, about: About| {
            let url = format!("https://github.com/o/r/pull/{number}");
            let g = Glance { about, pr: Some(Pr { number, title: "Fix the parser".into(), url: Some(url.clone()) }), parts: parts.iter().map(|l| Part { line: l.to_string(), ..Part::default() }).collect(), ..Glance::default() };
            glance_title(&g, &none).replace(&format!("[#{number}]({url})"), &format!("#{number}"))
        };
        let cases: &[(&[&str], &str)] = &[
            (&["ken approved it", "conflicts with main"], "ken approved #430 · conflicts with main"),
            (&["ken approved it", "Its branch now conflicts with main, its base"], "ken approved #430 · conflicts with main"),
            (&["ana asked for changes"], "ana requested changes on #430"),
            (&["ana requested changes"], "ana requested changes on #430"),
            (&["ana asked for changes", "ana commented on src/a.ts"], "ana requested changes on #430 · ana commented on src/a.ts"),
            (&["ana commented"], "ana commented on #430"),
            (&["ana commented on src/a.ts"], "ana commented on src/a.ts in #430"),
            (&["ana reviewed it"], "ana reviewed #430"),
            (&["ana had a review dismissed"], "ana's review dismissed on #430"),
            (&["ana's review dismissed"], "ana's review dismissed on #430"),
            (&["approved"], "#430 approved"),
            (&["It was approved"], "#430 approved"),
            (&["merged"], "#430 merged"),
            (&["It was merged"], "#430 merged"),
            (&["closed"], "#430 closed"),
            (&["It was closed without being merged"], "#430 closed"),
            (&["changes asked for"], "Changes requested on #430"),
            (&["changes requested"], "Changes requested on #430"),
            (&["Changes were asked for"], "Changes requested on #430"),
            (&["checks failed: lint, test"], "#430 checks failed: lint, test"),
            (&["Its checks failed: lint, test"], "#430 checks failed: lint, test"),
            (&["conflicts with main"], "#430 conflicts with main"),
            (&["Its branch now conflicts with its base"], "#430 conflicts"),
            (&["conflicts"], "#430 conflicts"),
            (&["something unexpected"], "#430 · something unexpected"),
            (&[], "#430"),
        ];
        for (parts, want) in cases {
            assert_eq!(said(parts, 430, About::Pr), *want, "{parts:?}");
        }
        assert_eq!(said(&["Codex, gpt-5.5 reviewed it"], 7, About::Review), "Codex, gpt-5.5 reviewed #7");
        assert_eq!(said(&["Codex, gpt-5.5 reviewed it, with 2 comments on lines"], 7, About::Review), "Codex, gpt-5.5 reviewed #7 · 2 comments");
        assert_eq!(said(&["Codex, gpt-5.5 reviewed it, with a comment on a line"], 7, About::Review), "Codex, gpt-5.5 reviewed #7 · 1 comment");
        assert_eq!(said(&["Codex, gpt-5.5 reviewed it · 3 comments"], 7, About::Review), "Codex, gpt-5.5 reviewed #7 · 3 comments");
        // Not a review's comments: as it was written.
        assert_eq!(said(&["reviewed it, with 2 comments on lines"], 7, About::Review), "#7 · reviewed it, with 2 comments on lines");
    }

    /// A card names the schedule it came from and each PR of a batch, as the Mac's MessageCard.tsx
    /// `GlanceLine` does since 2026-12-06: the schedule by its name (words: the phone shows no
    /// schedules), each PR a link by its number, with its repo where two share one; reviews asked
    /// of several PRs at once are counted. What a Mac of 0.43 or earlier wrote reads the same.
    #[test]
    fn a_card_names_its_schedule_and_the_prs_of_a_batch() {
        use codealong_peer::glance::{About, Glance, Named, Part, Pr};
        let none = |_: &str| None;
        let title = |g: Glance| Card::codealong(Some(&g), &none).title;
        let ci = || Some(Named { key: "s-ops12345".into(), title: "Main *CI*".into() });
        let line = |l: &str| Part { line: l.into(), ..Part::default() };
        // As a Mac of 0.44 writes a schedule's run: its line still leads with the name, for older
        // Macs, which the card says once.
        assert_eq!(title(Glance { about: About::Schedule, schedule: ci(), parts: vec![line("Main *CI* · new output")], ..Glance::default() }), "Main \\*CI\\* · new output");
        assert_eq!(title(Glance { about: About::Schedule, schedule: ci(), parts: vec![line("Main *CI*: manual")], ..Glance::default() }), "Main \\*CI\\* · manual");
        assert_eq!(title(Glance { about: About::Schedule, schedule: ci(), parts: vec![line("Main *CI*")], ..Glance::default() }), "Main \\*CI\\*");
        let bare = Card::codealong(Some(&Glance { about: About::Schedule, schedule: ci(), ..Glance::default() }), &none);
        assert_eq!((bare.icon, bare.title.as_str(), bare.head_only), (CardIcon::Schedule, "Main \\*CI\\*", true));
        // As a Mac before the schedule was named wrote it.
        assert_eq!(title(Glance { about: About::Schedule, parts: vec![line("“Main CI” ran")], ..Glance::default() }), "Main CI");
        assert_eq!(title(Glance { about: About::Schedule, parts: vec![line("“Main CI”: new output")], ..Glance::default() }), "Main CI · new output");
        assert_eq!(title(Glance { about: About::Schedule, parts: vec![line("Main CI ran")], ..Glance::default() }), "Main CI ran");
        // Reviews asked of several PRs at once, two of them #7 in different repos.
        let pr = |repo: &str, n: u64| Some(Pr { number: n, title: "A".into(), url: Some(format!("https://github.com/acme/{repo}/pull/{n}")) });
        let review = |repo: &str, n: u64, l: &str| Part { pr: pr(repo, n), line: l.into(), ..Part::default() };
        assert_eq!(
            title(Glance { about: About::Review, parts: vec![review("api", 7, "Review acme/api#7"), review("web", 7, "Review acme/web#7")], ..Glance::default() }),
            "2 reviews: [acme/api#7](https://github.com/acme/api/pull/7), [acme/web#7](https://github.com/acme/web/pull/7)"
        );
        assert_eq!(title(Glance { about: About::Review, parts: vec![review("api", 7, "Review #7"), review("api", 8, "")], ..Glance::default() }), "2 reviews: [#7](https://github.com/acme/api/pull/7), [#8](https://github.com/acme/api/pull/8)");
        // A batch of other news: each part what it names, then its words, said short.
        let batch = Glance {
            about: About::Other,
            parts: vec![
                Part { schedule: ci(), line: "Main *CI* · fired".into(), ..Part::default() },
                review("web", 9, "#9 ken approved it"),
                review("web", 10, "#10 Its branch now conflicts with main, its base"),
                Part { session: Some(Named { key: "claude:work:h".into(), title: "Audit".into() }), line: "finished".into(), ..Part::default() },
            ],
            ..Glance::default()
        };
        assert_eq!(title(batch), "Main \\*CI\\* · fired · [#9](https://github.com/acme/web/pull/9) ken approved it · [#10](https://github.com/acme/web/pull/10) conflicts with main · “Audit” finished");
        // A PR's news whose first part names a helper: the PR, then each part.
        let helper = Glance { about: About::Pr, pr: pr("web", 4), parts: vec![Part { session: Some(Named { key: "claude:work:h".into(), title: "Audit".into() }), line: "finished".into(), ..Part::default() }], ..Glance::default() };
        assert_eq!(title(helper), "[#4](https://github.com/acme/web/pull/4) · “Audit” finished");
    }

    /// What's neither yours nor the agent's is a card, as the Mac's MessageCard.tsx draws it:
    /// Codealong's with its line its head alone, the PR and each helper it names a link; another
    /// session's by who it's from, the sender a link to its session.
    #[test]
    fn codealongs_messages_and_other_sessions_are_cards() {
        use codealong_peer::glance::{About, Glance, Named, Part, Pr};
        // The sessions listed here: one renamed since the message named it.
        let listed = |key: &str| match key {
            "claude:work:k1" => Some("Check staging again".to_string()),
            "claude:work:k2" | "@4f2a:claude:work:k2" => Some("Review the parser".to_string()),
            _ => None,
        };
        let shown = |i: api::Item| {
            let mut t = Thread::default();
            t.take(api::Page { items: vec![i], before: None, after: 10 }, false);
            t.shown(&listed).pop().unwrap().card
        };
        let news = Glance {
            about: About::Pr,
            pr: Some(Pr { number: 397, title: "Cursor *file* tools".into(), url: Some("https://github.com/acme/web/pull/397".into()) }),
            parts: vec![
                Part { line: "ana asked for changes".into(), ..Part::default() },
                Part { session: Some(Named { key: "claude:work:k1".into(), title: "Check staging".into() }), line: "ended its turn".into(), ..Part::default() },
            ],
            ..Glance::default()
        };
        let card = shown(api::Item { glance: Some(news.clone()), ..item("codealong", 1, None, None) }).unwrap();
        assert_eq!(card.icon, CardIcon::Pr);
        assert_eq!(card.title, "ana requested changes on [#397](https://github.com/acme/web/pull/397) · [“Check staging again”](codealong://session/claude:work:k1) ended its turn");
        assert!(card.head_only);
        // A session not listed here is the title the message gave it, as words.
        let gone = Glance { about: About::Helper, parts: vec![Part { session: Some(Named { key: "claude:work:gone".into(), title: "Old *helper*".into() }), line: "ended its turn".into(), ..Part::default() }], ..Glance::default() };
        assert_eq!(shown(api::Item { glance: Some(gone), ..item("codealong", 1, None, None) }).unwrap().title, "“Old \\*helper\\*” ended its turn");
        // A PR whose address isn't a PR's is named without a link; one with no parts is its name.
        let unlinked = Glance { pr: Some(Pr { number: 4, title: "Fix it".into(), url: None }), parts: vec![], ..news.clone() };
        assert_eq!(shown(api::Item { glance: Some(unlinked), ..item("codealong", 1, None, None) }).unwrap().title, "#4");
        let helper = Glance { about: About::Helper, parts: news.parts[1..].to_vec(), ..Glance::default() };
        assert_eq!(shown(api::Item { glance: Some(helper), ..item("codealong", 1, None, None) }).unwrap().icon, CardIcon::Helper);
        // One from a Mac before the line is Codealong's by its first lines, as is one whose line
        // says nothing.
        let first_lines = Some(Card { icon: CardIcon::Codealong, title: "Codealong".into(), head_only: false, start: None, first_lines: FIRST_LINES, line: None, whole: false, links: false, fyi: false, said: None });
        assert_eq!(shown(item("codealong", 1, None, None)), first_lines);
        let empty: Glance = serde_json::from_value(serde_json::json!({ "about": "helper", "line": "ended its turn" })).unwrap();
        assert_eq!(shown(api::Item { glance: Some(empty), ..item("codealong", 1, None, None) }), first_lines);
        // Another session's names its sender, as a link where the message said which session,
        // then the message on its line.
        let from = |from: Option<&str>, key: Option<&str>| shown(api::Item { from: from.map(String::from), from_key: key.map(String::from), ..item("peer", 1, None, None) }).unwrap();
        assert_eq!(from(Some("Review the parser"), Some("@4f2a:claude:work:k2")), Card { icon: CardIcon::Peer, title: "[Review the parser](codealong://session/@4f2a:claude:work:k2)".into(), head_only: true, start: None, first_lines: FIRST_LINES, line: Some("peer 1".into()), whole: true, links: false, fyi: false, said: None });
        assert_eq!(from(Some("Review the parser"), None).title, "Review the parser");
        assert_eq!(from(None, Some("claude:work:k2")).title, "[Another session](codealong://session/claude:work:k2)");
        assert_eq!(from(None, None).title, "Another session");
        assert_eq!(from(Some("Gone"), Some("claude:work:gone")).title, "Gone");
        assert_eq!(from(Some("Fix *it*"), None).title, "Fix \\*it\\*");
        // Sent as an FYI, it says so; written with marks or links, it opens to them.
        let said = |text: &str, fyi: bool| shown(api::Item { text: text.into(), fyi, ..item("peer", 1, None, None) }).unwrap();
        assert!(said("Done.", true).fyi);
        let marked = said("Use the **staging** region.", false);
        assert_eq!((marked.line.as_deref(), marked.whole, marked.links), (Some("Use the staging region."), false, false));
        let linked = said("PR is up: https://example.com/acme/web/pull/12", false);
        assert!(linked.links);
        // The session's side conversation's links to it: by its id where the message gave one,
        // else by when it came; one from another session that says the same is that session's.
        let side = |from: Option<&str>, side: Option<&str>, at: i64| shown(api::Item { at, from: from.map(String::from), from_side: side.map(String::from), ..item("peer", 1, None, None) }).unwrap().title;
        assert_eq!(side(Some("Side conversation"), Some("s-7f3a"), 5), "[Side conversation](codealong://side/s-7f3a)");
        assert_eq!(side(None, Some("s-7f3a"), 5), "[Side conversation](codealong://side/s-7f3a)");
        assert_eq!(side(Some("Side conversation"), None, 1_700_000), "[Side conversation](codealong://side/?at=1700000)");
        assert_eq!(side(Some("Side conversation"), None, 0), "[Side conversation](codealong://side/?at=0)");
        // One that doesn't say when goes by the item before it.
        let mut t = Thread::default();
        let said = api::Item { at: 1_650_000, ..item("agent", 1, None, None) };
        let undated = api::Item { at: 0, from: Some("Side conversation".into()), ..item("peer", 2, None, None) };
        t.take(api::Page { items: vec![said, undated], before: None, after: 10 }, false);
        assert_eq!(t.shown(&listed).pop().unwrap().card.unwrap().title, "[Side conversation](codealong://side/?at=1650000)");
        assert_eq!(shown(api::Item { from: Some("Side conversation".into()), from_key: Some("claude:work:k2".into()), ..item("peer", 1, None, None) }).unwrap().title, "[Side conversation](codealong://session/claude:work:k2)");
        // One the session took back is still its card, which shows it whole, saying so.
        assert_eq!(shown(api::Item { withdrawn: true, ..item("peer", 1, None, None) }).map(|c| c.icon), Some(CardIcon::Peer));
        // What else the conversation has isn't a card.
        assert_eq!(shown(item("note", 1, None, None)), None);
        assert_eq!(shown(item("you", 1, None, None)), None);
    }

    /// A held message names who it's from as a link to that session, where its Mac said which.
    #[test]
    fn a_held_message_names_its_sender_as_a_link() {
        let held = |label: &str, key: Option<&str>| api::Pending { id: "held-1".into(), label: label.into(), message: true, from_key: key.map(String::from), ..Default::default() };
        let listed = |key: &str| (key != "claude:work:gone").then(|| "Fix".to_string());
        assert_eq!(pending_label(&held("From “Review the [parser]”", Some("claude:work:k2")), &listed), "From [“Review the \\[parser\\]”](codealong://session/claude:work:k2)");
        assert_eq!(pending_label(&held("3 messages, the latest from “Fix”", Some("claude:work:k3")), &listed), "3 messages, the latest from [“Fix”](codealong://session/claude:work:k3)");
        // Without a key, a name, or a session listed here, it's as its Mac wrote it.
        assert_eq!(pending_label(&held("From “Fix”", None), &listed), "From “Fix”");
        assert_eq!(pending_label(&held("From another session", Some("claude:work:k3")), &listed), "From another session");
        assert_eq!(pending_label(&held("From “Gone”", Some("claude:work:gone")), &listed), "From “Gone”");
        // Its name keeps what Markdown would read as marks, linked or not.
        assert_eq!(pending_label(&held("From “Fix ~~old~~ markup”", None), &listed), "From “Fix \\~\\~old\\~\\~ markup”");
        // Only the name is the link: what a held wake's label says after it stays words.
        assert_eq!(pending_label(&held("Resume & send from “Fix” · skips permission prompts", Some("claude:work:k3")), &listed), "Resume & send from [“Fix”](codealong://session/claude:work:k3) · skips permission prompts");
        assert_eq!(pending_label(&held("Resume & send from “Fix *it*” · skips permission prompts", None), &listed), "Resume & send from “Fix \\*it\\*” · skips permission prompts");
        // A title that quotes something is the name whole, to its last closing quote.
        assert_eq!(
            pending_label(&held("Resume & send from “Fix “Retry” in *parser*” · skips permission prompts", Some("claude:work:k3")), &listed),
            "Resume & send from [“Fix “Retry” in \\*parser\\*”](codealong://session/claude:work:k3) · skips permission prompts"
        );
        // A name with no closing quote runs to the end, as before.
        assert_eq!(pending_label(&held("From “Fix", Some("claude:work:k3")), &listed), "From [“Fix](codealong://session/claude:work:k3)");
    }

    /// Another session's message held for a session that isn't running says it resumes it, and
    /// where, with Resume & send; once it's running again, Deliver; a warning first where the
    /// session skips the prompts its sender asks. It's a message too, for a phone that doesn't know
    /// it, and no held message answers it.
    #[test]
    fn a_held_wake_says_it_resumes_the_session_and_where() {
        let wake = |escalates: bool| api::Pending {
            id: "wake-1".into(),
            label: "Resume & send from “Fix”".into(),
            input: Some("Rebuild the launcher.".into()),
            message: true,
            from_key: Some("claude:work:k3".into()),
            wake: Some(api::WakeAsk { place: "in the background".into(), escalates }),
            ..Default::default()
        };
        let none: Named = &|_| None;
        let asked = |escalates, live| pending_of(wake(escalates), false, live, "Studio", none).wake.unwrap();
        let stopped = asked(false, false);
        assert_eq!((stopped.button.as_str(), stopped.busy.as_str()), ("Resume & send", "Resuming…"));
        assert_eq!(stopped.says, "It isn’t running. Resumes in the background with this message.");
        assert_eq!(stopped.does, "Resumes this session in the background and sends it as that session’s words");
        assert!(!stopped.escalates);
        let running = asked(false, true);
        assert_eq!((running.button.as_str(), running.busy.as_str()), ("Deliver", "Delivering…"));
        assert_eq!(running.says, "It’s running again. Deliver to send it as that session’s message.");
        assert_eq!(running.does, "Delivers it to the session as that session’s words");
        let warns = asked(true, false);
        assert!(warns.escalates);
        assert_eq!(warns.says, "This session skips permission prompts (its sender doesn’t). Resumes in the background with this message.");
        assert_eq!(asked(true, true).says, "This session skips permission prompts (its sender doesn’t). Deliver to send it as that session’s message.");
        // A Mac that names no place: it resumes, without saying where.
        let nowhere = api::Pending { wake: Some(api::WakeAsk { place: " ".into(), escalates: false }), ..wake(false) };
        assert_eq!(pending_of(nowhere, false, false, "Studio", none).wake.unwrap().says, "It isn’t running. Resumes with this message.");
        let p = pending_of(wake(false), false, false, "Studio", none);
        assert!(p.message && p.questions.is_empty() && !p.held_answers);
        assert_eq!(p.input.as_deref(), Some("Rebuild the launcher."));
        // A held message that isn't a wake has none.
        assert!(pending_of(api::Pending { wake: None, ..wake(false) }, false, false, "Studio", none).wake.is_none());
    }

    /// A bot's page shows only what you wrote of what its session holds: not Codealong's own, nor
    /// another session's, nor a schedule's run.
    #[test]
    fn a_bots_page_shows_only_the_queued_messages_you_wrote() {
        let held = |id: &str, text: &str, not_yours: bool| HeldMessage {
            id: id.into(),
            at: 1,
            text: text.into(),
            words: Some(text.into()),
            not_yours: not_yours.then(|| HeldCard { card: Card::peer("Done", Sender { from: Some("Fix"), from_key: None, from_side: None }, 1, false, &|_| None), said: "Done".into() }),
        };
        let queued = vec![
            held("1", "Look at the logs too", false),
            held("2", "Done", true),
            held("3", "Look over the sessions.\n\nThis comes from the schedule \u{201c}Watch\u{201d}: its 8:00 run.", false),
            held("4", "And the schedule \u{201c}Watch\u{201d} too", false),
        ];
        assert_eq!(yours_queued(queued).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["1", "4"]);
    }

    /// An agent's ask to read a session across a boundary group, or to send one a message out of
    /// its own, says what Allow or Send lets through and Deny keeps in, as the Mac's card does,
    /// with the session across a link where this phone lists it; a message reads as prose, and
    /// neither is answered with a held message.
    #[test]
    fn a_crossing_says_what_it_lets_out_and_links_the_session_across() {
        let across = api::Crossing { key: "claude:work:k7".into(), title: "Astra review".into(), group: "authorized".into(), wake: None, there: None };
        let read = api::Pending { id: "x-1".into(), label: "Read “Astra review” · kept in authorized".into(), read: Some(across.clone()), ..Default::default() };
        let leaves = api::Pending { id: "x-2".into(), label: "Send to “Astra review” · leaves authorized".into(), input: Some("The fix is on *main*.".into()), leaves: Some(across), ..Default::default() };
        let listed = |key: &str| (key == "claude:work:k7").then(|| "Astra review".to_string());
        let none: Named = &|_| None;
        let r = pending_of(read.clone(), false, false, "Studio", &listed);
        assert_eq!(r.label, "Read [“Astra review”](codealong://session/claude:work:k7) · kept in authorized");
        let c = r.crossing.unwrap();
        assert!(!c.sends);
        assert_eq!((c.button.as_str(), c.busy.as_str(), c.group.as_str()), ("Allow", "Allowing…", "authorized"));
        assert_eq!(c.says, "It’s in the boundary authorized, which this session isn’t in. Allow lets this session read it from now on.");
        assert_eq!(c.denies, "Keeps it in the boundary: its agent is told no, or write below what to do instead");
        let l = pending_of(leaves.clone(), false, false, "Studio", &listed);
        assert_eq!(l.label, "Send to [“Astra review”](codealong://session/claude:work:k7) · leaves authorized");
        assert_eq!(l.input.as_deref(), Some("The fix is on *main*."));
        let c = l.crossing.unwrap();
        assert!(c.sends);
        assert_eq!((c.button.as_str(), c.busy.as_str()), ("Send", "Sending…"));
        assert_eq!(c.says, "It’s outside the boundary authorized this session is in. Send lets this message out to it, in Codealong’s name.");
        assert_eq!(c.does, "Sends this message out of the boundary to that session");
        // A session this phone doesn't list is named as its Mac wrote it, not a link, and its title
        // stays words.
        assert_eq!(pending_of(read.clone(), false, false, "Studio", none).label, "Read “Astra review” · kept in authorized");
        let marked = api::Pending { label: "Read “Review *draft*” · kept in authorized".into(), ..read.clone() };
        assert_eq!(pending_of(marked, false, false, "Studio", none).label, "Read “Review \\*draft\\*” · kept in authorized");
        // A held message never answers it (it asks no questions), and one that's neither has none.
        assert!(!l.held_answers && l.questions.is_empty());
        // To a session that isn't running it resumes it, and says where; first, where that one skips
        // the prompts this one asks, that.
        let resumes = |escalates: bool| {
            let to = leaves.leaves.clone().map(|c| api::Crossing { wake: Some(api::WakeAsk { place: "in the background".into(), escalates }), ..c });
            pending_of(api::Pending { label: "Resume & send to “Astra review” · leaves authorized · skips permission prompts".into(), leaves: to, ..leaves.clone() }, false, false, "Studio", &listed)
        };
        let p = resumes(false);
        assert_eq!(p.label, "Resume & send to [“Astra review”](codealong://session/claude:work:k7) · leaves authorized · skips permission prompts");
        // It's the other session that's resumed, not this one.
        assert!(p.wake.is_none());
        let c = p.crossing.unwrap();
        assert_eq!((c.button.as_str(), c.busy.as_str(), c.escalates), ("Resume & send", "Resuming…", false));
        assert_eq!(c.says, "It isn’t running. Resumes in the background with this message, in Codealong’s name.");
        assert_eq!(c.does, "Resumes that session in the background and sends it this message, out of the boundary");
        let c = resumes(true).crossing.unwrap();
        assert!(c.escalates && c.says.starts_with("It skips permission prompts (this session doesn’t). Resumes in the background"));
        // A question to a teammate names no session.
        let asks = api::Pending { id: "x-3".into(), label: "Ask Sam Smith about northwind/web#12 · leaves authorized".into(), input: Some("Ship it?".into()), leaves: Some(api::Crossing { group: "authorized".into(), ..Default::default() }), ..Default::default() };
        let p = pending_of(asks, false, false, "Studio", &listed);
        assert_eq!(p.label, "Ask Sam Smith about northwind/web#12 · leaves authorized");
        let c = p.crossing.unwrap();
        assert_eq!((c.sends, c.button.as_str(), c.busy.as_str()), (true, "Ask", "Asking…"));
        assert_eq!(c.says, "Your teammate is outside the boundary authorized this session is in. Ask sends them this question, as your agent’s.");
        assert!(pending_of(api::Pending { read: None, ..read }, false, false, "Studio", none).crossing.is_none());
    }

    /// A message for a session on another of your Macs shows exactly what goes, with whose boundary
    /// keeps that session there, and one that didn't go why, as the Mac's LetOutThere.tsx does.
    #[test]
    fn a_message_for_another_mac_shows_exactly_what_goes_and_where() {
        let none: Named = &|_| None;
        let there = api::CrossingThere {
            machine: "Mac mini".into(),
            account: "claude-lab".into(),
            kept: api::KeptThere::Other { name: "atlas".into() },
            stopped: true,
            files: vec![api::FileGoing { name: "error.png".into(), path: "images/0123456789abcdef.png".into(), size: 10_240 }],
            failed: None,
            until: 1_000,
        };
        let ask = |there: api::CrossingThere| {
            let leaves = api::Crossing { key: "@9f8e7d6c5b:claude:claude-lab:hero".into(), title: "Redo the hero".into(), group: "northwind".into(), wake: None, there: Some(there) };
            pending_of(api::Pending { id: "letout-7".into(), label: "Send to “Redo the hero” on Mac mini · leaves northwind".into(), input: Some("It **fails** \u{202e}here\u{200b} 👩\u{200d}💻".into()), leaves: Some(leaves), ..Default::default() }, false, false, "Studio", none)
        };
        let p = ask(there.clone());
        assert_eq!(p.label, "Send to “Redo the hero” on Mac mini · leaves northwind");
        let c = p.crossing.unwrap();
        assert_eq!((c.button.as_str(), c.deny.as_str(), c.busy.as_str(), c.escalates), ("Send", "Don’t send", "Sending…", false));
        assert_eq!(c.says, "It isn’t running, so Mac mini may ask you to resume it. Goes once, as this agent’s message, not yours.");
        assert_eq!(c.does, "Sends exactly this to that session on Mac mini, once");
        let t = c.there.unwrap();
        assert_eq!((t.kept.as_str(), t.outside, t.account.as_deref(), t.failed), ("In another boundary there, atlas", true, Some("claude-lab"), false));
        assert_eq!(t.text, "It **fails** ⟨U+202E⟩here⟨U+200B⟩ 👩\u{200d}💻");
        assert_eq!(t.pictures, [PictureGoing { name: "error.png".into(), path: "images/0123456789abcdef.png".into(), size: "10 KB".into() }]);
        // One that didn't go says why, and how long it's held.
        let c = ask(api::CrossingThere { failed: Some("Mac mini isn’t connected.".into()), kept: api::KeptThere::Unsaid, account: String::new(), ..there.clone() }).crossing.unwrap();
        assert_eq!((c.button.as_str(), c.says.as_str()), ("Send again", "Mac mini isn’t connected. It wasn’t sent, and is held here until {at:1000}."));
        let t = c.there.unwrap();
        assert_eq!((t.kept.as_str(), t.outside, t.account, t.failed, t.until), ("Its boundary isn’t known", true, None, true, 1_000));
        let kept = |kept| ask(api::CrossingThere { kept, ..there.clone() }).crossing.unwrap().there.map(|t| (t.kept, t.outside)).unwrap();
        assert_eq!(kept(api::KeptThere::Same { name: "northwind".into() }), ("Also in northwind there".into(), false));
        assert_eq!(kept(api::KeptThere::None), ("In no boundary there".into(), true));
    }

    #[test]
    fn a_file_past_what_a_request_takes_says_so_by_name() {
        assert_eq!(file_too_big("run.log".into(), 20 * 1024 * 1024), None);
        assert_eq!(file_too_big("export.csv".into(), 20 * 1024 * 1024 + 1).as_deref(), Some("“export.csv” is over 20 MB, too big to send."));
    }

    /// A link an MCP server asks you to open is opened before its agent is told, as the Mac's box
    /// has it: Open link, then Continue; never Always, and kept by which asking it is.
    #[test]
    fn a_link_to_open_is_opened_before_its_agent_is_told() {
        const URL: &str = "https://chatgpt.com/apps/northwind/reconnect";
        let none: Named = &|_| None;
        let asks = api::Pending { id: "elicitation-e1".into(), label: "Reconnect Northwind on ChatGPT to restore access for this request".into(), input: Some(URL.into()), link: Some(URL.into()), always: true, instance: Some(42), ..Default::default() };
        let p = pending_of(asks.clone(), true, true, "Studio", none);
        let link = p.link.clone().expect("a link to open");
        assert_eq!((link.url.as_str(), link.asked.as_str()), (URL, "elicitation-e1|42"));
        assert_eq!((link.open.as_str(), link.go_on.as_str()), ("Open link", "Continue"));
        assert_eq!((link.says.as_str(), link.says_opened.as_str()), ("Open it to sign in there, then continue here", "Continue once you\u{2019}re done there: its agent tries again"));
        // What the server says of it heads the card, the link under it; not a call to run code,
        // nor one to allow from now on.
        assert_eq!((p.label.as_str(), p.input.as_deref(), p.code.is_none(), p.always), ("Reconnect Northwind on ChatGPT to restore access for this request", Some(URL), true, false));
        // Its id alone where its Mac stamps no instance.
        assert_eq!(pending_of(api::Pending { instance: None, ..asks.clone() }, true, true, "Studio", none).link.unwrap().asked, "elicitation-e1");
        // One that can't be answered here is only to read; a Mac before 0.55 sends no link, and
        // it's a call to allow.
        assert!(pending_of(api::Pending { cannot: Some("Answer it on its Mac".into()), ..asks.clone() }, true, true, "Studio", none).link.is_none());
        let older = pending_of(api::Pending { link: None, ..asks }, true, true, "Studio", none);
        assert!(older.link.is_none() && older.always);
    }

    /// What Codealong holds for a session while it waits on you says who sent it and when, the
    /// sender a link where this phone lists it, and is offered as the answer only to questions
    /// that take words of your own, as the Mac's card offers it.
    #[test]
    fn messages_held_while_it_waits_say_who_and_answer_only_what_takes_words() {
        let listed = |key: &str| (key != "claude:work:gone").then(|| "Fix".to_string());
        let held = |from: &str, key: Option<&str>, at: i64| api::HeldMessage { id: "h1".into(), from: from.into(), from_key: key.map(String::from), from_side: None, text: "Use the *staging* region.".into(), at };
        let of = |m: api::HeldMessage| held_of(&m, &listed);
        assert_eq!(of(held("Fix the [build]", Some("claude:work:k2"), 1_650_000)).from, "Held from [Fix the \\[build\\]](codealong://session/claude:work:k2) · {ago:1650000}");
        assert_eq!(of(held("Side conversation", None, 0)).from, "Held from Side conversation");
        assert_eq!(of(held("Gone", Some("claude:work:gone"), 5)).from, "Held from Gone · {ago:5}");
        assert_eq!(of(held("Codealong", None, 5)).text, "Use the *staging* region.");

        let question = |form: Option<api::FormField>| api::Question { question: "Where?".into(), header: None, options: vec![], multi_select: false, form };
        let asks = |qs: Vec<api::Question>| api::Pending { id: "q".into(), label: "Asks you".into(), questions: qs, instance: Some(7), held: vec![held("Fix", Some("claude:work:k2"), 5)], ..Default::default() };
        let answers = |p: api::Pending| pending_of(p, false, false, "Studio", &listed).held_answers;
        let p = pending_of(asks(vec![question(None)]), false, false, "Studio", &listed);
        assert_eq!((p.held.len(), p.held_answers, p.instance), (1, true, Some(7)));
        // Not where what it asks takes only choices, hidden or particular words, or can't be
        // answered here; nor a call to allow.
        for field in [api::FormField { choices_only: true, ..Default::default() }, api::FormField { secret: true, ..Default::default() }, api::FormField { hint: Some("A whole number".into()), ..Default::default() }] {
            assert!(!answers(asks(vec![question(None), question(Some(field))])));
        }
        assert!(!answers(asks(vec![question(Some(api::FormField { hint: Some(" ".into()), ..Default::default() }))])));
        assert!(answers(asks(vec![question(Some(api::FormField::default()))])));
        assert!(!answers(api::Pending { plan: true, ..asks(vec![question(None)]) }));
        assert!(!answers(api::Pending { message: true, ..asks(vec![question(None)]) }));
        assert!(!answers(api::Pending { exiting: true, ..asks(vec![question(None)]) }));
        assert!(!answers(api::Pending { dialog: true, ..asks(vec![question(None)]) }));
        assert!(!answers(api::Pending { no_message_answer: true, ..asks(vec![question(None)]) }));
        assert!(!answers(api::Pending { cannot: Some("Answer it in its terminal.".into()), ..asks(vec![question(None)]) }));
        let call = pending_of(asks(vec![]), false, false, "Studio", &listed);
        assert!(!call.held_answers && call.held.len() == 1);
    }

    /// A browser tab a session works in says what its chip says, and opens here unless its page
    /// is on the session's Mac itself, as the Mac's chip on another device does.
    #[test]
    fn browser_tabs_open_here_unless_their_page_is_on_its_mac() {
        use codealong_peer::model::{BrowserTab as Tab, TabBrowser};
        let tab = |url: &str, title: &str, open: bool, profile: Option<&str>| BrowserTab::from(&Tab { browser: TabBrowser::Chrome, tab_id: Some("12".into()), window_id: None, url: url.into(), title: title.into(), profile: profile.map(String::from), profile_dir: None, open, at: 5_000 });
        let docs = tab("https://docs.northwind.dev/deploys", "Deploys · Northwind", true, Some("Work"));
        assert_eq!((docs.label.as_str(), docs.opens, docs.says.as_str()), ("Deploys · Northwind", true, "Last reported open in Chrome (Work) · {ago:5000}"));
        let closed = tab("https://www.atlas.example/reports/", "New Tab", false, None);
        assert_eq!((closed.label.as_str(), closed.says.as_str()), ("atlas.example/reports", "Closed · Chrome · {ago:5000}"));
        for local in ["http://localhost:5173/", "http://app.localhost/", "http://127.0.0.1:8080/x", "http://127.4.0.9/", "http://[::1]:3000/", "http://[0:0:0:0:0:0:0:1]/", "http://[::ffff:127.0.0.1]:80/", "http://[::]/", "http://0.0.0.0/", "http://LocalHost./"] {
            let t = tab(local, "Preview", true, None);
            assert!(!t.opens && t.says.starts_with("Local to its Mac · Chrome"), "{local}");
        }
        // Not a web page, or a host that only starts like one: as it is.
        assert!(!tab("chrome://settings", "Settings", true, None).opens);
        assert!(tab("https://localhost.northwind.dev/", "Site", true, None).opens);
        assert!(tab("https://127.northwind.dev/", "Site", true, None).opens);
        // An IPv4 address as a browser reads it, however short.
        for local in ["http://127.1/", "http://2130706433/", "http://0x7f.0.0.1/", "http://0177.0.0.1/", "http://0/"] {
            assert!(!tab(local, "Preview", true, None).opens, "{local}");
        }
        for web in ["http://128.1/", "http://8.8.8.8/", "http://10.0.0.127/", "http://127.0.0.1.northwind.dev/"] {
            assert!(tab(web, "Site", true, None).opens, "{web}");
        }
        assert!(tab("http://[2001:db8::1]/", "Site", true, None).opens);
        assert!(tab("https://user@docs.northwind.dev/", "Site", true, None).opens);
    }

    /// A call that handed you files shows them in its line's place, but where its line still says
    /// something: that it's running, went wrong, or made a page.
    #[test]
    fn files_take_the_place_of_the_call_that_showed_them() {
        use serde_json::json;
        let call = |id: &str, extra: serde_json::Value| {
            let mut it = json!({ "at": 5, "kind": "tool", "text": "Bash · `codealong present a.png`", "cursor": 120, "n": 1, "id": id, "sent": { "files": ["/w/a.png"], "caption": "The view" } });
            it.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            serde_json::from_value::<api::Item>(it).unwrap()
        };
        let result = |id: &str, failed: bool| serde_json::from_value::<api::Item>(json!({ "at": 6, "kind": "result", "text": "", "cursor": 130, "n": 0, "id": id, "output": "Shown.", "failed": failed })).unwrap();
        let presents = |items: Vec<api::Item>| {
            let st = Thread { items, ..Default::default() };
            st.shown(&|_: &str| None).iter().find(|i| i.kind == ItemKind::Tool).unwrap().presents
        };
        assert!(presents(vec![call("t1", json!({})), result("t1", false)]));
        assert!(!presents(vec![call("t1", json!({}))]), "still running");
        assert!(!presents(vec![call("t1", json!({})), result("t1", true)]), "it failed");
        assert!(!presents(vec![call("t1", json!({ "link": { "url": "https://x.dev", "title": "A page" } })), result("t1", false)]));
        assert!(!presents(vec![call("t1", json!({ "sent": null })), result("t1", false)]));
    }

    /// A file is asked for by its place, which every Mac reads; what's in a folder, or a picture a
    /// reply shows, by its path.
    #[test]
    fn files_are_asked_for_by_place_or_by_path() {
        let of = |path: &str| SentFile { cursor: 40, n: 1, index: 2, ..SentFile::of(path) };
        let plain = of("/w/tour.mp4").request("k");
        assert_eq!((plain.file, plain.path.as_str(), plain.entry.as_str(), plain.asked), (2, "", "", false));
        let inside = SentFile { entry: "light/a.png".into(), asked: true, ..of("/w/renders/") }.request("k");
        assert_eq!((inside.file, inside.path.as_str(), inside.entry.as_str(), inside.asked), (u32::MAX, "/w/renders/", "light/a.png", true));
        let shown = SentFile { shown: true, ..of("/w/a.png") }.request("k");
        assert_eq!((shown.file, shown.path.as_str()), (u32::MAX, "/w/a.png"));
        let folder = of("/Users/me/w/renders/");
        assert_eq!((folder.kind, folder.name.as_str(), folder.folder.as_str()), (FileKind::Folder, "renders", "~/w"));
    }

    #[test]
    fn files_an_agent_sent_are_named_with_their_folder() {
        let named = |path: &str| {
            let f = SentFile::of(path);
            (f.name, f.folder)
        };
        assert_eq!(named("/Users/me/app/shots/before.png"), ("before.png".to_string(), "~/app/shots".to_string()));
        assert_eq!(named("/Users/me/notes.md"), ("notes.md".to_string(), "~".to_string()));
        assert_eq!(named("/tmp/out.txt"), ("out.txt".to_string(), "/tmp".to_string()));
    }

    /// Each is asked for by its call's place and its own among the call's files, and shows as what
    /// its name says it is.
    #[test]
    fn files_an_agent_sent_say_where_they_are_asked_for() {
        let call = api::Item { cursor: 120, n: 1, sent: Some(api::SentFiles { files: vec!["/tmp/After.PNG".into(), "/tmp/teaser.mov".into(), "/tmp/notes.md".into()], caption: None }), ..item("tool", 120, None, None) };
        let files = SentFile::of_call(&call);
        assert_eq!(files.iter().map(|f| (f.cursor, f.n, f.index)).collect::<Vec<_>>(), [(120, 1, 0), (120, 1, 1), (120, 1, 2)]);
        assert_eq!(files.iter().map(|f| f.kind).collect::<Vec<_>>(), [FileKind::Picture, FileKind::Film, FileKind::Other]);
        assert_eq!(["review.HTML", "index.htm", "notes.html.txt"].map(FileKind::of), [FileKind::Html, FileKind::Html, FileKind::Other]);
        assert_eq!(["voice.m4a", ".png", "png", "logo.svg", ""].map(FileKind::of), [FileKind::Recording, FileKind::Other, FileKind::Other, FileKind::Other, FileKind::Other]);
        assert!(SentFile::of_call(&item("tool", 2, None, None)).is_empty());
        // An agent reply with local file links populates `files` with each path preserved.
        let reply = api::Item { cursor: 240, n: 0, sent: Some(api::SentFiles { files: vec!["/Users/me/Library/Application Support/Codealong/files/demo/brief.pdf".into()], caption: None }), ..item("agent", 240, None, None) };
        let linked = SentFile::of_call(&reply);
        assert_eq!(linked.len(), 1);
        assert_eq!((linked[0].cursor, linked[0].n, linked[0].index, linked[0].name.as_str(), linked[0].path.as_str()), (240, 0, 0, "brief.pdf", "/Users/me/Library/Application Support/Codealong/files/demo/brief.pdf"));
        assert!(!linked[0].shown);
        // The pictures it shows come after the files it links, each once, to be asked for by path.
        let shows = api::Item { text: "![Before](/tmp/before.png) [brief](/Users/me/brief.pdf) ![Before again](/tmp/before.png) ![After](</tmp/after shot.png>)".into(), ..reply };
        let mut files = SentFile::of_call(&shows);
        SentFile::shown_in(&shows, &mut files);
        let said: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.index, f.shown, f.kind)).collect();
        assert_eq!(said, [
            ("/Users/me/Library/Application Support/Codealong/files/demo/brief.pdf", 0, false, FileKind::Other),
            ("/tmp/before.png", 1, true, FileKind::Picture),
            ("/tmp/after shot.png", 2, true, FileKind::Picture),
        ]);
        assert!(files.iter().all(|f| (f.cursor, f.n) == (240, 0)));
    }

    /// A page that overlaps what's read has the Mac's later read of it: a message the session took
    /// back since says so.
    #[test]
    fn a_message_taken_back_since_it_was_read_says_so() {
        let mut t = Thread::default();
        t.take(api::Page { items: vec![item("peer", 10, None, None), item("agent", 20, None, None)], before: None, after: 30 }, false);
        assert!(!t.shown(&|_| None)[0].withdrawn);
        let mut taken = item("peer", 10, None, None);
        taken.withdrawn = true;
        t.take(api::Page { items: vec![taken, item("agent", 20, None, None), item("you", 30, None, None)], before: None, after: 40 }, false);
        let shown = t.shown(&|_| None);
        assert_eq!(shown.iter().map(|i| (i.id.as_str(), i.withdrawn)).collect::<Vec<_>>(), [("10:0", true), ("20:0", false), ("30:0", false)]);
        // A read that answers late, from before, takes nothing back, and an item already here
        // stays as it was otherwise.
        let mut late = item("agent", 20, None, None);
        late.text = "agent 20, as read before".into();
        t.take(api::Page { items: vec![item("peer", 10, None, None), late], before: None, after: 40 }, false);
        let shown = t.shown(&|_| None);
        assert_eq!((shown[0].withdrawn, shown[1].text.as_str()), (true, "agent 20"));
    }

    #[test]
    fn edit_from_here_goes_back_to_your_prompts_after_the_agents_words() {
        let mut t = Thread::default();
        let mut ran = item("you", 30, None, None);
        ran.input = Some("ls".into());
        let mut taken = item("you", 50, None, None);
        taken.withdrawn = true;
        t.take(api::Page { items: vec![item("you", 10, None, None), item("agent", 20, None, None), ran, item("you", 40, None, None), taken], before: None, after: 60 }, false);
        // The first comes before anything of the agent's, one is a command you ran, and the last
        // was taken back.
        let editable: Vec<String> = t.shown(&|_| None).into_iter().filter(|i| i.editable).map(|i| i.id).collect();
        assert_eq!(editable, ["40:0"]);
        // A page that doesn't begin at the session's start may have the agent's words above it.
        let mut later = Thread::default();
        later.take(api::Page { items: vec![item("you", 10, None, None)], before: Some(5), after: 20 }, false);
        assert!(later.shown(&|_| None)[0].editable);
        // A copy's conversation read on back into the session it was copied from: what you said
        // there has its place in that session's record, so only the copy's own prompts go back.
        const EARLIER: u64 = 1 << 44;
        let back = |kind: &str, at: u64| api::Item { earlier: true, ..item(kind, EARLIER + at, None, None) };
        let mut copy = Thread::default();
        copy.take(api::Page { items: vec![item("note", 10, None, None), item("agent", 20, None, None), item("you", 30, None, None)], before: Some(EARLIER + 50), after: 40 }, false);
        copy.take(api::Page { items: vec![back("you", 10), back("agent", 20), back("you", 30)], before: None, after: 0 }, true);
        let editable: Vec<String> = copy.shown(&|_| None).into_iter().filter(|i| i.editable).map(|i| i.id).collect();
        assert_eq!(editable, ["30:0"]);
    }

    #[test]
    fn results_fold_into_their_calls_whichever_page_they_came_in() {
        let mut t = Thread::default();
        // The newest page has a result whose call is further back.
        t.take(api::Page { items: vec![item("result", 30, Some("c1"), Some("ok")), item("agent", 40, None, None)], before: Some(20), after: 50 }, false);
        assert_eq!(t.shown(&|_| None).iter().map(|i| i.kind).collect::<Vec<_>>(), [ItemKind::Agent]);
        // The page before brings the call, which then shows with its output.
        t.take(api::Page { items: vec![item("you", 10, None, None), item("tool", 20, Some("c1"), None)], before: None, after: 30 }, true);
        let shown = t.shown(&|_| None);
        assert_eq!(shown.iter().map(|i| i.kind).collect::<Vec<_>>(), [ItemKind::You, ItemKind::Tool, ItemKind::Agent]);
        assert_eq!(shown[1].output.as_deref(), Some("ok"));
        assert!(t.before.is_none());
        // What came since goes after, and an item read twice shows once.
        t.take(api::Page { items: vec![item("agent", 40, None, None), item("you", 60, None, None)], before: Some(40), after: 70 }, false);
        assert_eq!(t.shown(&|_| None).len(), 4);
        assert_eq!(t.after, 70);
    }

    /// An output its Mac cut for the page says where the whole is: the result's place where the
    /// result has it, the item's own where it does, and none where nothing was cut.
    #[test]
    fn a_cut_output_says_where_its_whole_is() {
        let cut = |i: api::Item| api::Item { output_clipped: true, ..i };
        let mut ran = item("you", 50, Some("r1"), None);
        ran.input = Some("cat big.log".into());
        let mut t = Thread::default();
        t.take(
            api::Page {
                items: vec![
                    item("tool", 10, Some("c1"), None),
                    api::Item { n: 2, ..cut(item("result", 20, Some("c1"), Some("head\n…\ntail"))) },
                    cut(item("tool", 30, Some("c2"), Some("its own"))),
                    item("tool", 40, Some("c3"), None),
                    item("result", 41, Some("c3"), Some("whole")),
                    ran,
                    cut(item("result", 60, Some("r1"), Some("…\nlast lines"))),
                ],
                before: None,
                after: 70,
            },
            false,
        );
        let shown = t.shown(&|_| None);
        let clipped: Vec<_> = shown.iter().map(|i| (i.id.as_str(), i.clipped.as_ref().map(|c| (c.cursor, c.n)))).collect();
        assert_eq!(clipped, [("10:0", Some((20, 2))), ("30:0", Some((30, 0))), ("40:0", None), ("50:0", Some((60, 0)))]);
        assert_eq!(shown[0].output.as_deref(), Some("head\n…\ntail"));
        // A Mac that says it cut an output it didn't send names nothing to read.
        let mut odd = Thread::default();
        odd.take(api::Page { items: vec![cut(item("tool", 10, Some("c1"), None))], before: None, after: 20 }, false);
        assert_eq!(odd.shown(&|_| None)[0].clipped, None);
    }

    /// The whole of an output comes in pieces of lines, each without the line break its last line
    /// ends on (a Windows log's too), with the whole beside them for Copy; a line too long for one
    /// in pieces of its own, cut where no link runs across; and says how big it is or that it's
    /// still cut.
    #[test]
    fn a_whole_output_comes_in_pieces_of_lines() {
        let lines: String = (0..450).map(|i| format!("line {i}\n")).collect();
        let full = FullOutput::of(api::ToolOutput { output: lines.clone(), clipped: false });
        assert_eq!(full.output, lines);
        assert_eq!(full.pieces.iter().map(|p| p.lines().count()).collect::<Vec<_>>(), [200, 200, 50]);
        assert_eq!(full.pieces.join("\n") + "\n", lines);
        let crlf: String = (0..201).map(|i| format!("row {i}\r\n")).collect();
        let pieces = output_pieces(&crlf);
        assert_eq!((pieces.len(), pieces[0].ends_with("row 198\nrow 199"), pieces[1].as_str()), (2, true, "row 200"));
        assert!(!pieces[0].contains('\r'));
        // A blank line at the end stays.
        assert_eq!(output_pieces("a\n\n"), ["a\n"]);
        // A long line with nowhere better to cut is cut where it must; what's left of it goes on
        // with what follows.
        let long = "x".repeat(PIECE_CHARS * 2 + 10);
        let pieces = output_pieces(&format!("a\n{long}\nb"));
        assert_eq!(pieces.iter().map(|p| p.chars().count()).collect::<Vec<_>>(), [1, PIECE_CHARS, PIECE_CHARS, 12]);
        // A line as long as a piece holds, then its line break: the next line starts the next
        // piece, with no blank line before it.
        let full_line = "z".repeat(PIECE_CHARS);
        for ending in ["\n", "\r\n"] {
            let pieces = output_pieces(&format!("{full_line}{ending}next"));
            assert_eq!((pieces.len(), pieces[1].as_str()), (2, "next"));
            let pieces = output_pieces(&format!("{full_line}z{ending}next"));
            assert_eq!(pieces[1], "z\nnext");
        }
        // One line of JSON with a link across where it would be cut: cut after the quote before
        // the link, which is whole in the next piece.
        let url = "https://example.com/complete/path";
        let json = format!("{{\"a\":\"{}\",\"u\":\"{url}\",\"b\":\"{}\"}}", "p".repeat(PIECE_CHARS - 20), "q".repeat(100));
        let pieces = output_pieces(&json);
        assert_eq!(pieces.concat(), json);
        assert!(pieces[1].starts_with(url), "{:?}", pieces.iter().map(|p| p.len()).collect::<Vec<_>>());
        // However far back the last place to cut is.
        let long_url = format!("https://example.com/{}", "v".repeat(4_000));
        let pieces = output_pieces(&format!("{} {long_url} tail", "w".repeat(13_000)));
        assert_eq!(pieces.len(), 2);
        assert!(pieces[1].starts_with(&long_url));
        // A link longer than a piece, with nothing in it to cut after, isn't cut: it's a piece
        // of its own, from where it starts, so it opens whole.
        let huge_url = format!("https://example.com/?q={}", "%41".repeat(5_670));
        let pieces = output_pieces(&format!("abc{huge_url}\nnext"));
        assert_eq!(pieces, ["abc".to_string(), huge_url.clone(), "next".to_string()]);
        let pieces = output_pieces(&format!("{huge_url}{}", "\"tail".repeat(10)));
        assert_eq!(pieces[0], huge_url);
        assert!(md::output_link_across("see https://a.example/x and", 15) == Some((4, 23)));
        assert_eq!(md::output_link_across("https://a.example/x and", 22), None);
        // Lines that together would be over the characters a piece holds go on in the next.
        let wide = format!("{}\n", "y".repeat(PIECE_CHARS / 2 - 1));
        assert_eq!(output_pieces(&wide.repeat(3)).len(), 2);
        assert!(output_pieces("").is_empty());
        assert_eq!(output_pieces("é ünïcode"), ["é ünïcode"]);

        let note = |output: &str, clipped: bool| FullOutput::of(api::ToolOutput { output: output.into(), clipped }).note;
        assert_eq!(note("ok", false), "The whole output · 2 characters");
        assert_eq!(note(&"z".repeat(10_240), false), "The whole output · 10 KB");
        assert_eq!(note(&"z".repeat(12_800), false), "The whole output · 12.5 KB");
        assert_eq!(note(&"z".repeat(300_000), false), "The whole output · 293 KB");
        assert_eq!(note("…", true), "Showing its start and end: the whole is over 1 MB.");
    }

    /// A whole read once is kept for the next time, for that record only; one asked for while
    /// it's read waits for what comes of that read, a failure too, which an ask after it tries
    /// again; only the last few stay; and no read is left listed once they've all ended.
    #[test]
    fn a_whole_is_read_once_and_kept_for_its_record() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::mpsc;
        let of = |cursor: u64| ("mac/claude:me:s".to_string(), "0.47.0".to_string(), Clipped { cursor, n: 0, record: None });
        let full = |s: &str| FullOutput::of(api::ToolOutput { output: s.into(), clipped: false });
        // Two asks while one read goes: the second waits for what it comes to.
        let both = |answer: Result<&'static str, &'static str>| {
            let wholes = Arc::new(Wholes::default());
            let reads = Arc::new(AtomicUsize::new(0));
            let (started, has_started) = mpsc::channel();
            let (go, goes) = mpsc::channel::<()>();
            let first = {
                let (wholes, reads) = (wholes.clone(), reads.clone());
                std::thread::spawn(move || {
                    wholes.get(of(10), || {
                        reads.fetch_add(1, Ordering::SeqCst);
                        started.send(()).unwrap();
                        goes.recv().unwrap();
                        answer.map(full).map_err(|e| CoreError::Failed(e.into()))
                    })
                })
            };
            has_started.recv().unwrap();
            let going = wholes.reading.lock().unwrap().get(&of(10)).cloned().unwrap();
            let second = {
                let (wholes, reads) = (wholes.clone(), reads.clone());
                std::thread::spawn(move || {
                    wholes.get(of(10), || {
                        reads.fetch_add(1, Ordering::SeqCst);
                        Ok(full("again"))
                    })
                })
            };
            // The second waits at the read once it holds it too.
            while Arc::strong_count(&going) < 4 {
                std::thread::sleep(Duration::from_millis(1));
            }
            go.send(()).unwrap();
            let said = |r: Result<FullOutput, CoreError>| r.map(|f| f.output).map_err(|e| e.to_string());
            let (first, second) = (said(first.join().unwrap()), said(second.join().unwrap()));
            assert!(wholes.reading.lock().unwrap().is_empty());
            (first, second, reads.load(Ordering::SeqCst), wholes)
        };
        let (first, second, reads, wholes) = both(Ok("whole"));
        assert_eq!((first.as_deref(), second.as_deref(), reads), (Ok("whole"), Ok("whole"), 1));
        let (first, second, reads, failed) = both(Err("Offline."));
        assert_eq!((first, second, reads), (Err("Offline.".to_string()), Err("Offline.".to_string()), 1));
        assert_eq!(failed.get(of(10), || Ok(full("read again"))).unwrap().output, "read again");

        // The same place in the record the session showed before its own is another output.
        let before = (of(10).0, of(10).1, Clipped { record: Some("claude:me:old".into()), ..of(10).2 });
        assert_eq!(wholes.get(before, || Ok(full("the old record's"))).unwrap().output, "the old record's");
        assert_eq!(wholes.get(of(10), || Ok(full("not read"))).unwrap().output, "whole");
        // What's kept is each read once, however often it's asked for.
        let kept = |wholes: &Wholes| wholes.kept.lock().unwrap().iter().map(|(o, _)| (o.2.cursor, o.2.record.clone())).collect::<Vec<_>>();
        assert_eq!(kept(&wholes), [(10, None), (10, Some("claude:me:old".to_string()))]);
        for cursor in 20..20 + Wholes::KEEP as u64 {
            wholes.get(of(cursor), || Ok(full("later"))).unwrap();
        }
        assert_eq!(wholes.get(of(10), || Ok(full("gone, read again"))).unwrap().output, "gone, read again");

        // Many asks at once, of a few the same: none is left listed after.
        let wholes = Arc::new(Wholes::default());
        let asks: Vec<_> = (0..8)
            .map(|_| {
                let wholes = wholes.clone();
                std::thread::spawn(move || {
                    for cursor in 100..400 {
                        wholes.get(of(cursor), || Ok(full("x"))).unwrap();
                    }
                })
            })
            .collect();
        for ask in asks {
            ask.join().unwrap();
        }
        assert!(wholes.reading.lock().unwrap().is_empty());
    }

    #[test]
    fn questions_show_what_was_picked_and_answers_go_as_a_session_takes_them() {
        let q = api::Question {
            question: "Which?".into(),
            header: Some("Pick".into()),
            options: vec![api::Choice { label: "Red".into(), description: None, recommended: false, preview: None }, api::Choice { label: "Blue".into(), description: Some("Calm".into()), recommended: false, preview: None }],
            multi_select: true,
            form: None,
        };
        let mut call = item("tool", 20, Some("q1"), None);
        call.questions = vec![q.clone()];
        let mut result = item("result", 30, Some("q1"), Some("ok"));
        // An older Claude Code joins several picks with commas; words of your own go beside them.
        result.answers = [("Which?".to_string(), vec!["Red, Blue, green-ish".to_string()])].into();
        result.link = Some(api::Link { url: "https://claude.ai/artifact/x".into(), title: "Dashboard".into(), note: None });
        let mut t = Thread::default();
        t.take(api::Page { items: vec![call, result], before: None, after: 40 }, false);
        let shown = t.shown(&|_| None);
        let asked = &shown[0].questions[0];
        assert_eq!((asked.answered, asked.picked.clone(), asked.own.clone()), (true, vec!["Red".to_string(), "Blue".into()], vec!["green-ish".to_string()]));
        assert_eq!(shown[0].link.as_ref().map(|l| l.title.as_str()), Some("Dashboard"));
        // What you answered, as you said it, where you gave it, after the call: by the question's
        // header, the answer as recorded.
        assert_eq!(shown.iter().map(|i| i.kind).collect::<Vec<_>>(), [ItemKind::Tool, ItemKind::Answers]);
        assert_eq!(shown[1].answers, [AnswerLine { question: "Which?".into(), header: Some("Pick".into()), answer: "Red, Blue, green-ish".into() }]);
        // With the call further back, by the question's words; read in above, by its header,
        // and only once.
        let mut t = Thread::default();
        t.take(api::Page { items: vec![item("result", 30, Some("q1"), None)].into_iter().map(|mut r| { r.answers = [("Which?".to_string(), vec!["Red".to_string()])].into(); r }).collect(), before: Some(20), after: 40 }, false);
        let lines = |t: &Thread| t.shown(&|_| None).iter().filter(|i| i.kind == ItemKind::Answers).map(|i| i.answers.clone()).collect::<Vec<_>>();
        assert_eq!(lines(&t), [vec![AnswerLine { question: "Which?".into(), header: None, answer: "Red".into() }]]);
        t.take(api::Page { items: vec![{ let mut c = item("tool", 20, Some("q1"), None); c.questions = vec![q.clone()]; c }], before: None, after: 30 }, true);
        assert_eq!(lines(&t), [vec![AnswerLine { question: "Which?".into(), header: Some("Pick".into()), answer: "Red".into() }]]);
        // Still waiting, nothing is answered.
        assert!(!question_of(&q, None).answered);

        let answers = |a: &[(&str, bool, &[&str])]| answers_json(&a.iter().map(|(q, m, p)| QuestionAnswer { question: q.to_string(), multi_select: *m, picks: p.iter().map(|s| s.to_string()).collect() }).collect::<Vec<_>>());
        assert_eq!(answers(&[("Which?", true, &["Red", "Blue"]), ("Why?", false, &["Because", "ignored"]), ("Skipped", false, &[" "])]), Some(serde_json::json!({ "Which?": ["Red", "Blue"], "Why?": "Because" })));
        assert_eq!(answers(&[("Which?", false, &[])]), None);
    }

    /// What a choice says keeps its marks and links, as a line of Markdown; what it would look like
    /// goes as written, a mockup's lines whole and a draft's wrapping.
    #[test]
    fn a_choice_says_what_it_is_and_shows_its_preview() {
        let choice = |description: &str, preview: Option<&str>| api::Choice { label: "Grid".into(), description: Some(description.into()), recommended: false, preview: preview.map(String::from) };
        let mock = "  ┌──┬──┐\n  │a │b │\n  └──┴──┘";
        let draft = format!("Hi all,\n\n{}", "We moved the settings page. ".repeat(10));
        let q = api::Question {
            question: "Which layout?".into(),
            header: None,
            options: vec![choice("Two **columns**, see [the mock](https://example.com/mock)", Some(mock)), choice("  ", Some(&draft)), choice("One `column`", Some(" \n ")), choice("None", None)],
            multi_select: false,
            form: None,
        };
        let shown = question_of(&q, None);
        assert_eq!(shown.options.iter().map(|o| o.description.as_deref()).collect::<Vec<_>>(), [Some("Two **columns**, see [the mock](https://example.com/mock)"), None, Some("One `column`"), Some("None")]);
        let previews: Vec<_> = shown.options.iter().map(|o| o.preview.as_ref().map(|p| (p.text.as_str(), p.wraps))).collect();
        assert_eq!(previews, [Some((mock, false)), Some((draft.as_str(), true)), None, None]);
        // A Mac from before choices had previews sends none.
        let older: api::Choice = serde_json::from_value(serde_json::json!({ "label": "Grid", "description": null })).unwrap();
        assert_eq!(ChoicePreview::of(&older), None);
    }

    /// A tool asking to run code leads with what it's for, the code as written, only where nothing
    /// else in the request would go unsaid (SessionApproval.tsx `codeRequest`).
    #[test]
    fn a_hosted_call_to_run_code_says_what_for_and_shows_the_code() {
        let label = "cua_repl: js";
        let code = "const app = await cua.getApp('Atlas')\n  await app.getState()";
        let title = "Finding the export menu in Atlas";
        let with = |arguments: serde_json::Value| serde_json::json!({ "server": "cua_repl", "tool": "js", "arguments": arguments });
        let plain = with(serde_json::json!({ "code": code, "title": format!(" {title} ") }));
        let asked = |input: &str, hosted: bool, change: fn(&mut api::Pending)| {
            let mut p: api::Pending = serde_json::from_value(serde_json::json!({ "id": "c", "label": label, "input": input, "cannot": null, "always": true })).unwrap();
            change(&mut p);
            pending_of(p, hosted, true, "Studio", &|_| None)
        };
        let pretty = serde_json::to_string_pretty(&plain).unwrap();
        let card = asked(&pretty, true, |_| {});
        assert_eq!(card.code, Some(CodeAsk { title: title.into(), tool: label.into(), code: code.into() }));
        // The whole request is still there to read, and answering goes by the call's id alone.
        assert_eq!((card.input.as_deref(), card.id.as_str()), (Some(pretty.as_str()), "c"));
        let timed = with(serde_json::json!({ "code": code, "title": title, "timeout_ms": 12000 })).to_string();
        assert_eq!(asked(&timed, true, |p| p.cannot = Some("Answer there.".into())).code.unwrap().tool, "cua_repl: js · 12000 ms timeout");
        let whole = timed.replace("12000", "12000.0");
        assert_eq!(asked(&whole, true, |_| {}).code.unwrap().tool, "cua_repl: js · 12000 ms timeout");
        // One its harness runs in a terminal, a message or a plan is shown as it was.
        assert_eq!(asked(&pretty, false, |_| {}).code, None);
        assert_eq!(asked(&pretty, true, |p| p.message = true).code, None);
        assert_eq!(asked(&pretty, true, |p| p.plan = true).code, None);
        let mut other_tool = plain.clone();
        other_tool["tool"] = "other".into();
        let mut more = plain.clone();
        more["extra"] = true.into();
        for input in [
            "{unfinished".to_string(),
            other_tool.to_string(),
            more.to_string(),
            with(serde_json::json!({ "code": code, "title": title, "target": "alternate" })).to_string(),
            with(serde_json::json!({ "title": title })).to_string(),
            with(serde_json::json!({ "code": code, "title": " " })).to_string(),
            with(serde_json::json!({ "code": code, "title": title, "timeout_ms": "unknown" })).to_string(),
            with(serde_json::json!({ "code": code, "title": title, "timeout_ms": 1.5 })).to_string(),
            with(serde_json::json!({ "code": code, "title": title, "timeout_ms": 9_007_199_254_740_992_i64 })).to_string(),
        ] {
            assert_eq!(asked(&input, true, |_| {}).code, None, "{input}");
        }
    }

    #[test]
    fn the_conversation_leaves_out_the_line_of_the_call_the_card_shows() {
        let ask = |question: &str, labels: &[&str], header: Option<&str>, multi: bool| api::Question {
            question: question.into(),
            header: header.map(String::from),
            options: labels.iter().map(|l| api::Choice { label: l.to_string(), description: None, recommended: false, preview: None }).collect(),
            multi_select: multi,
            form: None,
        };
        let card = |qs: &[api::Question]| Pending {
            id: "call-1".into(),
            label: "AskUserQuestion".into(),
            input: None,
            cannot: None,
            always: false,
            always_rule: None,
            no_once: false,
            accept_all: false,
            keeps_answers: false,
            plan: false,
            message: false,
            questions: qs.iter().map(|q| question_of(q, None)).collect(),
            exiting: false,
            dialog: false,
            form: false,
            says: None,
            move_to: None,
            wake: None,
            crossing: None,
            code: None,
            link: None,
            schedule: None,
            held: vec![],
            held_answers: false,
            instance: None,
        };
        let line = |qs: &[api::Question], result: Option<api::Item>| {
            let mut call = item("tool", 20, Some("call-2"), None);
            call.questions = qs.to_vec();
            let mut t = Thread::default();
            t.take(api::Page { items: [Some(call), result].into_iter().flatten().collect(), before: None, after: 40 }, false);
            t.shown(&|_| None).into_iter().find(|i| i.kind == ItemKind::Tool).unwrap()
        };
        let which = ask("Which color?", &["Red", "Blue"], Some("Color"), false);
        // The same questions and choices, though the call's id isn't the card's, and its record
        // says no header nor whether it takes several, as a background job's doesn't.
        assert!(card_shows(line(std::slice::from_ref(&which), None), card(&[ask(" Which color? ", &["Red ", "Blue"], None, true)])));
        // Other choices, or other questions, are another call's: its line stays.
        assert!(!card_shows(line(std::slice::from_ref(&which), None), card(&[ask("Which color?", &["Red", "Green"], Some("Color"), false)])));
        assert!(!card_shows(line(std::slice::from_ref(&which), None), card(&[which.clone(), ask("Why?", &["Because"], None, false)])));
        // Answered, it's a line like any other.
        let mut answered = item("result", 30, Some("call-2"), Some("ok"));
        answered.answers = [("Which color?".to_string(), vec!["Red".to_string()])].into();
        assert!(!card_shows(line(std::slice::from_ref(&which), Some(answered)), card(std::slice::from_ref(&which))));
        // Questions answered at its Mac are on the card to read, so their line goes too.
        let cannot = Pending { cannot: Some("Answer them in its terminal.".into()), ..card(std::slice::from_ref(&which)) };
        assert!(card_shows(line(std::slice::from_ref(&which), None), cannot));
        // Nor is a call that asks questions the card's call to allow, whatever its label.
        assert!(!card_shows(line(std::slice::from_ref(&which), None), card(&[])));
    }

    #[test]
    fn the_conversation_leaves_out_the_line_of_the_call_to_allow_the_card_shows() {
        let card = |label: &str, input: Option<&str>| Pending {
            id: "call-1".into(),
            label: label.into(),
            input: input.map(String::from),
            cannot: None,
            always: true,
            always_rule: None,
            no_once: false,
            accept_all: false,
            keeps_answers: false,
            plan: false,
            message: false,
            questions: vec![],
            exiting: false,
            dialog: false,
            form: false,
            says: None,
            move_to: None,
            wake: None,
            crossing: None,
            code: None,
            link: None,
            schedule: None,
            held: vec![],
            held_answers: false,
            instance: None,
        };
        let line = |label: &str, input: Option<&str>, result: Option<api::Item>| {
            let mut call = item("tool", 20, Some("call-2"), None);
            call.text = label.into();
            call.input = input.map(String::from);
            let mut t = Thread::default();
            t.take(api::Page { items: [Some(call), result].into_iter().flatten().collect(), before: None, after: 40 }, false);
            t.shown(&|_| None).into_iter().find(|i| i.kind == ItemKind::Tool).unwrap()
        };
        // Its label and input alike, whatever spaces end them, though the ids differ.
        assert!(card_shows(line("Bash · `npm test`", Some("npm test"), None), card(" Bash · `npm test` ", Some("npm test\n"))));
        assert!(card_shows(line("Fetch", None, None), card("Fetch", Some(""))));
        // Another command, or another call of the same MCP tool, whose label is its name alone,
        // waiting at the same time: the card shows the one asked first, and the latest keeps its line.
        assert!(!card_shows(line("Bash · `npm run build`", Some("npm run build"), None), card("Bash · `npm test`", Some("npm test"))));
        assert!(!card_shows(line("mcp__linear__create_issue", Some("{\"title\":\"Second\"}"), None), card("mcp__linear__create_issue", Some("{\"title\":\"First\"}"))));
        // Ran, it's a line like any other, though its result carries no output (Codex's carry only
        // the call's id).
        assert!(!card_shows(line("Bash · `npm test`", Some("npm test"), Some(item("result", 30, Some("call-2"), Some("ok")))), card("Bash · `npm test`", Some("npm test"))));
        assert!(!card_shows(line("Bash · `npm test`", Some("npm test"), Some(item("result", 30, Some("call-2"), None))), card("Bash · `npm test`", Some("npm test"))));
        // The same tool worded or cut otherwise, for the same input, is the same call (the Mac's
        // since 2026-11-24): a permission prompt's `run_command` for the record's `Run command`, a
        // shell by any of its names.
        assert!(card_shows(line("Bash · `npm test`", Some("npm test"), None), card("Bash", Some("npm test"))));
        assert!(card_shows(line("Run command · `cargo test`", Some("cargo test"), None), card("run_command · `cargo test`", Some("cargo test"))));
        assert!(card_shows(line("Shell · `ls`", Some("ls"), None), card("Bash · `ls`", Some(" ls "))));
        // Another tool on the same MCP server, or another tool for the same input, is another call's.
        assert!(!card_shows(line("linear · delete_issue", Some("{}"), None), card("linear · create_issue", Some("{}"))));
        assert!(!card_shows(line("Read · `src/a.ts`", Some("src/a.ts"), None), card("Edit · `src/a.ts`", Some("src/a.ts"))));
        // With no input, the whole label.
        assert!(!card_shows(line("Fetch · `a`", None, None), card("Fetch · `b`", None)));
        // The same call's id on both, though they're worded and given otherwise (ACP's `rawInput`
        // as JSON beside the record's command).
        let mut by_id = line("Run command · `cargo test`", Some("cargo test"), None);
        by_id.call = Some("call-1".into());
        assert!(card_shows(by_id.clone(), card("run_command", Some("{\"CommandLine\":\"cargo test\"}"))));
        // A line whose call asks questions is never the card's call to allow, id or not.
        by_id.questions = vec![question_of(&api::Question { question: "Which?".into(), header: None, options: vec![], multi_select: false, form: None }, None)];
        assert!(!card_shows(by_id, card("run_command", Some("cargo test"))));
    }

    /// Next goes round to each question without an answer; a form's goes on through the fields
    /// after the one showing, then back only to one it can't go without, and else Answer shows,
    /// so fields left blank on purpose never keep it from going.
    #[test]
    fn next_goes_round_the_questions_and_a_form_lets_its_optional_fields_be() {
        let q = |required: bool| Question { question: String::new(), header: None, options: vec![], multi_select: false, answered: false, picked: vec![], own: vec![], only_choices: false, required, hint: None, secret: false };
        let three = vec![q(true), q(false), q(false)];
        // Not a form: round to the first without an answer.
        assert_eq!(question_after(three.clone(), vec![false, true, false], 2, false), Some(0));
        assert_eq!(question_after(three.clone(), vec![true, false, false], 0, false), Some(1));
        assert_eq!(question_after(three.clone(), vec![true, false, false], 1, false), Some(2));
        assert_eq!(question_after(three.clone(), vec![true, false, false], 2, false), Some(1));
        // A form: on through the blank ones after this one, and then Answer, the required one answered.
        assert_eq!(question_after(three.clone(), vec![true, false, false], 0, true), Some(1));
        assert_eq!(question_after(three.clone(), vec![true, false, false], 1, true), Some(2));
        assert_eq!(question_after(three.clone(), vec![true, false, false], 2, true), None);
        // Back to the one it needs, where that has no answer.
        assert_eq!(question_after(three.clone(), vec![false, true, false], 2, true), Some(0));
        assert_eq!(question_after(three.clone(), vec![false, false, false], 1, true), Some(2));
        assert_eq!(question_after(vec![q(true)], vec![false], 0, true), None);
    }

    /// A bot's ask is gone through a question at a time: on to the next without an answer, round from
    /// the first past those that have one, and then Answer, whether or not the one showing has its.
    #[test]
    fn next_goes_round_a_bots_questions_until_only_the_one_showing_is_left() {
        assert_eq!(ask_question_after(vec![false, false, false], 0), Some(1));
        assert_eq!(ask_question_after(vec![true, true, false], 0), Some(2));
        assert_eq!(ask_question_after(vec![false, true, true], 2), Some(0));
        assert_eq!(ask_question_after(vec![true, false, true], 1), None);
        assert_eq!(ask_question_after(vec![true, true, true], 1), None);
        assert_eq!(ask_question_after(vec![false], 0), None);
        assert_eq!(ask_question_after(vec![], 0), None);
    }

    /// Return in the field for your own answer is told from words with a line break in them, which it
    /// would otherwise send, or go on from, as you pasted them.
    #[test]
    fn return_is_a_line_break_and_nothing_else() {
        let pressed = |before: &str, after: &str| return_pressed(before.into(), after.into());
        assert!(pressed("Ship", "Ship\n"));
        assert!(pressed("", "\n"));
        assert!(pressed("Ship it", "Ship\n it"));
        // Over what's selected, some of it or all.
        assert!(pressed("Ship it", "Ship\n"));
        assert!(pressed("Ship", "\n"));
        // Among lines pasted before.
        assert!(pressed("One\nTwo", "One\nTwo\n"));
        // Pasted over what was there, or after it.
        assert!(!pressed("Ship", "Wait\n"));
        assert!(!pressed("Ship", "Ship it\n"));
        assert!(!pressed("", "One\nTwo"));
        // Typed, taken out, or left as it was, with a line break there already.
        assert!(!pressed("One\nTwo", "One\nTwos"));
        assert!(!pressed("One\nTwo", "One\nwo"));
        assert!(!pressed("One\nTwo", "One\nTwo"));
        assert!(!pressed("Ship", "Ships"));
    }

    /// Questions a session Codealong runs asks are a form for what Decline does, whether or not
    /// they say what their fields take (Codex's asked without waiting don't), and the form's words
    /// show above them; a terminal's are as before.
    #[test]
    fn accept_all_is_offered_for_a_tool_call_alone() {
        let ask = |change: serde_json::Value| -> api::Pending {
            let mut p = serde_json::json!({ "id": "c", "label": "Bash \u{b7} `npm test`", "input": "npm test", "cannot": null });
            p.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            serde_json::from_value(p).unwrap()
        };
        assert!(accept_all_answers(&ask(serde_json::json!({}))) && accept_all_answers(&ask(serde_json::json!({ "always": true }))));
        for never in [
            serde_json::json!({ "cannot": "Answer it in its terminal." }),
            serde_json::json!({ "noOnce": true }),
            serde_json::json!({ "plan": true }),
            serde_json::json!({ "message": true }),
            serde_json::json!({ "schedule": { "id": "s-1", "name": "Nightly build", "when": "every day at 2:00", "cwd": "~", "commands": [{ "says": "Run", "command": "make nightly" }] } }),
            serde_json::json!({ "link": "https://example.com" }),
            serde_json::json!({ "label": "AskUserQuestion \u{b7} Which region?" }),
            serde_json::json!({ "label": "ask_question" }),
            // An MCP server's confirmation: a form with nothing to fill in.
            serde_json::json!({ "label": "Asks you \u{b7} Delete the old index?" }),
            serde_json::json!({ "questions": [{ "question": "Which region?", "options": [], "multiSelect": false }] }),
        ] {
            assert!(!accept_all_answers(&ask(never.clone())), "{never}");
        }
    }

    #[test]
    fn a_schedules_commands_are_a_card_of_their_own_that_holds_no_turn() {
        use codealong_peer::model::SCHEDULE_ASKS;
        let label = format!("{SCHEDULE_ASKS}`make nightly` \u{b7} every day at 2:00, in ~");
        let commands = vec![api::ScheduleCommand { says: "Run".into(), command: "make nightly".into() }];
        let asks = api::ScheduleAsk { id: "s-1".into(), name: "Nightly build".into(), when: "every day at 2:00".into(), cwd: "~".into(), commands, ..Default::default() };
        // Whatever its command reads as: not a tool's code to run.
        let p = pending_of(api::Pending { id: "a-1".into(), label: label.clone(), input: Some("make nightly".into()), schedule: Some(asks), ..Default::default() }, true, true, "Studio", &|_| None);
        assert_eq!(p.schedule.map(|s| (s.head, s.commands.len())), Some(("Run on a schedule on Studio".into(), 1)));
        assert!(p.code.is_none() && !p.always && !p.held_answers && !p.accept_all);
        let s = Session { status: PeerStatus::Needs, excerpt: Some(label), hosted: true, live: true, ..Session::new(Harness::Claude, "claude", "s") };
        assert!(!turn_running(&s));
        assert_eq!(placeholder(&s, None, None, false), "Send to claude");
        assert_eq!(placeholder(&Session { excerpt: Some("Bash \u{b7} `make nightly`".into()), ..s }, None, None, false), "Send to claude: it takes this after its current turn");
    }

    #[test]
    fn a_place_offers_the_modes_a_session_goes_on_in_and_a_start_none() {
        let mode = |id: &str, label: &str| codealong_peer::model::SessionMode { kind: codealong_peer::model::ModeKind::Other, label: label.into(), detail: String::new(), id: id.into(), expected: false };
        let mut a = start_tests::account(&[api::Place::Terminal, api::Place::ClaudeApp], None);
        a.resumes = vec![api::Place::Terminal, api::Place::ClaudeApp];
        a.places[0].modes = Some(api::ResumeModes { offered: vec![mode("default", "Manual"), mode("plan", "Plan")], kept: vec!["plan".into()], otherwise: Some("default".into()) });
        let c = start_choices(api::StartOptions { accounts: vec![a], ..Default::default() });
        let of = |p: &StartPlace| p.modes.as_ref().map(|m| m.offered.iter().map(|m| m.id.clone()).collect::<Vec<_>>());
        assert_eq!(c.accounts[0].resumes.iter().map(of).collect::<Vec<_>>(), [Some(vec!["default".to_string(), "plan".into()]), None]);
        assert!(c.accounts[0].places.iter().all(|p| p.modes.is_none()));
    }

    #[test]
    fn a_paused_bots_session_says_what_that_means_on_its_mac() {
        let b = |current: bool, paused: bool| codealong_peer::model::SessionBot { id: "b-1".into(), slug: "kestrel".into(), name: "Kestrel".into(), n: 2, current, paused, ..Default::default() };
        assert_eq!(BotOf::on(&b(true, true), "0.70.0").paused.as_deref(), Some("Its schedules are paused: each run is skipped."));
        assert!(BotOf::on(&b(true, true), "0.71.0").paused.unwrap().starts_with("Paused: only what you write wakes it."));
        assert_eq!((BotOf::on(&b(true, false), "0.71.0").paused, BotOf::on(&b(false, true), "0.71.0").paused), (None, None));
    }

    #[test]
    fn accept_all_is_for_sessions_codealong_runs_on_macs_that_know_it() {
        use codealong_peer::model::SessionBot;
        let bot = |asks_first: bool| Some(SessionBot { id: "b-1".into(), slug: "kestrel".into(), name: "Kestrel".into(), current: true, n: 1, emoji: None, paused: false, asks_first, ..Default::default() });
        let of = |hosted: bool, bot: Option<SessionBot>, app: &str| takes_accept_all(&Session { hosted, bot, ..Session::new(Harness::Codex, "codex", "s") }, app);
        assert!(of(true, None, "0.63.0") && of(true, bot(false), "0.64.1"));
        assert!(!of(true, None, "0.62.0") && !of(false, None, "0.63.0"));
        // One set to ask before it changes anything always asks.
        assert!(!of(true, bot(true), "0.63.0"));
    }

    #[test]
    fn only_answers_its_record_keeps_show_as_theyre_given() {
        let question = |form: serde_json::Value| serde_json::json!({ "question": "Which region?", "options": [], "multiSelect": false, "form": form });
        let keeps = |change: serde_json::Value| {
            let mut p = serde_json::json!({ "id": "c", "label": "AskUserQuestion", "input": null, "cannot": null, "questions": [question(serde_json::Value::Null)] });
            p.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            pending_of(serde_json::from_value(p).unwrap(), true, true, "Studio", &|_| None).keeps_answers
        };
        // Claude Code's in a session Codealong runs come as a form whose fields ask nothing more.
        assert!(keeps(serde_json::json!({})) && keeps(serde_json::json!({ "questions": [question(serde_json::json!({}))] })));
        assert!(!keeps(serde_json::json!({ "questions": [question(serde_json::json!({ "secret": true }))] })));
        // An MCP server's form, one of whose fields can say nothing of itself.
        assert!(!keeps(serde_json::json!({ "noMessageAnswer": true })));
        // What Codex asked without waiting is answered by a prompt that quotes it, which is found as
        // those answers (sent.rs `says_picked`).
        assert!(keeps(serde_json::json!({ "id": "aside-7" })));
        assert!(!keeps(serde_json::json!({ "exiting": true })) && !keeps(serde_json::json!({ "dialog": true })) && !keeps(serde_json::json!({ "questions": [] })));
    }

    #[test]
    fn questions_a_hosted_session_asks_decline_as_a_form() {
        let asked = |form: Option<api::FormField>| api::Pending {
            id: "q".into(),
            label: "Asks you".into(),
            input: Some("Pick a region for the deploy.".into()),
            questions: vec![api::Question { question: "Where?".into(), header: None, options: vec![], multi_select: false, form }],
            ..Default::default()
        };
        let none: Named = &|_| None;
        let p = pending_of(asked(None), true, false, "Studio", none);
        assert!(p.form);
        assert_eq!(p.says.as_deref(), Some("Pick a region for the deploy."));
        let p = pending_of(asked(None), false, false, "Studio", none);
        assert!(!p.form && p.says.is_none());
        // A form's fields say so wherever the feed's word on hosting stands.
        assert!(pending_of(asked(Some(api::FormField::default())), false, false, "Studio", none).form);
        // A call to allow is never one.
        let call = api::Pending { questions: vec![], ..asked(None) };
        assert!(!pending_of(call, true, false, "Studio", none).form);
    }

    /// An agent's ask to move its session says where to and what that carries, as the Mac's
    /// approval box does, and warns where the account it'd go to skips the prompts this one asks.
    #[test]
    fn an_agents_ask_to_move_its_session_says_where_and_what_it_carries() {
        let ask = |native: bool, escalates: bool| api::Pending {
            id: "move-1".into(),
            label: "Move to work for Slack".into(),
            input: Some("Check the outage thread in Slack".into()),
            move_to: Some(api::MoveAsk { account: "work".into(), harness: "Codex".into(), mcp: Some("Slack".into()), escalates, native }),
            ..Default::default()
        };
        let none: Named = &|_| None;
        let says = |native, escalates| pending_of(ask(native, escalates), false, false, "Studio", none).move_to.unwrap().says;
        assert_eq!(says(true, false), "Carries the whole conversation over to work.");
        assert_eq!(says(false, false), "Hands off to work (Codex) with a brief and its whole transcript.");
        assert_eq!(says(true, true), "work skips permission prompts, where this session asks you. Carries the conversation over.");
        assert_eq!(says(false, true), "work skips permission prompts, where this session asks you. Hands off to Codex with a brief and its transcript.");
        let p = pending_of(ask(true, true), false, false, "Studio", none);
        assert!(p.move_to.as_ref().is_some_and(|m| m.escalates && m.account == "work"));
        assert_eq!(p.input.as_deref(), Some("Check the outage thread in Slack"));
        assert!(pending_of(api::Pending { move_to: None, ..ask(true, false) }, false, false, "Studio", none).move_to.is_none());
    }

    #[test]
    fn tools_are_named_as_the_mac_names_them_to_match_a_card() {
        assert_eq!(tool_name("run_command · `cargo test`"), "shell");
        assert_eq!(tool_name(" Run command · `cargo test` "), "shell");
        assert_eq!(tool_name("exec_command"), "shell");
        assert_eq!(tool_name("linear · create_issue"), "linear \u{b7} create issue");
        assert_eq!(tool_name("mcp__linear__create_issue"), "linear \u{b7} create issue");
        assert_eq!(tool_name("MCP__Linear__Create-Issue"), "linear \u{b7} create issue");
        assert_eq!(tool_name("Edit · `src/a.ts`"), "edit");
    }

    /// A form's fields say what each takes: only its choices, a hint, hidden typing, or that the
    /// form needs it, which holds Answer back by its header; and the form says what it's for.
    #[test]
    fn a_forms_fields_say_what_they_take_and_what_it_needs() {
        let field = |question: &str, header: Option<&str>, form: Option<api::FormField>| api::Question {
            question: question.into(),
            header: header.map(String::from),
            options: vec![],
            multi_select: false,
            form,
        };
        let region = question_of(&field("Where?", Some("Region"), Some(api::FormField { choices_only: true, required: true, ..Default::default() })), None);
        let token = question_of(&field("Your token", None, Some(api::FormField { required: true, secret: true, hint: Some("A key".into()), ..Default::default() })), None);
        let seats = question_of(&field("How many?", Some(""), Some(api::FormField { hint: Some("A whole number from 1 to 5".into()), ..Default::default() })), None);
        let plain = question_of(&field("Which?", None, None), None);
        assert_eq!((region.only_choices, region.required, region.secret), (true, true, false));
        assert_eq!((token.only_choices, token.secret, token.hint.as_deref()), (false, true, Some("A key")));
        assert_eq!((seats.required, seats.hint.as_deref()), (false, Some("A whole number from 1 to 5")));
        assert!(!plain.only_choices && !plain.required && !plain.secret && plain.hint.is_none());
        let all = vec![region, token, seats, plain];
        let answer = |q: &str, picks: &[&str]| QuestionAnswer { question: q.into(), multi_select: false, picks: picks.iter().map(|p| p.to_string()).collect() };
        // Each required one left unanswered is named, by its header, else its words.
        assert_eq!(answers_missing(all.clone(), vec![answer("How many?", &["2"])]).as_deref(), Some("Answer \u{201c}Region\u{201d}, \u{201c}Your token\u{201d} first: the form needs it"));
        assert_eq!(answers_missing(all.clone(), vec![answer("Where?", &["Europe"]), answer("Your token", &[" "])]).as_deref(), Some("Answer \u{201c}Your token\u{201d} first: the form needs it"));
        assert_eq!(answers_missing(all, vec![answer("Where?", &["Europe"]), answer("Your token", &["abc"])]), None);
    }

    #[test]
    fn the_reply_box_says_how_a_message_gets_there() {
        let mut s = Session::new(Harness::Claude, "claude2", "abc");
        s.live = true;
        assert_eq!(placeholder(&s, Some(&Way::Typed { app: "Ghostty".into() }), None, false), "Send to claude2 via Ghostty");
        s.status = PeerStatus::Working;
        assert_eq!(placeholder(&s, Some(&Way::Background), None, false), "Send to claude2 via its background job: it takes this in as it works");
        s.asks = true;
        s.status = PeerStatus::Needs;
        assert_eq!(placeholder(&s, Some(&Way::Message), None, false), "Answer claude2 as a message from Codealong");
        // Folded to a line, the box says only who it goes to.
        assert_eq!(reply_to(&s), "Answer claude2");
        // Not running, it goes on where it's picked to, else in the terminal its Mac said.
        let (mut off, ghostty) = (Session::new(Harness::Claude, "claude", "def"), Way::Resume { app: "Ghostty".into() });
        assert_eq!(placeholder(&off, Some(&ghostty), None, false), "Send to claude: it isn\u{2019}t running, so this resumes it in Ghostty");
        assert_eq!(placeholder(&off, Some(&ghostty), Some((api::Place::Background, false)), false), "Send to claude: it isn\u{2019}t running, so this resumes it in the background");
        assert_eq!(placeholder(&off, Some(&ghostty), Some((api::Place::Codealong, false)), false), "Send to claude: it isn\u{2019}t running, so Codealong runs it from now on");
        // A Mac that doesn't say: as its state suggests.
        assert_eq!(placeholder(&off, None, None, false), "Send to claude: it isn\u{2019}t running, so this resumes it in a terminal");
        assert_eq!(reply_to(&off), "Send to claude");
        off.hosted = true;
        off.status = PeerStatus::Working;
        assert_eq!(placeholder(&off, None, None, false), "Send to claude: it takes this after its current turn");
        // Waiting on you to allow a call, its turn goes on after; one that ended on a reply asking
        // you something is over, and this starts the next (55f15018e).
        off.status = PeerStatus::Needs;
        off.excerpt = Some("Bash · `make`".into());
        assert_eq!(placeholder(&off, None, None, false), "Send to claude: it takes this after its current turn");
        off.asks = true;
        assert_eq!(placeholder(&off, None, None, false), "Answer claude");
    }

    #[test]
    fn done_with_a_session_a_mac_wont_close_says_why_its_still_open() {
        let old = done_anyway("Fix it", true, "Mini", "Codealong on this device doesn't know how to session-done yet; update it here.");
        assert_eq!((old.done, old.noted), (true, true));
        assert_eq!(old.message, "Done with \u{201c}Fix it\u{201d}: it\u{2019}s archived, but still open on Mini. Codealong there is from before it could be asked to close it: update it on Mini.");
        let off = done_anyway("Fix it", true, "Mini", "Remote control is off on Mini; turn it on there in Settings \u{203a} Devices.");
        assert!(off.message.ends_with("still open on Mini. Remote control is off on Mini; turn it on there in Settings \u{203a} Devices."), "{}", off.message);
        // One that isn't running has nothing more to close.
        assert_eq!(done_anyway("Fix it", false, "Mini", "anything"), DoneOutcome { done: true, message: "Done with \u{201c}Fix it\u{201d}: it\u{2019}s archived.".into(), noted: false });
    }

    #[test]
    fn mark_as_done_asks_about_helpers_whose_work_isnt_over() {
        use codealong_peer::model::{Helper, Status as S};
        let helper = |id: &str, parent: &str, status: S, live: bool| Session {
            status,
            live,
            status_since: Some(5_000),
            title: format!("Part {id}"),
            helper: Some(Helper { parent: Some(format!("claude:c:{parent}")), report: true, ..Default::default() }),
            ..Session::new(Harness::Claude, "c", id)
        };
        let mut lane = Lane::new("l", "Apps", "App");
        lane.sessions = vec![
            Session { title: "Fix the parser".into(), ..Session::new(Harness::Claude, "c", "boss") },
            helper("working", "boss", S::Working, true),
            // Its work is over: it ends with it, unasked.
            helper("done", "boss", S::Idle, false),
            // One a helper started, at any depth, whose work isn't over either.
            helper("asks", "done", S::Needs, false),
            // Under one that's at work: ending that one ends it too.
            helper("under", "working", S::Idle, false),
            Session { archived: true, ..helper("gone", "boss", S::Working, true) },
        ];
        let mut visiting = Lane::new("v", "Apps", "App");
        visiting.sessions = vec![Session { visitor: Some("worked here".into()), ..helper("working", "boss", S::Working, true) }];
        let lanes = vec![lane, visiting];
        let found = unfinished_helpers(&lanes, "claude:c:boss");
        assert_eq!(found.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["claude:c:working", "claude:c:asks"]);
        let ask = done_helpers_ask("Fix the parser", &found, &lanes, "mini", false).unwrap();
        assert_eq!(ask.title, "Mark \u{201c}Fix the parser\u{201d} as done?");
        assert_eq!(ask.lede, "\u{201c}Fix the parser\u{201d} has 2 helpers whose work isn\u{2019}t over. Make them your own to go on with them in your lists, or end them too: a turn under way stops, and a question waiting on you goes unanswered.");
        assert_eq!((ask.keep.as_str(), ask.end.as_str()), ("Make them my own", "End them"));
        assert_eq!(
            ask.helpers,
            vec![
                UnfinishedHelper { key: "@mini:claude:c:working".into(), title: "Part working".into(), stands: "working for {for:5000} \u{b7} c".into() },
                UnfinishedHelper { key: "@mini:claude:c:asks".into(), title: "Part asks".into(), stands: "waits on you, {ago:5000} \u{b7} c".into() },
            ]
        );
        // Each answer is worked out as it's asked: ended, the ones shown go with the helpers they
        // started; kept, only the ones shown.
        let here = |keys: &[&str]| keys.iter().map(|k| format!("@mini:claude:c:{k}")).collect::<Vec<_>>();
        assert_eq!(ask.ending, HelpersAnswer { end: here(&["working", "asks", "under"]), keep: vec![] });
        assert_eq!(ask.keeping, HelpersAnswer { end: vec![], keep: here(&["working", "asks"]) });
        let one = done_helpers_ask("Fix the parser", &found[..1], &lanes, "mini", false).unwrap();
        // Archive asks it as its own, as what it removes now differs.
        assert_eq!(done_helpers_ask("Fix the parser", &found[..1], &lanes, "mini", true).map(|a| a.title), Some("Archive \u{201c}Fix the parser\u{201d}?".into()));
        assert_eq!((one.keep.as_str(), one.end.as_str()), ("Make it my own", "End it"));
        assert!(one.lede.contains("has a helper whose work isn\u{2019}t over. Make it your own to go on with it"), "{}", one.lede);
        assert_eq!(done_helpers_ask("Fix the parser", &[], &lanes, "mini", false), None);
        // An idle helper a command you ran for still runs says so.
        let ran = Session { running: Some(codealong_peer::model::RunningIn { terminal: "Codealong".into(), command: "make".into(), yours: true }), ..helper("ran", "boss", S::Idle, false) };
        assert_eq!(helper_stands(&ran), "a command you ran for it still runs \u{b7} c");
        // Ended, the ones shown go with the helpers they started; kept, only the ones shown.
        let shown = vec!["claude:c:working".to_string(), "claude:c:asks".to_string()];
        assert_eq!(helpers_chosen(&lanes, &shown, true), (vec!["claude:c:working".to_string(), "claude:c:asks".to_string(), "claude:c:under".to_string()], vec![]));
        assert_eq!(helpers_chosen(&lanes, &shown, false), (vec![], shown.clone()));
    }

    #[test]
    fn an_orchestrators_runs_that_found_nothing_fold_into_a_line() {
        let said = |kind: ItemKind, at: i64, text: &str| Item { id: at.to_string(), call: None, at, kind, text: text.into(), from: None, input: None, output: None, failed: false, line: None, gone_on: false, done: true, result_at: 0, withdrawn: false, questions: vec![], answers: vec![], link: None, files: vec![], caption: None, presents: false, editable: false, fork: None, card: None, ran_note: None, blocked: None, clipped: None };
        let first = "Look over the sessions.\n\nThis comes from the schedule \u{201c}Orchestrator\u{201d}: its 8:00 run.";
        let items = vec![
            // The run that started it, from the start of the conversation: nothing found.
            said(ItemKind::You, 1, first),
            said(ItemKind::Tool, 2, "codealong sessions"),
            said(ItemKind::Agent, 3, "`-`"),
            said(ItemKind::Codealong, 4, "Look again."),
            said(ItemKind::Agent, 5, "\u{2014}"),
            // One that told you something stays.
            said(ItemKind::Codealong, 6, "Look again."),
            said(ItemKind::Agent, 7, "Two sessions wait on the same PR."),
            said(ItemKind::Codealong, 8, "Look again."),
            said(ItemKind::Agent, 9, "-"),
            // One still going stays, its call in view.
            said(ItemKind::Codealong, 10, "Look again."),
            said(ItemKind::Tool, 11, "codealong sessions"),
        ];
        let lines = |items: Vec<Item>| items.into_iter().map(|i| (i.id, i.kind, i.text)).collect::<Vec<_>>();
        let folded = lines(fold_quiet_runs(items.clone(), true));
        assert_eq!(
            folded,
            vec![
                ("1".into(), ItemKind::Note, "Looked 2 times: nothing new".into()),
                ("6".into(), ItemKind::Codealong, "Look again.".into()),
                ("7".into(), ItemKind::Agent, "Two sessions wait on the same PR.".into()),
                ("8".into(), ItemKind::Note, "Looked: nothing new".into()),
                ("10".into(), ItemKind::Codealong, "Look again.".into()),
                ("11".into(), ItemKind::Tool, "codealong sessions".into()),
            ]
        );
        // Read from partway, the first prompt on the page isn't a run's.
        assert_eq!(lines(fold_quiet_runs(items[..3].to_vec(), false)).len(), 3);
        // A run that asked you something stays, its questions in view.
        let mut asked = said(ItemKind::Tool, 12, "AskUserQuestion");
        asked.questions = vec![Question { question: "Which?".into(), header: None, options: vec![], multi_select: false, answered: false, picked: vec![], own: vec![], only_choices: false, required: false, hint: None, secret: false }];
        let run = vec![said(ItemKind::Codealong, 11, "Look again."), asked, said(ItemKind::Agent, 13, "-")];
        assert_eq!(fold_quiet_runs(run.clone(), false), run);
        assert!(says_nothing(" **.** ") && !says_nothing("- one thing"));
    }

    #[test]
    fn archive_asks_session_done_with_clean_up_of_a_mac_that_ends_what_it_archives() {
        // A Mac of 0.54 or later is asked as its own Archive asks; one before, or one whose build
        // isn't known, is asked `session-archive` alone (`Core::done`), as `session-done` there
        // would mark it done, keeping what was made for it.
        assert!(archives_by_ending("0.54.0") && archives_by_ending("v0.55.2-dev"));
        assert!(!archives_by_ending("0.53.0") && !archives_by_ending("") && !archives_by_ending("dev"));
        let archive = serde_json::to_value(done_params("claude:claude:a", false, vec!["claude:claude:h1".into()], vec!["claude:claude:h2".into()], true)).unwrap();
        assert_eq!(archive, serde_json::json!({ "key": "claude:claude:a", "stop": false, "cleanUp": true, "endHelpers": ["claude:claude:h1"], "keepHelpers": ["claude:claude:h2"] }));
        // Mark as done says nothing of it, which a Mac of any build takes as keeping it.
        let done = serde_json::to_value(done_params("claude:claude:a", true, vec![], vec![], false)).unwrap();
        assert_eq!(done, serde_json::json!({ "key": "claude:claude:a", "stop": true }));
    }

    #[test]
    fn mark_as_done_goes_on_without_its_mac_only_where_that_mac_wont_end_it() {
        assert!(done_refused("Codealong on this device doesn't know how to session-done yet; update it here."));
        assert!(done_refused("Remote control is off on the Mac mini; turn it on there in Settings › Devices."));
        // A failure of its own leaves it as it is: archiving it would hide work still under way.
        assert!(!done_refused("Its turn didn't stop: the agent didn't answer."));
        assert!(!done_refused("Its turn didn't stop: helper doesn't know how to session-done."));
        assert!(!done_refused("Codealong on this device doesn't know how to session-done-extra yet; update it here."));
        assert!(!done_refused("The Mac mini didn't answer in time, so it may still have done it: look before you ask again."));
    }

    #[test]
    fn a_macs_load_is_said_in_a_word_and_its_numbers_while_its_connected() {
        use codealong_peer::model::{Load, LoadLevel};
        let strained = Load { level: LoadLevel::Strained, per_cpu: Some(2.5), cpus: 10, memory_free: Some(40), memory_short: true, cpu_level: None, memory_level: None, cpu_idle: None, disk: None };
        assert_eq!(
            machine_load(Some(&strained), true),
            Some(MachineLoad { word: "Strained".into(), numbers: "load 2.5 per CPU of 10, 40% of memory free, memory getting short".into(), disk: None })
        );
        // By how idle its CPUs are where it says, whatever its load average.
        let idle = Load { level: LoadLevel::Calm, cpu_idle: Some(60), memory_short: false, ..strained.clone() };
        assert_eq!(machine_load(Some(&idle), true).unwrap().numbers, "40% of its 10 CPUs busy, 40% of memory free");
        // Windows keeps no load average; a Mac away, or back but not yet heard from, says nothing
        // of now.
        let windows = Load { level: LoadLevel::Calm, per_cpu: None, cpus: 8, memory_free: Some(70), memory_short: false, cpu_level: None, memory_level: None, cpu_idle: None, disk: None };
        assert_eq!(machine_load(Some(&windows), true).map(|l| (l.word, l.numbers, l.disk)), Some(("Calm".into(), "70% of memory free".into(), None)));
        // Its disk, from a Mac of 0.54, said apart from how busy it is, and only once it's filling.
        use codealong_peer::load::Disk;
        let disk = |free: u64, level: LoadLevel| Load { disk: Some(Disk { free, size: 995_000_000_000, level }), ..windows.clone() };
        assert_eq!(machine_load(Some(&disk(120_000_000_000, LoadLevel::Calm)), true).map(|l| (l.word, l.numbers, l.disk)), Some(("Calm".into(), "70% of memory free, 120 GB of disk free".into(), None)));
        assert_eq!(machine_load(Some(&disk(40_000_000_000, LoadLevel::Busy)), true).and_then(|l| l.disk), Some("Disk getting full".into()));
        let full = machine_load(Some(&disk(8_300_000_000, LoadLevel::Strained)), true).unwrap();
        assert_eq!((full.word.as_str(), full.numbers.as_str(), full.disk.as_deref()), ("Calm", "70% of memory free, 8.3 GB of disk free, almost full", Some("Disk almost full")));
        assert_eq!(disk_bytes(1_234_000_000_000), "1.2 TB");
        assert_eq!(machine_load(Some(&strained), false), None);
        assert_eq!(machine_load(None, true), None);
        // Current once a feed has come since the connection opened: the client moves `last_seen` on
        // each feed and as a connection closes.
        let mac = |online: bool, since: Option<i64>, last_seen: Option<i64>| codealong_peer::client::Device { key: "k".into(), short: "k".into(), name: "Mini".into(), online, since, last_seen, remote_control: true, app: "0.25.0".into(), loading: false, linked_back: true };
        assert!(fed_since_connected(&mac(true, Some(10), Some(12))));
        assert!(!fed_since_connected(&mac(true, Some(10), Some(8))), "back, but its last feed is from before");
        assert!(!fed_since_connected(&mac(true, Some(10), None)));
        assert!(!fed_since_connected(&mac(false, None, Some(12))));
    }

    #[test]
    fn a_macs_build_is_read_from_its_version() {
        assert!(builds_since("0.25.0", (0, 25, 0)));
        assert!(builds_since("0.26.1-dev+3", (0, 25, 0)));
        assert!(builds_since("1.0", (0, 25, 0)));
        assert!(!builds_since("0.24.9", (0, 25, 0)));
        assert!(!builds_since("", (0, 25, 0)));
        assert!(!builds_since("dev", (0, 25, 0)));
    }

    /// The messages of `sends` a conversation of `items` has.
    fn sends_in_record(sends: Vec<SentAt>, items: &[api::Item], header: bool) -> Vec<String> {
        sent::read_back(sends, items, &Default::default(), header).into_iter().map(|(id, _)| id).collect()
    }

    fn sent_at(id: &str, at: i64, text: &str) -> SentAt {
        SentAt { id: id.into(), at, text: text.into(), sent_as: sent::SentAs::Prompt, picked: vec![], taken_at: None, maybe_held: false }
    }

    /// A message of Codealong's own that its harness held, sent into the turn from here (Send now),
    /// is found as Codealong's message in the record, as worded now or before 2026-12-05, and a
    /// prompt of yours doesn't stand for it, nor it for one of yours (the Mac's inRecord.ts).
    /// Which it is goes by the text as its Mac's build records it, however it went.
    #[test]
    fn codealongs_own_message_sent_now_is_found_as_codealongs() {
        let said = |kind: &str, at: i64, text: &str| api::Item { at, text: text.into(), ..item(kind, at as u64, None, None) };
        let news = "On your PR #7: ken approved it.";
        let ours = |id: &str, at: i64, first: &str| sent_at(id, at, &format!("{first}\n{news}"));
        let items = [said("agent", 5_000, "reply"), said("codealong", 10_500, news)];
        let header = "[Codealong \u{b7} PR news \u{b7} not from your user; reply here]";
        for first in [header, "Codealong sent this by itself, as your user set it up to; it isn't something your user wrote. No session sent it either."] {
            let yours = sent_at("yours", 10_100, "Fix it");
            assert_eq!(sends_in_record(vec![ours("news", 10_000, first), yours.clone()], &items, true), ["news"]);
            assert!(sends_in_record(vec![ours("news", 10_000, first)], &[said("you", 10_500, "Fix it")], true).is_empty());
        }
        // A Mac before 0.43 records a message that starts with the line as it's worded now as
        // yours, whether it was held or typed, and one worded before as Codealong's; a Mac since,
        // either as Codealong's (Codex's review).
        let now = ours("now", 10_000, header);
        assert_eq!(sends_in_record(vec![now.clone()], &[said("you", 10_500, &now.text)], false), ["now"]);
        assert!(sends_in_record(vec![now.clone()], &[said("you", 10_500, &now.text)], true).is_empty());
        assert_eq!(sends_in_record(vec![now], &items, true), ["now"]);
        let before = ours("before", 10_000, BY_CODEALONG);
        assert_eq!(sends_in_record(vec![before], &items, false), ["before"]);
        // A prompt of yours that only starts as the line does is yours.
        assert!(!from_codealong("[Codealong \u{b7} draft] notes for the PR", true));
        // What you said out loud to a session that talks with you is Codealong's to its record too.
        assert!(from_codealong("[Codealong \u{b7} your user, out loud; reply here]\nHeard, line 3", true));
        assert!(!from_codealong("[Codealong \u{b7} your user, out loud; reply here] and more", true));
        assert!(from_codealong("[Codealong \u{b7} your user's words, given to bot:triage, answering its ask for you; reply here]\nYes, go ahead.", true));
        assert!(!from_codealong("[Codealong \u{b7} your user's words, given to me: approved", true));
        assert!(!from_codealong("[Codealong \u{b7} draft] notes\nnot from your user; reply here]", true));
    }

    /// What a conversation has of the messages sent from here goes by its items as read: a run of
    /// an orchestrator's that found nothing shows as a line (`fold_quiet_runs`), and Codealong's
    /// message in it, sent from here (Send now), is found all the same (Codex's review).
    #[test]
    fn a_message_sent_into_a_quiet_run_is_found_though_the_run_folds() {
        let at = |kind: &str, cursor: u64, at: i64, text: &str| api::Item { at, text: text.into(), ..item(kind, cursor, None, None) };
        let mut t = Thread::default();
        let page = vec![at("you", 1, 1_000, "Keep an eye on the PRs."), at("agent", 2, 2_000, "On it."), at("codealong", 3, 60_000, "Look again."), at("agent", 4, 61_000, "-")];
        t.take(api::Page { items: page, before: None, after: 10 }, false);
        let none = |_: &str| None;
        let folded = fold_quiet_runs(t.shown(&none), false);
        assert!(folded.iter().all(|i| i.kind != ItemKind::Codealong) && folded.last().is_some_and(|i| i.kind == ItemKind::Note));
        let sent = sent_at("run", 59_000, "[Codealong \u{b7} schedule \u{b7} not from your user; reply here]\nLook again.");
        assert_eq!(t.sends_in_record(vec![sent.clone()], true), ["run"]);
        assert!(Thread::default().sends_in_record(vec![sent.clone()], true).is_empty());
        // It's that message's for good: one sent after it that says the same isn't it.
        assert!(t.sends_in_record(vec![SentAt { id: "next".into(), ..sent }], true).is_empty());
    }

    #[test]
    fn a_command_you_ran_shows_what_it_printed() {
        let mut ran = item("you", 10, Some("b1"), None);
        ran.input = Some("ls".into());
        let mut t = Thread::default();
        // As Claude Code's `!` records it: what it printed, and no words of its own.
        let printed = api::Item { text: String::new(), ..item("result", 20, Some("b1"), Some("a.txt")) };
        t.take(api::Page { items: vec![ran, printed], before: None, after: 30 }, false);
        let shown = t.shown(&|_| None);
        assert_eq!(shown.len(), 1);
        assert_eq!((shown[0].input.as_deref(), shown[0].output.as_deref()), (Some("ls"), Some("a.txt")));
        // Its Mac's word on what came of it goes under it, where it says any (0.47's terminal runs).
        assert_eq!(shown[0].ran_note, None);
        let mut ran = item("you", 10, Some("ran:10"), None);
        ran.input = Some("npm test".into());
        ran.text = "[Codealong · user ran in terminal · exit 1 · last 2 lines]\n\n```\nnpm test\n```".into();
        let mut result = item("result", 10, Some("ran:10"), Some("FAIL auth.test.ts"));
        result.text = "Exited with status 1 · Last 2 lines".into();
        result.failed = true;
        let mut quiet = item("you", 30, Some("ran:30"), None);
        quiet.input = Some("git status".into());
        let mut nothing = item("result", 30, Some("ran:30"), None);
        nothing.text = "Printed nothing".into();
        let mut t = Thread::default();
        t.take(api::Page { items: vec![ran, result, quiet, nothing], before: None, after: 40 }, false);
        let shown = t.shown(&|_| None);
        assert_eq!(shown.len(), 2);
        assert_eq!((shown[0].output.as_deref(), shown[0].failed, shown[0].ran_note.as_deref()), (Some("FAIL auth.test.ts"), true, Some("Exited with status 1 · Last 2 lines")));
        assert_eq!((shown[1].output.as_deref(), shown[1].ran_note.as_deref()), (None, Some("Printed nothing")));
    }

    #[test]
    fn models_are_named_as_people_say_them() {
        let listed = vec![StartModel { id: "opus".into(), label: "Opus 5.5 (1M context)".into(), efforts: vec![] }];
        assert_eq!(model_name("opus".into(), listed), "Opus 5.5 1M");
        assert_eq!(model_name("claude-opus-5-5".into(), vec![]), "Opus 5.5");
        assert_eq!(model_name("claude-fable-5-1[1m]".into(), vec![]), "Fable 5.1 1M");
        assert_eq!(model_name("claude-haiku-4-5-20251001".into(), vec![]), "Haiku 4.5");
        assert_eq!(model_name("claude-sonnet-4-20250514".into(), vec![]), "Sonnet 4");
        assert_eq!(model_name("gpt-5.5".into(), vec![]), "gpt-5.5");
    }

    #[test]
    fn a_usage_limit_says_when_it_lifts_and_who_has_room() {
        let limit = SessionLimit { meter: Some("session".into()), resets_at: Some(5_000), spend_capped: false, at: 1, move_to: Some("claude2".into()), continues: false, model: None };
        let both = |w: &str| (w.to_string(), w.to_string());
        assert_eq!(limit_words("claude", &limit, true, 1_000), both("It stopped at claude\u{2019}s 5-hour limit. It lifts {in:5000}. claude2 has room: move it there on its Mac to go on now."));
        // Lifted, beside Carry on it says only that; alone, to send it something.
        assert_eq!(
            limit_words("claude", &limit, true, 9_000),
            ("It stopped at claude\u{2019}s 5-hour limit. It has lifted since.".into(), "It stopped at claude\u{2019}s 5-hour limit. It has lifted since: send it something to go on.".into())
        );
        let week = SessionLimit { meter: Some("model:Opus".into()), resets_at: None, spend_capped: true, move_to: None, ..limit.clone() };
        assert_eq!(limit_words("claude", &week, true, 1_000), both("It stopped at claude\u{2019}s weekly Opus limit, with no extra usage to carry it. No other account has room."));
        // Its Mac tells it to carry on once the limit lifts.
        let carries = SessionLimit { continues: true, ..limit };
        assert_eq!(limit_words("claude", &carries, true, 1_000), both("It stopped at claude\u{2019}s 5-hour limit. It lifts {in:5000}, and Codealong tells it to carry on then. claude2 has room: move it there on its Mac to go on now."));
        // Lifted, it says when, for the few minutes its Mac leaves Claude Code's own to go first;
        // past them, it's yours to send it something.
        assert_eq!(limit_words("claude", &carries, true, 9_000), both("It stopped at claude\u{2019}s 5-hour limit. It has lifted since: Codealong carries it on {in:185000}."));
        assert_eq!(
            limit_words("claude", &carries, true, 185_000),
            ("It stopped at claude\u{2019}s 5-hour limit. It has lifted since.".into(), "It stopped at claude\u{2019}s 5-hour limit. It has lifted since: send it something to go on.".into())
        );
        // A harness whose sessions can't move to another account says nothing of who has room.
        assert_eq!(limit_words("antigravity", &week, false, 1_000), both("It stopped at antigravity\u{2019}s weekly Opus limit, with no extra usage to carry it."));
    }

    #[test]
    fn a_lifted_limit_offers_carry_on() {
        let limit = SessionLimit { meter: Some("session".into()), resets_at: Some(5_000), spend_capped: false, at: 1, move_to: None, continues: false, model: None };
        let stopped = Session { limit: Some(limit.clone()), ..Session::new(Harness::Claude, "claude", "limited") };
        // Before it lifts, carrying on would only stop at the limit again; the page reads it again
        // as it lifts.
        let before = limit_note(&stopped, Status::Unread, true, 1_000).unwrap();
        assert_eq!((before.button, before.changes_at), (None, Some(5_000)));
        // Once it has, Carry on sends what its Mac would, as yours.
        let note = limit_note(&stopped, Status::Unread, true, 9_000).unwrap();
        assert_eq!((note.button.as_deref(), note.changes_at), (Some("Carry on"), None));
        // A later stop at the same limit reads the same once lifted, but isn't the same stop.
        let again = Session { limit: Some(SessionLimit { at: 7_000, resets_at: Some(8_000), ..limit.clone() }), ..stopped.clone() };
        let later = limit_note(&again, Status::Unread, true, 9_000).unwrap();
        assert_eq!((later.says.as_str(), later.at, note.at), (note.says.as_str(), 7_000, 1));
        assert_eq!(note.message, "Your last turn stopped at your account's usage limit, which has lifted now, so carry on where you left off.");
        // Its Mac carrying it on by itself in a few minutes, the button does it now, and the page
        // reads it again as it lifts and as those minutes are up; past them, it's Carry on.
        let carries = Session { limit: Some(SessionLimit { continues: true, ..limit.clone() }), ..stopped.clone() };
        let soon = limit_note(&carries, Status::Unread, true, 9_000).unwrap();
        assert_eq!((soon.button.as_deref(), soon.changes_at), (Some("Carry on now"), Some(185_000)));
        assert_eq!(limit_note(&carries, Status::Unread, true, 1_000).unwrap().changes_at, Some(5_000));
        let past = limit_note(&carries, Status::Unread, true, 185_000).unwrap();
        assert_eq!((past.button.as_deref(), past.changes_at), (Some("Carry on"), None));
        // Where its harness didn't say when it lifts, and archived, there's no button; at work
        // again, no note.
        let unsaid = Session { limit: Some(SessionLimit { resets_at: None, ..limit }), ..stopped.clone() };
        assert_eq!(limit_note(&unsaid, Status::Unread, true, 9_000).and_then(|n| n.button), None);
        assert_eq!(limit_note(&Session { archived: true, ..stopped.clone() }, Status::Unread, true, 9_000).and_then(|n| n.button), None);
        assert_eq!(limit_note(&stopped, Status::Working, true, 9_000), None);
        // One that moved on as a copy is told nothing to do here: no room, no send, no button.
        let moved = Session { moved_to: Some("codex:codex:copy".into()), limit: Some(SessionLimit { move_to: Some("work".into()), ..limit_of(&stopped) }), ..stopped.clone() };
        let gone = limit_note(&moved, Status::Unread, true, 9_000).unwrap();
        assert_eq!((gone.says.as_str(), gone.says_alone.as_str(), gone.button), ("It stopped at claude\u{2019}s 5-hour limit. It has lifted since.", "It stopped at claude\u{2019}s 5-hour limit. It has lifted since.", None));
        let waiting = limit_note(&moved, Status::Unread, true, 1_000).unwrap();
        assert!(!waiting.says_alone.contains("has room"), "{}", waiting.says_alone);
    }

    fn limit_of(s: &Session) -> SessionLimit {
        s.limit.clone().unwrap()
    }

    /// Whose a session's first prompt is: yours, or an orchestrator's schedule's.
    fn yours() -> briefs::Opened {
        briefs::Opened::default()
    }
    fn watching() -> briefs::Opened {
        briefs::Opened { orchestrator: true, by: None }
    }

    /// The calls an agent went on from, by where their results are.
    #[test]
    fn a_call_is_gone_on_from_once_its_agent_says_or_runs_more() {
        let went = |items: &[api::Item]| {
            let past = gone_on(items);
            items.iter().filter(|i| i.kind == "tool").map(|i| past.contains(&(i.cursor, i.n))).collect::<Vec<_>>()
        };
        let (a, ra, b, rb) = (item("tool", 1, Some("a"), None), item("result", 2, Some("a"), Some("x")), item("tool", 3, Some("b"), None), item("result", 4, Some("b"), Some("x")));
        // One after another: the last isn't until something comes of it.
        assert_eq!(went(&[a.clone(), ra.clone(), b.clone(), rb.clone()]), [true, false]);
        assert_eq!(went(&[a.clone(), ra.clone(), b.clone(), rb.clone(), item("agent", 5, None, None)]), [true, true]);
        // Run together, neither is until the agent goes on once it has both.
        let (ra2, b2) = (item("result", 3, Some("a"), Some("x")), item("tool", 2, Some("b"), None));
        assert_eq!(went(&[a.clone(), b2.clone(), ra2.clone(), rb.clone()]), [false, false]);
        // A prompt of yours ends its turn: what comes after isn't going on from it.
        assert_eq!(went(&[a.clone(), ra.clone(), item("you", 6, None, None), item("agent", 7, None, None)]), [false]);
        // One with its output in itself goes by what's after it.
        assert_eq!(went(&[item("tool", 1, None, Some("ok")), item("tool", 2, None, Some("ok"))]), [true, false]);
    }

    /// A brief isn't one of your prompts, so it isn't pinned.
    #[test]
    fn a_brief_isnt_pinned() {
        let page = api::Page { items: vec![item("you", 1, None, None), item("agent", 2, None, None)], before: None, after: 3 };
        let started = briefs::Opened { orchestrator: false, by: Some(briefs::By::Session("claude:claude:boss".into())) };
        assert_eq!(prompt_in(&page, &started), None);
        assert_eq!(prompt_in(&page, &yours()).map(|f| f.id), Some("1:0".into()));
        // Read from partway, it's not the session's start.
        assert!(prompt_in(&api::Page { before: Some(1), ..page }, &started).is_some());
    }

    #[test]
    fn the_prompt_behind_a_long_turn_is_read_back_for() {
        // Pages of a turn longer than one, each ending where the one before it was asked for.
        let pages: std::collections::HashMap<u64, api::Page> = [
            (40, api::Page { items: vec![item("agent", 30, None, None), item("tool", 35, None, None)], before: Some(30), after: 40 }),
            (30, api::Page { items: vec![item("you", 10, None, None), item("you", 20, None, None), item("agent", 25, None, None)], before: Some(10), after: 30 }),
            (10, api::Page { items: vec![item("you", 5, None, None)], before: None, after: 10 }),
        ]
        .into();
        let mut asked = vec![];
        let found = look_back(Some(40), &yours(), |at| {
            asked.push(at);
            Ok(pages[&at].clone())
        })
        .unwrap()
        .unwrap();
        // The latest prompt in the first page that has one, and no page past it.
        assert_eq!((found.id.as_str(), found.kind), ("20:0", ItemKind::You));
        assert_eq!(asked, [40, 30]);
        // At the session's start there's nothing to read back.
        assert!(look_back(None, &yours(), |_| unreachable!()).unwrap().is_none());
        // It gives up rather than read a whole long session back.
        let mut reads = 0;
        let none = look_back(Some(1000), &yours(), |at| {
            reads += 1;
            Ok(api::Page { items: vec![item("agent", at, None, None)], before: Some(at - 1), after: at })
        });
        assert!(none.unwrap().is_none());
        assert_eq!(reads, LOOK_BACK);
    }

    #[test]
    fn an_orchestrators_opening_schedule_prompt_isnt_pinned() {
        let opening = api::Item { text: "Look over the sessions.\n\nThis comes from the schedule \u{201c}Orchestrator\u{201d}: its 8:00 run.".into(), ..item("you", 1, None, None) };
        let first = api::Page { items: vec![opening.clone(), item("agent", 2, None, None)], before: None, after: 3 };
        let pages: std::collections::HashMap<u64, api::Page> = [(10, api::Page { items: vec![item("codealong", 5, None, None), item("agent", 6, None, None)], before: Some(3), after: 10 }), (3, first.clone())].into();
        let read = |at: u64| Ok(pages[&at].clone());
        // An orchestrator's quiet runs fold, its opening prompt with them: nothing to pin.
        assert!(look_back(Some(10), &watching(), read).unwrap().is_none());
        // Any other session's first prompt is yours to pin, a schedule's or not.
        assert_eq!(look_back(Some(10), &yours(), read).unwrap().map(|f| f.id), Some("1:0".into()));
        // A prompt of yours after it is pinned, and the same words further on are a prompt too.
        let later = api::Page { items: vec![opening.clone(), item("you", 2, None, None)], before: None, after: 3 };
        assert_eq!(look_back(Some(3), &watching(), |_| Ok(later.clone())).unwrap().map(|f| f.id), Some("2:0".into()));
        let further = api::Page { items: vec![item("agent", 1, None, None), opening.clone()], before: None, after: 3 };
        assert!(look_back(Some(3), &watching(), |_| Ok(further.clone())).unwrap().is_some());
        // Read from partway, a schedule's words at the top of the page aren't the session's start.
        let partway = api::Page { before: Some(1), ..first.clone() };
        let pages: std::collections::HashMap<u64, api::Page> = [(3, partway), (1, api::Page { items: vec![item("agent", 0, None, None)], before: None, after: 1 })].into();
        assert_eq!(look_back(Some(3), &watching(), |at| Ok(pages[&at].clone())).unwrap().map(|f| f.id), Some("1:0".into()));
    }

    #[test]
    fn a_prompt_found_behind_is_kept_for_the_kind_of_session_it_was_looked_for_as() {
        let prompt = prompt_in(&api::Page { items: vec![item("you", 1, None, None)], before: None, after: 2 }, &yours());
        let found = Some((Some(10), yours(), prompt));
        assert!(looked_for(&found, Some(10), &yours()).is_some_and(|f| f.is_some()));
        // The feed said only later that it's an orchestrator's: looked for again.
        assert_eq!(looked_for(&found, Some(10), &watching()), None);
        assert_eq!(looked_for(&found, Some(9), &yours()), None);
        assert_eq!(looked_for(&None, Some(10), &yours()), None);
    }
}

// ---- starting a session ----

/// A worktree on a Mac, to start a session in.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Worktree {
    /// Its id on its Mac (the worktree's path there).
    pub id: String,
    pub project: String,
    pub repo: String,
    /// Its short name: the folder's, or the branch's.
    pub name: String,
    pub branch: Option<String>,
    pub last_activity: i64,
    /// The Mac it's on (its key).
    pub device: String,
    /// It's its repo's main checkout.
    pub main: bool,
    /// A plain folder, not a git checkout: no worktree can be made from it.
    pub folder: bool,
    /// Codealong's own chats: a session started here gets a folder of its own, in no project.
    pub chat: bool,
    /// What it holds, for a worktree that takes one piece of work after another; none for one
    /// kept for a single piece of work.
    pub reuse: Option<WorktreeReuse>,
    /// It holds work under way that new work could join (`joins_work`).
    pub joins_work: bool,
    /// Codealong's own source (the Mac's improve.rs): Improve Codealong starts its sessions here.
    /// Macs before 2026-10-12 mark none.
    pub codealong: bool,
    /// This app's own source, Codealong for iPhone (`is_ios_source`): Improve Codealong on the
    /// phone starts its sessions here before the Mac app's.
    pub codealong_ios: bool,
}

/// What a reusable worktree holds (the Mac's board.rs `reuse_of`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeReuse {
    /// No work: new work can start here.
    Free,
    /// Work under way.
    Open,
    /// Its PR is open.
    Review,
    /// Its PR merged: new work can start once it's back on the default branch.
    Landed,
}

impl Worktree {
    /// New work can start here without joining other work: reusable, and holding none.
    pub(crate) fn takes_new_work(&self) -> bool {
        matches!(self.reuse, Some(WorktreeReuse::Free | WorktreeReuse::Landed))
    }
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartPlace {
    /// As the Mac names it: `terminal`, `background`, `claude-app`, `codex-app`, `codealong`.
    pub id: String,
    pub label: String,
    /// For `background`: its harness has no background service of its own, so it runs in a
    /// terminal opened behind the Mac's windows.
    pub behind: bool,
    /// The main checkouts on its Mac (by their ids there) that a session started here moves out
    /// of into a worktree of its own before it changes anything (Claude Code's background jobs),
    /// so a start goes to the main checkout though it holds other work (`start_worktree_in`).
    /// None from Macs before 2026-11-16.
    pub isolates_in: Vec<String>,
    /// Who makes a new worktree for a session started here, when New worktree is on
    /// (`new_worktree_by`): its harness, on its command line, or else Codealong itself; none where
    /// nobody does from here (the apps have their own choice). Always none in `resumes`.
    pub new_worktree_by: Option<String>,
    /// A model and effort picked go with a session started, or going on, here
    /// (`place_takes_model`): an app otherwise chooses its own.
    pub takes_model: bool,
    /// What it is beyond its name, under it where it's picked (`place_note`).
    pub note: String,
    /// The modes a session going on here can be put in (`resume_mode_at`). None where it takes none
    /// (an app), from Macs before 0.70, and always for a start.
    pub modes: Option<ResumeModes>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartAccount {
    pub name: String,
    pub harness: String,
    pub places: Vec<StartPlace>,
    /// Where a start from the phone goes unless you pick another (`start_place`).
    pub place: Option<String>,
    /// Why it can't start anything, when it can't.
    pub unavailable: Option<String>,
    /// The model it starts on unless you pick one.
    pub default_model: Option<String>,
    /// The effort it starts on unless you pick one, as its level is named among `efforts`
    /// ("Extra"), where its Mac says (the Mac's start.ts `effortDefaultLabel`): the account's own
    /// in Codealong, else its harness's, else what the harness's own settings say. None from Macs
    /// before 2026-12-06, and where nothing sets one. `default_effort_for` says it for a model.
    pub default_effort: Option<String>,
    /// That effort as its harness names the level (`xhigh`), and where it's set: `account`,
    /// `harness` (Codealong's settings) or `native` (the harness's own), for `default_effort_for`.
    pub default_effort_level: Option<String>,
    pub default_effort_from: Option<String>,
    pub preferred: bool,
    /// The models a start on its command line can ask for; none when it takes none.
    pub models: Vec<StartModel>,
    /// The effort levels a start on its command line can ask for, lowest first: all its account
    /// takes, which a model can narrow (`efforts_for`).
    pub efforts: Vec<StartModel>,
    /// Of `places`, where one of its sessions that isn't running can go on; empty from Macs
    /// before 2026-10-06, which resume one only in a terminal.
    pub resumes: Vec<StartPlace>,
    /// Where one of its sessions goes on from the phone unless you pick another (`start_place`).
    pub resume: Option<String>,
    /// Its running sessions that its Mac types into can be switched to another of `models`.
    pub switches_model: bool,
    /// Its running sessions that its Mac types into can be switched to another of `efforts`.
    pub switches_effort: bool,
    /// Its harness takes those switches while a turn runs, for the turn's next step (Claude
    /// Code's), where others wait for the turn to end. False from Macs before 2026-11-10.
    pub switches_mid_turn: bool,
    /// Its sessions that go on in its app (the Codex app) can be switched to another of `models`
    /// and `efforts` there, running or not, from their next turn.
    pub switches_in_app: bool,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartModel {
    pub id: String,
    pub label: String,
    /// For a model, the effort levels (by id) it takes where they're fewer than its account's
    /// (Codex's `supported_reasoning_levels`: only newer models take Ultra or Persistent), from
    /// Macs since 0.50; empty where it takes them all, and for a level itself.
    pub efforts: Vec<String>,
}

/// What a Mac can start: its accounts, where each can start, and the models Claude Code can ask for.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartChoices {
    pub accounts: Vec<StartAccount>,
    pub models: Vec<StartModel>,
}

/// How a start went: the new session's key when the Mac chose its id, so the app can open it once
/// it's listed, and a sentence when there's something to know.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartedSession {
    pub key: Option<String>,
    pub message: Option<String>,
}

/// Every Mac's worktrees from its feed, most recently active first, in their projects as the
/// inbox lines them up; worktrees in no project stay off, as on the Mac's board.
pub(crate) fn all_worktrees(feeds: &Feeds) -> Vec<Worktree> {
    let projects = Projects::of_feeds(feeds);
    let mut out: Vec<Worktree> = feeds
        .iter()
        .flat_map(|(d, r)| r.lanes.iter().map(move |l| (d, l)))
        .filter_map(|(d, l)| {
            let project = projects.lane(l);
            // Codealong's chats are on the board hidden, so there's always one to start in.
            if l.hidden && project.is_none() && !l.starts_chats {
                return None;
            }
            Some(Worktree {
                id: l.id.clone(),
                project: if l.starts_chats { ELSEWHERE.to_string() } else { project.unwrap_or_else(|| l.project.clone()) },
                repo: l.repo.clone(),
                name: l.callsign.clone(),
                branch: l.branch.clone(),
                last_activity: l.last_activity,
                device: d.key.clone(),
                main: l.origin == codealong_peer::model::Origin::Main,
                folder: l.origin == codealong_peer::model::Origin::Folder,
                chat: l.starts_chats,
                reuse: l.reuse.map(|r| match r {
                    Reuse::Free => WorktreeReuse::Free,
                    Reuse::Open => WorktreeReuse::Open,
                    Reuse::Review => WorktreeReuse::Review,
                    Reuse::Landed => WorktreeReuse::Landed,
                }),
                joins_work: joins_work(l),
                codealong: l.codealong,
                codealong_ios: is_ios_source(l),
            })
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.last_activity));
    out
}

/// Whether `w` is of the repo `of` is, on any Mac (the Mac's machineLoad.ts `sameRepo`): the same
/// GitHub repo where `of` has one, else a folder of its name in its project.
fn same_repo(feeds: &Feeds, w: &Worktree, of: &Worktree) -> bool {
    let names = |w: &Worktree| feeds.iter().find(|(d, _)| d.key == w.device).and_then(|(_, r)| r.lanes.iter().find(|l| l.id == w.id)).map(slugs).unwrap_or_default();
    let (theirs, its) = (names(w), names(of));
    if its.is_empty() { theirs.is_empty() && w.project == of.project && w.repo == of.repo } else { theirs.iter().any(|s| its.contains(s)) }
}

/// The worktrees of the repo the worktree `id` on `device` is of, it among them, the most recently
/// active first: not another repo's that has its name in its project there, as two GitHub repos
/// can. None for a chat, or one that Mac doesn't list.
fn repo_around(feeds: &Feeds, device: &str, id: &str) -> Vec<Worktree> {
    let all = all_worktrees(feeds);
    let Some(at) = all.iter().find(|w| w.device == device && w.id == id && !w.chat) else { return Vec::new() };
    all.iter().filter(|w| w.device == device && !w.chat && w.project == at.project && w.repo == at.repo && same_repo(feeds, w, at)).cloned().collect()
}

/// A repo as another Mac has it, for a start moved there (`repo_on_mac`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct RepoThere {
    pub project: String,
    pub repo: String,
    /// The worktree of it to start in, only where that Mac has another repo of its name in its
    /// project, which the two names alone could as well mean.
    pub worktree: Option<String>,
}

/// The repo of the worktree `id` on the Mac `from` as the Mac `onto` has it, where a start moved
/// to that Mac goes (the Mac's machineLoad.ts `repoOnMachine`). A
/// checkout of the same GitHub repo, whatever that Mac calls it and though GitHub has renamed it
/// since, in the same project before another; a repo with none is a folder of its name in its
/// project. Codealong's own source (the Mac app's, or this app's) is only one that is there too, a
/// fork of it under another name if that's what there is. None from a chat, or for a repo that Mac
/// hasn't got, where it's that Mac's own default.
fn repo_on_mac(feeds: &Feeds, from: &str, id: &str, onto: &str) -> Option<RepoThere> {
    let all = all_worktrees(feeds);
    let shown = all.iter().find(|w| w.device == from && w.id == id && !w.chat)?;
    let same = |w: &Worktree, of: &Worktree| same_repo(feeds, w, of);
    let source = shown.codealong || shown.codealong_ios;
    let there: Vec<&Worktree> = all.iter().filter(|w| w.device == onto && !w.chat && (!source || (w.codealong, w.codealong_ios) == (shown.codealong, shown.codealong_ios))).collect();
    let found: Vec<&Worktree> = there.iter().copied().filter(|w| same(w, shown)).collect();
    let to = *found.iter().find(|w| w.project == shown.project).or(found.first()).or(there.first().filter(|_| source))?;
    let (its, others): (Vec<&Worktree>, Vec<&Worktree>) = all.iter().filter(|w| w.device == onto && !w.chat && w.project == to.project && w.repo == to.repo).partition(|w| same(w, to));
    let worktree = its.iter().find(|w| w.main).or(its.first()).filter(|_| !others.is_empty()).map(|w| w.id.clone());
    Some(RepoThere { project: to.project.clone(), repo: to.repo.clone(), worktree })
}

// ---- improving Codealong ----

/// Where a session that improves Codealong itself starts: Codealong's own source on one of your
/// Macs, as the Mac's Improve Codealong button starts one (its improve.rs).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ImproveTarget {
    /// The Mac (its key).
    pub device: String,
    /// The worktree's id there.
    pub worktree: String,
    /// Its project, as the list lines projects up.
    pub project: String,
}

/// A picture of the phone's screen kept on the Mac for the prompt: what it's called in the prompt
/// and how the Mac refers to it (`keep_image`'s answer, `![name](images/<hash>.<ext>)`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ImproveShot {
    pub name: String,
    pub reference: String,
}

/// Whether a worktree is of this app's own source: its GitHub repo is named `codealong-ios`, under
/// any owner, so a fork counts. The Mac marks only its own app's source, by what's in it; this one
/// is told by its remote, which every Mac sends.
fn is_ios_source(lane: &Lane) -> bool {
    [&lane.repo_slug, &lane.repo_slug_now].into_iter().flatten().any(|slug| slug.rsplit('/').next().is_some_and(|name| name.eq_ignore_ascii_case("codealong-ios")))
}

/// A source on a connected Mac, else one on a Mac that isn't (the start says so); on either, this
/// app's own source before the Mac app's, since it's the phone being improved, and the main
/// checkout before another worktree. You can pick another worktree before it starts. None when no
/// Mac has either: none has the source, or none has this app's and they run Codealong from before
/// the Mac's mark.
pub(crate) fn improve_target_of(worktrees: &[Worktree], online: &[String]) -> Option<ImproveTarget> {
    let up = |w: &Worktree| online.contains(&w.device);
    // A checkout in none of the Mac's projects lists as Elsewhere there: no place to start. The
    // first of those that rank alike is the most recently active.
    let picked = worktrees
        .iter()
        .filter(|w| (w.codealong || w.codealong_ios) && !w.chat && w.project != ELSEWHERE)
        .min_by_key(|w| (!up(w), !w.codealong_ios, !w.main))?;
    Some(ImproveTarget { device: picked.device.clone(), worktree: picked.id.clone(), project: picked.project.clone() })
}

/// The prompt a session that improves Codealong starts on, as the Mac's panel writes it
/// (improve.ts `improvePrompt`): what you wrote, then the pictures, each named for what it shows.
#[uniffi::export]
pub fn improve_prompt(text: String, shots: Vec<ImproveShot>) -> String {
    let words = text.trim();
    if shots.is_empty() {
        return words.to_string();
    }
    let lead = "Codealong’s windows as they were when this was asked:";
    let lines: Vec<String> = shots
        .iter()
        .map(|s| {
            let path = s.reference.rsplit_once("](").and_then(|(_, p)| p.strip_suffix(')')).unwrap_or(&s.reference);
            format!("![{}]({path})", s.name.replace(['[', ']', '\n'], ""))
        })
        .collect();
    if words.is_empty() {
        format!("{lead}\n{}", lines.join("\n"))
    } else {
        format!("{words}\n\n{lead}\n{}", lines.join("\n"))
    }
}

#[cfg(test)]
mod improve_tests {
    use super::*;

    fn wt(id: &str, device: &str, main: bool, codealong: bool) -> Worktree {
        Worktree { id: id.into(), project: "Codealong".into(), repo: "codealong".into(), name: id.into(), branch: None, last_activity: 0, device: device.into(), main, folder: false, chat: false, reuse: None, joins_work: false, codealong, codealong_ios: false }
    }

    fn ios(id: &str, device: &str, main: bool) -> Worktree {
        Worktree { repo: "codealong-ios".into(), codealong_ios: true, ..wt(id, device, main, false) }
    }

    #[test]
    fn the_target_is_the_sources_main_checkout_on_a_connected_mac() {
        let all = [wt("/mini/codealong", "mini", true, true), wt("/mac/other", "mac", true, false), wt("/mac/codealong/wt", "mac", false, true), wt("/mac/codealong", "mac", true, true)];
        let on = |d: &[&str]| d.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(improve_target_of(&all, &on(&["mac"])).map(|t| t.worktree), Some("/mac/codealong".into()));
        // Without the main checkout connected, a worktree there; with no Mac connected, a main checkout anywhere.
        assert_eq!(improve_target_of(&all[..3], &on(&["mac"])).map(|t| t.worktree), Some("/mac/codealong/wt".into()));
        assert_eq!(improve_target_of(&all, &on(&[])).map(|t| (t.device, t.project)), Some(("mini".into(), "Codealong".into())));
        assert_eq!(improve_target_of(&all[1..2], &on(&["mac"])), None);
    }

    #[test]
    fn the_phones_own_source_comes_before_the_mac_apps() {
        let on = |d: &[&str]| d.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let all = [wt("/mac/codealong", "mac", true, true), ios("/mac/codealong-ios/wt", "mac", false), ios("/mini/codealong-ios", "mini", true), ios("/mac/codealong-ios", "mac", true)];
        assert_eq!(improve_target_of(&all, &on(&["mac"])).map(|t| t.worktree), Some("/mac/codealong-ios".into()));
        // Another of its worktrees before the Mac app's main checkout; a main checkout before that.
        assert_eq!(improve_target_of(&all[..3], &on(&["mac"])).map(|t| t.worktree), Some("/mac/codealong-ios/wt".into()));
        assert_eq!(improve_target_of(&all[..3], &on(&["mac", "mini"])).map(|t| t.worktree), Some("/mini/codealong-ios".into()));
        // A connected Mac's source before this app's on one that isn't.
        assert_eq!(improve_target_of(&[all[0].clone(), all[2].clone()], &on(&["mac"])).map(|t| t.worktree), Some("/mac/codealong".into()));
        assert_eq!(improve_target_of(&all[2..3], &on(&[])).map(|t| t.device), Some("mini".into()));
    }

    #[test]
    fn the_phones_source_is_told_by_its_github_name() {
        let lane = |slug: Option<&str>, now: Option<&str>| {
            let mut l = Lane::new("/src/app", "App", "app");
            l.repo_slug = slug.map(Into::into);
            l.repo_slug_now = now.map(Into::into);
            l
        };
        assert!(is_ios_source(&lane(Some("codealong/codealong-ios"), None)));
        assert!(is_ios_source(&lane(Some("someone/Codealong-iOS"), None)));
        assert!(is_ios_source(&lane(Some("old/name"), Some("codealong/codealong-ios"))));
        assert!(!is_ios_source(&lane(Some("codealong/codealong"), None)));
        assert!(!is_ios_source(&lane(Some("codealong/codealong-ios-fork"), None)));
        assert!(!is_ios_source(&lane(None, None)));
    }

    #[test]
    fn the_prompt_is_what_you_wrote_then_the_pictures() {
        let shots = vec![ImproveShot { name: "iPhone screen".into(), reference: "![image.jpg](images/abc.jpg)".into() }];
        assert_eq!(improve_prompt("  Make the list denser.  ".into(), shots.clone()), "Make the list denser.\n\nCodealong’s windows as they were when this was asked:\n![iPhone screen](images/abc.jpg)");
        assert_eq!(improve_prompt("Fix it".into(), vec![]), "Fix it");
        assert_eq!(improve_prompt("".into(), shots), "Codealong’s windows as they were when this was asked:\n![iPhone screen](images/abc.jpg)");
    }
}

/// Who makes a new worktree for a start at `place` from an account whose harness makes one on its
/// command line when asked (`harness_makes`), as the Mac's start.ts `chooseStart` and start.rs
/// `start_at` have it: the harness, from a terminal or in the background (Claude Code's and
/// Cursor's `--worktree`); else Codealong itself there and for its own sessions, in the repo's
/// `.codealong/worktrees` from its default branch (`StartAccount::codealong_worktree`, which Macs
/// before 2026-11-20 don't send). The apps have their own choice on their new-session pages.
fn new_worktree_by(a: &api::StartAccount, harness_makes: bool, place: api::Place) -> Option<String> {
    use api::Place::*;
    let on_command_line = matches!(place, Terminal | Background);
    if on_command_line && harness_makes {
        Some(a.harness.word().to_string())
    } else {
        (a.codealong_worktree && (on_command_line || place == Codealong)).then(|| "Codealong".to_string())
    }
}

/// Where a start from the phone goes unless you pick another: somewhere that needs nobody at the
/// Mac, since a locked Mac opens no terminal. Codealong itself (over ACP) first, then a background
/// service (not a terminal behind the Mac's windows, which is a terminal all the same), then
/// where the account usually starts. `among` is the places to choose from.
fn start_place(a: &api::StartAccount, among: &[api::Place]) -> Option<String> {
    first_place(a, among, [api::Place::Codealong, api::Place::Background])
}

/// Where one of its sessions goes on from the phone unless you pick another: in Codealong where
/// its account offers that, as a Mac resumes one when no place is named (its start.rs
/// `default_resume_place`, since 0.30); then its harness's own background service, since a locked
/// Mac opens no terminal; then as a start goes.
fn resume_place(a: &api::StartAccount) -> Option<String> {
    first_place(a, &a.resumes, [api::Place::Codealong, api::Place::Background])
}

/// The first of `order` among `among` that needs nobody at the Mac, else the account's usual
/// place, else the first.
fn first_place(a: &api::StartAccount, among: &[api::Place], order: [api::Place; 2]) -> Option<String> {
    let has = |p: api::Place| among.contains(&p);
    let behind = a.places.iter().any(|o| o.place == api::Place::Background && o.behind);
    order
        .into_iter()
        .find(|p| has(*p) && !(*p == api::Place::Background && behind))
        .or(a.chosen.filter(|p| has(*p)))
        .or_else(|| among.first().copied())
        .map(|p| p.word().to_string())
}

/// How sure a Mac's suggestion must be of one worktree for new work to join the work there, rather
/// than start where new work starts in its repo: new work is new work in a repo far more often than
/// it joins a worktree's, and less sure, it matched the repo more than the work (reusable.ts
/// `JOIN_AT`).
pub(crate) const JOIN_AT: f64 = 0.75;

/// Whether new work a Mac is sure belongs in a worktree joins the work there (reusable.ts
/// `joinsWork`): it isn't the main checkout, where any of the repo's work may be under way, and it
/// holds work under way. A reusable one says so by what it holds; one kept for its own piece of work
/// has its PR open, an agent at work there or changes not committed yet, or, unless its PR merged,
/// commits not on the default branch. Chats have none to join.
fn joins_work(l: &Lane) -> bool {
    if l.origin == codealong_peer::model::Origin::Main || l.starts_chats || l.chats {
        return false;
    }
    if let Some(reuse) = l.reuse {
        return matches!(reuse, Reuse::Open | Reuse::Review);
    }
    let pr = l.pr.as_ref().map(|p| p.state);
    let at_work = || l.sessions.iter().any(|s| s.visitor.is_none() && !s.archived && !s.earlier && matches!(s.status, PeerStatus::Working | PeerStatus::Needs | PeerStatus::Error));
    match pr {
        Some(PrState::Draft | PrState::Open | PrState::Approved | PrState::Changes) => true,
        _ if at_work() || l.git.as_ref().is_some_and(|g| g.dirty > 0) => true,
        Some(PrState::Merged) => false,
        _ => l.git.as_ref().and_then(|g| g.base_ahead).is_some_and(|n| n > 0),
    }
}

/// Where new work goes in the repo of `picked`, starting from it, as the Mac's reusable.ts
/// `newWorkIn` has it: `picked`, when it's a reusable worktree that holds no work; otherwise the
/// repo's reusable one that holds none, free before landed, then the latest active; with none free,
/// the main checkout if it's reusable, then the repo's latest reusable one. None when the repo has
/// none reusable.
pub(crate) fn new_work_in<'a>(picked: &'a Worktree, all: &'a [Worktree]) -> Option<&'a Worktree> {
    if picked.takes_new_work() {
        return Some(picked);
    }
    let repo: Vec<&Worktree> = all.iter().filter(|w| w.reuse.is_some() && w.device == picked.device && w.project == picked.project && w.repo == picked.repo).collect();
    let free = repo.iter().filter(|w| w.takes_new_work()).min_by_key(|w| (w.reuse != Some(WorktreeReuse::Free), std::cmp::Reverse(w.last_activity)));
    free.or_else(|| repo.iter().find(|w| w.main)).or_else(|| repo.iter().max_by_key(|w| w.last_activity)).copied()
}

/// A repo a new session can start in on a Mac, for the start box's repo list (the Mac's quick.ts
/// `repoChoices`): a new session is new work in a repo far more often than it joins a worktree's,
/// and most worktrees are kept for the one piece of work they were made for, so the repo is
/// picked first and the worktree in it follows: `starts_in`, unless you pick another.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartRepo {
    pub project: String,
    pub repo: String,
    pub starts_in: Worktree,
}

/// A repo's worktrees as the start box's worktree menu lists them (the Mac's quick.ts
/// `repoWorktrees`): first the main checkout, the one you know the repo by (the Mac's since
/// 2026-11-13), then where else a session starts on new work, a new worktree made from `from` and
/// the reusable ones ready for it (free before landed); then the ones a new session would join
/// other work in, reusable ones with work under way and the rest, each kept for one piece of
/// work. Each list the most recently active first.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct RepoWorktrees {
    /// The checkout a new worktree is made from, as the harness makes it under the checkout it
    /// starts in: the main checkout, else the latest; none for a repo of plain folders.
    pub from: Option<Worktree>,
    pub ready: Vec<Worktree>,
    pub main: Option<Worktree>,
    pub under_way: Vec<Worktree>,
    pub others: Vec<Worktree>,
}

/// One repo's worktrees among one Mac's, most recently active first as those are.
fn repo_of<'a>(worktrees: &'a [Worktree], project: &str, repo: &str) -> Vec<&'a Worktree> {
    worktrees.iter().filter(|w| !w.chat && w.project == project && w.repo == repo).collect()
}

/// The checkout a new worktree is made from among a repo's (`RepoWorktrees::from`).
pub(crate) fn made_from<'a>(of: &[&'a Worktree]) -> Option<&'a Worktree> {
    of.iter().find(|w| w.main).or_else(|| of.iter().find(|w| !w.folder)).copied()
}

fn repo_worktrees(of: &[&Worktree]) -> RepoWorktrees {
    let mut ready: Vec<Worktree> = of.iter().filter(|w| !w.main && w.takes_new_work()).map(|w| (*w).clone()).collect();
    ready.sort_by_key(|w| w.reuse != Some(WorktreeReuse::Free));
    let (under_way, others) = of.iter().filter(|w| !w.main && !w.takes_new_work()).map(|w| (*w).clone()).partition(|w| w.reuse.is_some());
    RepoWorktrees { from: made_from(of).cloned(), ready, main: of.iter().find(|w| w.main).map(|w| (*w).clone()), under_way, others }
}

/// Where a session starts in a repo unless you pick its worktree (the Mac's quick.ts
/// `startLaneIn`): with a new worktree, the checkout it's made from; else the main checkout when
/// the place picked moves the session out of it into a worktree of its own before it changes
/// anything (`isolates_in`, its ids: Claude Code's background jobs), as it joins no work there
/// whatever is under way; else where new work goes from the main checkout (`new_work_in`, as the
/// Mac's suggestions go), never joining work under way; else the main checkout, else the latest
/// worktree. `of` is the repo's, among `all`.
pub(crate) fn start_worktree_in<'a>(of: &[&'a Worktree], all: &'a [Worktree], new_worktree: bool, isolates_in: &[String]) -> Option<&'a Worktree> {
    if new_worktree {
        if let Some(from) = made_from(of) {
            return Some(from);
        }
    }
    if let Some(main) = of.iter().find(|w| w.main && isolates_in.contains(&w.id)) {
        return Some(main);
    }
    let first = of.iter().find(|w| w.main).or_else(|| of.first()).copied()?;
    Some(new_work_in(first, all).filter(|to| to.takes_new_work() || to.main).unwrap_or(first))
}

/// The repos a new session can start in on a Mac, in `project` (empty for any), the most recently
/// active first, with where a session starts in each at a place that isolates it in
/// `isolates_in`. The Mac's menu puts the repos of the worktrees you pinned first; the phone has
/// no pins. `worktrees` are one Mac's, most recently active first.
fn start_repos(worktrees: &[Worktree], project: &str, isolates_in: &[String]) -> Vec<StartRepo> {
    let mut out: Vec<StartRepo> = Vec::new();
    for w in worktrees.iter().filter(|w| !w.chat && (project.is_empty() || w.project == project)) {
        if out.iter().any(|r| r.project == w.project && r.repo == w.repo) {
            continue;
        }
        if let Some(at) = start_worktree_in(&repo_of(worktrees, &w.project, &w.repo), worktrees, false, isolates_in) {
            out.push(StartRepo { project: w.project.clone(), repo: w.repo.clone(), starts_in: at.clone() });
        }
    }
    out
}

/// The worktree new work starts in on a Mac, in `project` (empty for any), unless you pick one:
/// where it starts in the most recently active repo, as the Mac's panel picks one.
fn start_worktree(worktrees: &[Worktree], project: &str, isolates_in: &[String]) -> Option<Worktree> {
    start_repos(worktrees, project, isolates_in).into_iter().next().map(|r| r.starts_in)
}

#[uniffi::export]
impl Core {
    /// A Mac's worktrees from its feed, most recently active first, in their projects as the
    /// inbox lines them up; worktrees in no project stay off, as on its board.
    pub fn worktrees(&self, device: String) -> Vec<Worktree> {
        self.client.with_feeds(|feeds| all_worktrees(feeds).into_iter().filter(|w| w.device == device).collect())
    }

    /// The worktree new work starts in on `device`, in `project` (empty for any), unless you
    /// pick another, at a place that isolates a session in `isolates_in` (`start_worktree`).
    pub fn start_worktree(&self, device: String, project: String, isolates_in: Vec<String>) -> Option<Worktree> {
        start_worktree(&self.worktrees(device), &project, &isolates_in)
    }

    /// The repos a new session can start in on `device`, in `project` (empty for any), with
    /// where it starts in each at a place that isolates a session in `isolates_in`
    /// (`start_repos`).
    pub fn start_repos(&self, device: String, project: String, isolates_in: Vec<String>) -> Vec<StartRepo> {
        start_repos(&self.worktrees(device), &project, &isolates_in)
    }

    /// The worktrees of the repo `worktree` (its id on `device`) is of, as the worktree menu lists
    /// them (`repo_worktrees`).
    pub fn repo_worktrees(&self, device: String, worktree: String) -> RepoWorktrees {
        let of = self.client.with_feeds(|feeds| repo_around(feeds, &device, &worktree));
        repo_worktrees(&of.iter().collect::<Vec<_>>())
    }

    /// Where a session starts in a repo on `device` unless you pick its worktree, at a place that
    /// isolates a session in `isolates_in`; with `new_worktree`, the checkout a new one is made
    /// from (`start_worktree_in`).
    pub fn start_worktree_in(&self, device: String, project: String, repo: String, new_worktree: bool, isolates_in: Vec<String>) -> Option<Worktree> {
        let all = self.worktrees(device);
        start_worktree_in(&repo_of(&all, &project, &repo), &all, new_worktree, &isolates_in).cloned()
    }

    /// The checkout a new worktree is made from for a start in `worktree` (its id on `device`),
    /// whichever of its repo's that is (`made_from`).
    pub fn new_worktree_from(&self, device: String, worktree: String) -> Option<Worktree> {
        let of = self.client.with_feeds(|feeds| repo_around(feeds, &device, &worktree));
        made_from(&of.iter().collect::<Vec<_>>()).cloned()
    }

    /// The repo of `worktree` (its id on the Mac `from`) as the Mac `onto` has it, for a start
    /// moved to that Mac (`repo_on_mac`).
    pub fn repo_on(&self, from: String, worktree: String, onto: String) -> Option<RepoThere> {
        self.client.with_feeds(|feeds| repo_on_mac(feeds, &from, &worktree, &onto))
    }

    /// Where a session that improves Codealong itself starts (`improve_target_of`): Codealong's
    /// own source on a connected Mac first. None when no Mac marks one.
    pub fn improve_target(&self) -> Option<ImproveTarget> {
        let online: Vec<String> = self.snapshot().devices.into_iter().filter(|d| d.online).map(|d| d.key).collect();
        self.client.with_feeds(|feeds| improve_target_of(&all_worktrees(feeds), &online))
    }

    /// What `device` can start, asked of it.
    pub fn start_choices(&self, device: String) -> Result<StartChoices, CoreError> {
        let mut o = self.client.start_options(&device)?;
        // One built between releases can offer modes that its release's number says it takes none of.
        if !resume_mode::takes(&self.client, &device) {
            o.accounts.iter_mut().flat_map(|a| &mut a.places).for_each(|p| p.modes = None);
        }
        Ok(start_choices(o))
    }

    /// Starts a session on `device` in `worktree` (its id there), on `account`, at `place`; with
    /// `new_worktree`, its harness makes a worktree of its own for it from that one's repo; with
    /// `incognito`, it's kept apart from your other sessions, or isn't started where it can't be.
    #[allow(clippy::too_many_arguments)]
    pub fn start_session(&self, device: String, worktree: String, account: String, place: String, prompt: String, model: Option<String>, effort: Option<String>, new_worktree: bool, incognito: bool) -> Result<StartedSession, CoreError> {
        if let Some(why) = self.client.devices().iter().find(|d| incognito && (d.key == device || d.short == device)).and_then(not_apart) {
            return Err(CoreError::Failed(why));
        }
        let place = api::Place::from_word(&place).ok_or_else(|| CoreError::Failed(format!("{place} isn't a place a session can start.")))?;
        let takes = place_takes_model(place, false);
        let spec = api::StartSpec { lane_id: worktree, account, place, prompt, model: model.filter(|_| takes), effort: effort.filter(|_| takes), worktree: new_worktree, todos: Vec::new(), from: None, helper: false, report: false, incognito, picked_by: None };
        let started = self.client.start_session(&device, &spec)?;
        let short = device.get(..10).unwrap_or(&device);
        Ok(StartedSession { key: started.key.map(|k| remote_key(short, &k)), message: started.message })
    }

    /// Forks a session into a copy that goes on without a window on its Mac, on `prompt` when
    /// there's one. Macs before 2026-09-30 refuse it.
    pub fn fork(&self, key: String, prompt: String) -> Result<StartedSession, CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        let started = self.client.fork(device, own, &prompt)?;
        Ok(StartedSession { key: started.key.map(|k| remote_key(device, &k)), message: started.message })
    }

    /// What Mark as done asks first about a session whose helpers' work isn't over, as the Mac's
    /// windows ask it (menus.ts `doneHelpers`, DoneHelpers.tsx): those helpers, and what each
    /// answer does, its answers worked out as they're shown. None where there are none; for a Mac
    /// from before it could be told (`DONE_HELPERS_SINCE`), which goes its own way with them; and
    /// for one with remote control off, which marks nothing done for the phone (it's archived
    /// instead, its helpers left as they are).
    /// With `clean_up` it's Archive's, and titled so: what it removes now differs from Mark as done.
    pub fn done_helpers(&self, key: String, clean_up: bool) -> Option<DoneHelpersAsk> {
        let (device, own) = split_remote(&key)?;
        self.client.with_feeds(|feeds| {
            let (d, replica) = feeds.iter().find(|(d, _)| d.short == device || d.key == device)?;
            if !d.remote_control || !builds_since(&d.app, DONE_HELPERS_SINCE) {
                return None;
            }
            let title = replica.lanes.iter().flat_map(|l| l.sessions.iter()).find(|s| s.key == own && s.visitor.is_none())?.title.clone();
            done_helpers_ask(&title, &unfinished_helpers(&replica.lanes, own), &replica.lanes, &d.short, clean_up)
        })
    }

    /// Done with a session (Mark as done): it ends as far as its Mac can end it (its terminal tab
    /// closes, its background job stops) and is marked seen and archived there. Work under way
    /// holds it (`done` false) unless `stop` ends that too. Its helpers go as `helpers` says, where
    /// Mark as done asked about them (`done_helpers`); without it, as its Mac goes by itself, which
    /// makes those whose work isn't over yours. A Mac that won't do it (remote control off, or a
    /// Codealong from before it) still has it marked seen and archived, as the Mac's own windows
    /// do (actions.rs `done_anyway`), and the message says why it's still open there.
    /// With `clean_up` it's Archive, as the Mac's own Archive asks it (menus/done.ts
    /// `finishSession`): it ends alike, and the worktree made for it goes now rather than in a few
    /// days, so it's Archived rather than Done. A Mac before 0.54 would mark it done, keeping that
    /// (`archive_ends`): there it's archived as before, and nothing else is done to it.
    pub fn done(&self, key: String, stop: bool, helpers: Option<HelpersAnswer>, clean_up: bool) -> Result<DoneOutcome, CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        if clean_up && !self.archive_ends(key.clone()) {
            self.client.archive(device, own, true)?;
            return Ok(DoneOutcome { done: true, message: String::new(), noted: false });
        }
        // Past here, Mark as done, or Archive asked as the Mac's own asks it.
        // Its Mac's own keys for them, as they were when asked: one that came since isn't named.
        let theirs = |keys: &[String]| -> Vec<String> { keys.iter().filter_map(|k| split_remote(k).filter(|(d, _)| *d == device).map(|(_, k)| k.to_string())).collect() };
        let (end_helpers, keep_helpers) = helpers.as_ref().map(|a| (theirs(&a.end), theirs(&a.keep))).unwrap_or_default();
        let chose = !end_helpers.is_empty() || !keep_helpers.is_empty();
        // A Mac that came back on an older Codealong while you answered would go its own way with
        // its helpers, a helper you chose to keep stopped with `stop`: nothing's done, and it's
        // asked again.
        let (older, mac) = self.client.with_feeds(|feeds| {
            let d = feeds.iter().map(|(d, _)| d).find(|d| d.short == device || d.key == device);
            (d.is_some_and(|d| !builds_since(&d.app, DONE_HELPERS_SINCE)), d.map_or_else(|| "its Mac".to_string(), |d| d.name.clone()))
        });
        if chose && older {
            return Err(CoreError::Failed(format!("Codealong on {mac} is from before it could be told what becomes of a session\u{2019}s helpers now, so nothing was done: update it there to choose, as marked done from an older one its helpers go its own way.")));
        }
        let asked = done_params(own, stop, end_helpers, keep_helpers, clean_up);
        let done = serde_json::to_value(asked).map_err(|e| e.to_string()).and_then(|p| self.client.ask(device, api::SESSION_DONE, p, DONE_WAIT)).and_then(|v| serde_json::from_value::<api::Done>(v).map_err(|e| e.to_string()));
        let why = match done {
            Ok(d) => return Ok(DoneOutcome { done: d.done, message: d.message, noted: d.noted }),
            Err(why) => why,
        };
        // Only where it won't end it does it go on as the Mac's windows do: any other failure (its
        // stop failed, no answer in time) leaves it as it is, rather than archive work still under
        // way.
        if !done_refused(&why) {
            return Err(CoreError::Failed(why));
        }
        // Not reached at all, it may still have heard Done before it went: what was chosen for its
        // helpers is said to be unknown either way.
        let unheard = |why: &str| CoreError::Failed(if chose { format!("{why} It may not have heard what you chose for its helpers.") } else { why.to_string() });
        self.client.mark_seen(device, &[own.to_string()]).map_err(|_| unheard(&why))?;
        self.client.archive(device, own, true).map_err(|_| unheard(&why))?;
        let (title, live, mac) = self.client.with_feeds(|feeds| {
            feeds
                .iter()
                .find(|(d, _)| d.short == device || d.key == device)
                .and_then(|(d, r)| r.lanes.iter().flat_map(|l| l.sessions.iter()).find(|s| s.key == own).map(|s| (s.title.clone(), s.live, d.name.clone())))
                .unwrap_or_else(|| (String::new(), true, "its Mac".into()))
        });
        let mut out = done_anyway(&title, live, &mac, &why);
        // Refused, or not answered in time (it may have gone through), what you chose for its
        // helpers may not have reached them: worth saying, though it's archived.
        if chose {
            out.message = format!("{} It may not have heard what you chose for its helpers.", out.message);
            out.noted = true;
        }
        Ok(out)
    }

    /// Whether a session's Mac ends it as it's archived, as Mark as done does, and removes the
    /// worktree made for it now (`params::Done::clean_up`, 0.54): then Archive here holds on work
    /// under way and asks about its helpers as Mark as done does. A Mac before it only archives it.
    pub fn archive_ends(&self, key: String) -> bool {
        let Some((device, _)) = split_remote(&key) else { return false };
        self.client.with_feeds(|feeds| feeds.iter().any(|(d, _)| (d.short == device || d.key == device) && archives_by_ending(&d.app)))
    }

    /// Names a session on the Mac it's on, where its harness keeps its name. Macs before
    /// 2026-09-30 refuse it.
    pub fn rename(&self, key: String, name: String) -> Result<(), CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        Ok(self.client.rename(device, own, name.trim())?)
    }

    /// What a session's reply box says before you write: who it goes to and how it gets there
    /// (`way`, as its Mac said); for one that isn't running, where it goes on (`resume_place`,
    /// with `behind` for a terminal behind the Mac's windows).
    pub fn reply_placeholder(&self, key: String, way: Option<Way>, resume_place: Option<String>, behind: bool) -> ReplyPlaceholder {
        let unknown = || ReplyPlaceholder { short: "Reply".into(), full: "Reply".into() };
        let Some((device, own)) = split_remote(&key) else { return unknown() };
        let resuming = resume_place.as_deref().and_then(api::Place::from_word).map(|p| (p, behind));
        self.client.with_feeds(|feeds| {
            let archive = self.kept_archive();
            let session = mac_sessions(feeds, &archive, device).into_iter().find(|s| s.key == own);
            let held_turn = feeds.iter().any(|(d, _)| (d.short == device || d.key == device) && builds_since(&d.app, HELD_TURN_SINCE));
            session.map_or_else(unknown, |s| ReplyPlaceholder { short: reply_to(s), full: placeholder(s, way.as_ref(), resuming, held_turn) })
        })
    }
}

/// A model as people say it (start.ts `modelName`): its account's label for it where it lists
/// it, else Claude's own ids spelled out (`claude-opus-5-5` is Opus 5.5), else as its harness
/// names it.
#[uniffi::export]
pub fn model_name(model: String, models: Vec<StartModel>) -> String {
    if let Some(known) = models.iter().find(|m| m.id == model) {
        let label = known.label.split(':').next().unwrap_or(&known.label);
        return label.strip_suffix(" (1M context)").map_or_else(|| label.to_string(), |l| format!("{l} 1M"));
    }
    let lower = model.to_lowercase();
    let (base, long) = match lower.strip_suffix("[1m]") {
        Some(b) => (&model[..b.len()], true),
        None => (model.as_str(), false),
    };
    let parts: Vec<&str> = base.split('-').collect();
    let digits = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_digit());
    let name = match parts.as_slice() {
        // claude-<family>-<major>[-<minor>][-<date>]
        ["claude", family, major, rest @ ..] if !family.is_empty() && family.chars().all(|c| c.is_ascii_alphabetic()) && digits(major, 3) => {
            // A date after the version names a snapshot of it, which reads as the version.
            let date = |d: &str| d.len() == 8 && digits(d, 8);
            let minor = match rest {
                [] => None,
                [d] if date(d) => None,
                [m] if digits(m, 2) => Some(*m),
                [m, d] if digits(m, 2) && date(d) => Some(*m),
                _ => return format!("{base}{}", if long { " 1M" } else { "" }),
            };
            let mut f = family.chars();
            let family: String = f.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(f).collect();
            format!("{family} {major}{}", minor.map(|m| format!(".{m}")).unwrap_or_default())
        }
        _ => base.to_string(),
    };
    if long { format!("{name} 1M") } else { name }
}

/// How long Mark as done and Archive are given, as the Mac gives them asked from another (actions.rs
/// `SESSION_DONE`'s `wait`): removing a worktree its harness made can take most of a minute, and
/// Archive removes one at once.
const DONE_WAIT: Duration = Duration::from_secs(300);

/// The first Codealong that can be told what becomes of a session's helpers as it's marked done
/// (`params::Done::end_helpers`, 0.25.0): an older one ignores that and goes its own way, so
/// nothing is asked of you for it.
const DONE_HELPERS_SINCE: (u32, u32, u32) = (0, 25, 0);

/// The first build whose Mac keeps what you wrote to a bot's session out of the bot's conversation
/// while its harness holds it, noting it there once it goes (bots/voice.rs `note_queued`,
/// 3ed049a0): one before notes it at once, so listing it as queued too would show it twice.
pub(crate) const BOT_QUEUE_SINCE: (u32, u32, u32) = (0, 50, 0);
/// The first build whose Mac keeps Done apart from Archived (`Session::done`, 572edf7d): Mark as
/// done keeps what was made for a session a few days, and Archive ends it as Mark as done does and
/// cleans that up at once (`params::Done::clean_up`). One before marks done what's asked with
/// `clean_up`, keeping its worktree, so Archive there archives it as before (`Core::done`).
const DONE_KEPT_SINCE: (u32, u32, u32) = (0, 54, 0);
/// The first build whose Mac answers `session-sent-file` for a picture a reply shows, by its path
/// (`proto::SENT_PICTURES`, 2026-12-15).
const SENT_PICTURES_SINCE: (u32, u32, u32) = (0, 53, 0);
/// The first build whose Rename on a bot's session names the bot too (990214d55).
const BOT_NAMED_SINCE: (u32, u32, u32) = (0, 60, 0);

/// The first build whose Mac holds a switch made mid-turn in a session Codealong runs (c05baf18).
const QUEUES_SWITCHES_SINCE: (u32, u32, u32) = (0, 32, 0);

/// The first build whose Mac switches the model or effort of a session Codealong runs while it
/// isn't running, picking it up again in its agent to (7c747d0a).
const SWITCHES_STOPPED_SINCE: (u32, u32, u32) = (0, 33, 0);

/// The first build whose Mac snoozes a session until its account has room again
/// (`params::Snooze::room`, `Session::snoozed_for_room`; 9ba22bfb). One before snoozes it until
/// the latest time, a month for a limit that says no time, so it's offered only from this one.
const ROOM_SNOOZE_SINCE: (u32, u32, u32) = (0, 34, 0);

/// The first build whose Mac snoozes until something happens besides its account having room (its
/// PR's checks finishing, activity on its PR, its turn ending: `params::Snooze::wake`; e8f8b86f),
/// which its own Snooze menus offer first as Auto snooze. One before reads such a snooze as until
/// its time, so Auto snooze is offered only from this one.
const AUTO_SNOOZE_SINCE: (u32, u32, u32) = (0, 38, 0);

/// The first release whose Mac keeps a bot's snooze on the bot, from one session of it to the next
/// (engine/seen.rs `on_snooze`, a8b429da9): one before keeps it on the session, which a bot that keeps
/// watch over a project may leave for another before the snooze is over, so its own menu offers none.
const BOT_SNOOZE_SINCE: (u32, u32, u32) = (0, 68, 0);

/// Whether `s`, on a Mac of build `app`, can be snoozed (`SessionRow::snoozes`).
fn snoozes(s: &Session, app: &str) -> bool {
    !s.archived && (s.orchestrator.is_none() || (s.bot.is_some() && builds_since(app, BOT_SNOOZE_SINCE)))
}

/// The first release whose Mac keeps a session it's asked to start incognito apart from the others
/// (`StartSpec::incognito`, aac587f05): one before takes no notice of that and starts it as any other.
const INCOGNITO_SINCE: (u32, u32, u32) = (0, 68, 0);

/// Why a session started on `d` can't be kept apart from your others (`DeviceRow::not_apart`).
fn not_apart(d: &codealong_peer::client::Device) -> Option<String> {
    (!builds_since(&d.app, INCOGNITO_SINCE)).then(|| format!("Codealong on {} can\u{2019}t keep a session apart yet: update it there, or turn Incognito off.", d.name))
}

/// The first build whose Mac moves or hands off a session of any harness to another account,
/// another provider's included, so a usage limit's stop says who has room whatever its harness
/// (daf8b3b1).
const MOVES_ANY_SINCE: (u32, u32, u32) = (0, 33, 0);

/// The first build whose Mac says which copy a moved session goes on as (`Session::moved_to`,
/// 49db1e20), which the Mac's Moved to chips go by alone from 0.36 (441f49cb), so a handoff with
/// the original kept open shows none. One before says nothing of it, so moves are read from
/// lineage for it, as its own windows read them.
const MOVED_TO_SINCE: (u32, u32, u32) = (0, 35, 0);

/// The first Codealong that sends a message to a session it runs whose turn is over but held open
/// for the agents it left running in the background into that turn at once, rather than holding
/// it until they end (send.rs, acp.rs `steer_into`, c6cfacf7).
const HELD_TURN_SINCE: (u32, u32, u32) = (0, 46, 0);

/// The first Codealong whose Carry on goes on with a session it runs that was cut off, in
/// Codealong, when it's resumed there with nothing to say (start.rs `carry_on_hosted`, 92ee6fd8):
/// one before has no Carry on for those.
const CARRIES_ON_SINCE: (u32, u32, u32) = (0, 41, 0);

/// The peer crate's `feed::READS` from which a feed kept here has `Session::moved_to`: one a build
/// before read whole lost it, until its Mac sends it whole again.
const MOVED_TO_READS: u32 = 34;

/// The first build that takes `api::SESSION_ACCEPT_ALL`: one before doesn't know it.
const ACCEPT_ALL_SINCE: (u32, u32, u32) = (0, 63, 0);

/// The first build that takes an archived session out of the archive as you call it or have it
/// listen: one before calls or hears for none.
const TALKS_ARCHIVED_SINCE: (u32, u32, u32) = (0, 64, 0);

/// Whether `s`, on a Mac of build `app` that shares `bots`, can be called (`SessionRow::calls`). One
/// archived that went on as another stays there, and so does one a bot has gone on from, which can say
/// nothing of the bot itself: its Mac refuses both (call.rs `called_in`, actions/device.rs
/// `unarchive_to_listen_with`).
fn talks(s: &Session, app: &str, bots: &[codealong_peer::api::BotCard]) -> bool {
    let gone_on = || bots.iter().any(|b| b.kept.as_deref() == Some(&s.key) || b.past.iter().any(|p| p.key == s.key));
    !s.archived || (builds_since(app, TALKS_ARCHIVED_SINCE) && s.moved_to.is_none() && s.bot.is_none() && !gone_on())
}

/// Whether Accept all can be turned on or off for `s`, on a Mac of build `app`
/// (`SessionRow::takes_accept_all`).
fn takes_accept_all(s: &Session, app: &str) -> bool {
    s.hosted && !s.bot.as_ref().is_some_and(|b| b.asks_first) && builds_since(app, ACCEPT_ALL_SINCE)
}

/// Whether a device's Codealong (`Device::app`, "0.25.0") is `since` or newer; one that doesn't
/// say a version isn't.
fn builds_since(app: &str, since: (u32, u32, u32)) -> bool {
    let mut parts = app.trim().trim_start_matches('v').split(['.', '-', '+']).map(|p| p.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(a), Some(b), c) => (a, b, c.unwrap_or(0)) >= since,
        _ => false,
    }
}

/// What Mark as done asks about a session's helpers whose work isn't over (DoneHelpers.tsx).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct DoneHelpersAsk {
    /// "Mark “Fix the parser” as done?"
    pub title: String,
    /// How many helpers, and what each answer does.
    pub lede: String,
    pub helpers: Vec<UnfinishedHelper>,
    /// The answer that makes them sessions of your own, which go on in your lists, their turns
    /// waiting on you: "Make it my own", "Make them my own". The one a plain yes picks.
    pub keep: String,
    /// The answer that ends them with it, their work stopped: "End it", "End them".
    pub end: String,
    /// What each answer sends, worked out as it's asked (menus.ts `helpersChosen`), so a helper
    /// that comes while it's up is left to its Mac, which makes it yours.
    pub keeping: HelpersAnswer,
    pub ending: HelpersAnswer,
}

/// A helper whose work isn't over, as Mark as done lists it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct UnfinishedHelper {
    /// `@<device>:<key>`, as `HelpersAnswer::shown` names it back.
    pub key: String,
    pub title: String,
    /// Where it stands, and its account, with live times: "working for {for:<ms>} · codex".
    pub stands: String,
}

/// What Mark as done sends for a session's helpers, by their keys here (`@<device>:<key>`): those
/// to end with it, their work stopped, and those to make your own (`params::Done::end_helpers`,
/// `keep_helpers`).
#[derive(uniffi::Record, Clone, Debug, Default, PartialEq)]
pub struct HelpersAnswer {
    pub end: Vec<String>,
    pub keep: Vec<String>,
}

/// The helpers of `key` whose work isn't over (`Session::unfinished`), at any depth (the helpers
/// those started too), each once, as the Mac lists them (menus.ts `unfinishedHelpers`): not where
/// one visits another worktree, nor an archived one.
fn unfinished_helpers<'a>(lanes: &'a [Lane], key: &str) -> Vec<&'a Session> {
    let all: Vec<&Session> = lanes.iter().flat_map(|l| l.sessions.iter()).filter(|s| s.visitor.is_none() && !s.archived).collect();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::from([key]);
    let mut parents: std::collections::VecDeque<&str> = std::collections::VecDeque::from([key]);
    let mut out = Vec::new();
    while let Some(parent) = parents.pop_front() {
        for h in &all {
            if h.helper.as_ref().and_then(|x| x.parent.as_deref()) != Some(parent) || !seen.insert(h.key.as_str()) {
                continue;
            }
            if h.unfinished() {
                out.push(*h);
            }
            parents.push_back(h.key.as_str());
        }
    }
    out
}

/// What you chose for the helpers shown, by their keys on their Mac, as (`end_helpers`,
/// `keep_helpers`) (menus.ts `helpersChosen`): to end, those and the helpers they started in turn,
/// at any depth, since their work was for those and the Mac would otherwise make the unfinished
/// ones yours as they end; or to keep, those shown.
fn helpers_chosen(lanes: &[Lane], shown: &[String], end: bool) -> (Vec<String>, Vec<String>) {
    if !end {
        return (Vec::new(), shown.to_vec());
    }
    let all: Vec<&Session> = lanes.iter().flat_map(|l| l.sessions.iter()).filter(|s| s.visitor.is_none() && !s.archived).collect();
    let mut keys = shown.to_vec();
    let mut i = 0;
    while i < keys.len() {
        for h in &all {
            if h.helper.as_ref().and_then(|x| x.parent.as_deref()) == Some(keys[i].as_str()) && !keys.contains(&h.key) {
                keys.push(h.key.clone());
            }
        }
        i += 1;
    }
    (keys, Vec::new())
}

/// Where a helper whose work isn't over stands, as the Mac's dialog says it (DoneHelpers.tsx
/// `standsWords`, lanes.ts `helperStands`), with live times, and its account.
fn helper_stands(h: &Session) -> String {
    let since = h.status_since.unwrap_or(h.last_activity);
    let stands = match h.status {
        PeerStatus::Working => format!("working for {{for:{since}}}"),
        PeerStatus::Needs => format!("waits on you, {{ago:{since}}}"),
        PeerStatus::Error => format!("stopped with an error {{ago:{since}}}"),
        _ if h.background.is_some() => "left a command running in the background".to_string(),
        _ if !h.agents.is_empty() => "left agents running in the background".to_string(),
        // A command you ran for it, which the Mac's dialog says as agents.
        _ if h.running.as_ref().is_some_and(|r| r.yours) => "a command you ran for it still runs".to_string(),
        _ => "left agents running in the background".to_string(),
    };
    format!("{stands} \u{b7} {}", h.account)
}

/// What Mark as done asks about `helpers` of the session titled `title` on the Mac `short`, whose
/// worktrees are `lanes` (DoneHelpers.tsx `doneHelpersWords`); none with none.
fn done_helpers_ask(title: &str, helpers: &[&Session], lanes: &[Lane], short: &str, clean_up: bool) -> Option<DoneHelpersAsk> {
    if helpers.is_empty() {
        return None;
    }
    let shown: Vec<String> = helpers.iter().map(|h| h.key.clone()).collect();
    let here = |keys: Vec<String>| -> Vec<String> { keys.iter().map(|k| remote_key(short, k)).collect() };
    let answer = |end: bool| {
        let (end, keep) = helpers_chosen(lanes, &shown, end);
        HelpersAnswer { end: here(end), keep: here(keep) }
    };
    let one = helpers.len() == 1;
    let them = if one { "it" } else { "them" };
    let count = if one { "a helper".to_string() } else { format!("{} helpers", helpers.len()) };
    Some(DoneHelpersAsk {
        title: if clean_up { format!("Archive \u{201c}{title}\u{201d}?") } else { format!("Mark \u{201c}{title}\u{201d} as done?") },
        lede: format!("\u{201c}{title}\u{201d} has {count} whose work isn\u{2019}t over. Make {them} your own to go on with {them} in your lists, or end {them} too: a turn under way stops, and a question waiting on you goes unanswered."),
        helpers: helpers.iter().map(|h| UnfinishedHelper { key: remote_key(short, &h.key), title: h.title.clone(), stands: helper_stands(h) }).collect(),
        keep: format!("Make {them} my own"),
        end: format!("End {them}"),
        keeping: answer(false),
        ending: answer(true),
    })
}

/// What being done with a session came to.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct DoneOutcome {
    /// It was marked seen and archived. False when work under way held it, which `message` says:
    /// asked again with `stop`, that ends too.
    pub done: bool,
    /// One sentence: what ended, or what's under way.
    pub message: String,
    /// Something didn't go as asked (its terminal left open, say), worth saying though it left
    /// the list.
    pub noted: bool,
}

/// Whether a Mac's answer to Mark as done (or Archive) is that it won't end the session: Codealong
/// there is from before it could be asked to, or has remote control off. Only then is the session
/// still marked seen and archived there (`done_anyway`), as the Mac's windows go on (actions/
/// done.rs `done_anyway`, which goes by the same words); not on a failure of its own, such as a
/// stop that didn't, or quoting the words for another request.
/// Whether a Mac of build `app` ends a session it archives, as Mark as done does, and cleans up
/// what was made for it now (`params::Done::clean_up`): Archive asks it `session-done` with
/// `clean_up` there, and only `session-archive` of one before, which would mark it done.
fn archives_by_ending(app: &str) -> bool {
    builds_since(app, DONE_KEPT_SINCE)
}

/// What Mark as done, or with `clean_up` Archive, asks the Mac (`api::SESSION_DONE`).
fn done_params(own: &str, stop: bool, end_helpers: Vec<String>, keep_helpers: Vec<String>, clean_up: bool) -> params::Done {
    params::Done { key: own.into(), stop, end_helpers, keep_helpers, clean_up, ..Default::default() }
}

fn done_refused(why: &str) -> bool {
    why == format!("Codealong on this device doesn't know how to {} yet; update it here.", api::SESSION_DONE) || why.starts_with("Remote control is off on ")
}

/// Done with a session on a Mac that won't end it (`why`): it's been marked seen and archived
/// there, and the rest is left as it is. For one that isn't running, that's all Done would do.
fn done_anyway(title: &str, live: bool, mac: &str, why: &str) -> DoneOutcome {
    if !live {
        return DoneOutcome { done: true, message: format!("Done with \u{201c}{title}\u{201d}: it\u{2019}s archived."), noted: false };
    }
    let why = if why.contains("doesn't know how to") { format!("Codealong there is from before it could be asked to close it: update it on {mac}.") } else { why.to_string() };
    DoneOutcome { done: true, message: format!("Done with \u{201c}{title}\u{201d}: it\u{2019}s archived, but still open on {mac}. {why}"), noted: true }
}

/// The effort a start on `account` goes on unless one's picked, named as its level is
/// (`StartAccount::default_effort`), with `model` picked (None for the one it starts on unless you
/// pick one): only for the model it starts on unless you pick one. Another can go on another:
/// what the harness's own settings say can differ by model (Claude Code's `modelSettings`), and a
/// model that doesn't take a level starts on the nearest it does (the Mac's `effort_for`: Codex's
/// Ultra is Max on a model whose highest is Max).
///
/// Where Codealong's settings set it (`account`, `harness`), Codealong starts any model on it, so
/// it's said for the model picked too; and where that model takes fewer levels than its account,
/// as the nearest it takes, which it then goes on (the Mac's start.ts `defaultEffortForModel`,
/// since 0.50). Where the harness's own settings set it, it's said only for the model it starts on
/// unless you pick one, and only where that takes it: those leave it to the harness.
#[uniffi::export]
pub fn default_effort_for(account: StartAccount, model: Option<String>) -> Option<String> {
    let other = model.as_ref().is_some_and(|m| account.default_model.as_deref() != Some(m.as_str()));
    let ours = matches!(account.default_effort_from.as_deref(), Some("account" | "harness"));
    // A Mac before 2026-12-06 names no default.
    let Some(level) = account.default_effort_level.as_deref().map(str::trim).filter(|l| !l.is_empty()) else { return account.default_effort.filter(|_| !other) };
    if other && !ours {
        return None;
    }
    let taken = efforts_for(account.clone(), model, None);
    if taken.iter().any(|e| e.id == level) {
        return effort_label(&account.efforts, Some(level));
    }
    ours.then(|| nearest_effort(&account.efforts, &taken, level)).flatten().map(|id| effort_label(&account.efforts, Some(&id)).unwrap_or(id))
}

/// The effort levels a start or a switch on `account` offers on `model` (None for the one it starts
/// on unless you pick one): its account's, but for a model that takes fewer, as its Mac lists them,
/// those it takes, and `keep` (the level a session is on) where its account has it; all of them
/// where that would leave none (the Mac's start.ts `effortsForModel`).
#[uniffi::export]
pub fn efforts_for(account: StartAccount, model: Option<String>, keep: Option<String>) -> Vec<StartModel> {
    let model = model.or(account.default_model.clone());
    let taken = model.and_then(|m| account.models.iter().find(|o| o.id == m)).map(|m| m.efforts.clone()).unwrap_or_default();
    if taken.is_empty() {
        return account.efforts;
    }
    let narrowed: Vec<StartModel> = account.efforts.iter().filter(|e| taken.contains(&e.id) || keep.as_deref() == Some(e.id.as_str())).cloned().collect();
    if narrowed.is_empty() { account.efforts } else { narrowed }
}

/// The effort levels a running session on `account` can be switched to: those of the model it's
/// on (`efforts_for`, with the level it's on), and all its account's where its Mac doesn't say what
/// model that is, as the Mac's SessionAgent.tsx has them, rather than its account's default's.
#[uniffi::export]
pub fn session_efforts(account: StartAccount, model: Option<String>, keep: Option<String>) -> Vec<StartModel> {
    match model.filter(|m| !m.trim().is_empty()) {
        Some(m) => efforts_for(account, Some(m), keep),
        None => account.efforts,
    }
}

/// The level of `taken` nearest to `level` along `all` (lowest first): itself where taken, else the
/// nearest below, else the nearest above, as the Mac's engine goes on it (codex/models.rs
/// `nearest_effort`, start.ts `nearestEffort`); None for a level `all` doesn't list.
fn nearest_effort(all: &[StartModel], taken: &[StartModel], level: &str) -> Option<String> {
    let takes = |id: &str| taken.iter().any(|e| e.id == id);
    if takes(level) {
        return Some(level.to_string());
    }
    let at = all.iter().position(|e| e.id == level)?;
    all[..at].iter().rev().chain(all[at + 1..].iter()).find(|e| takes(&e.id)).map(|e| e.id.clone())
}

/// An effort level as a line says what a session goes on with: "Persistent" (Codex's mode, which
/// isn't a depth of reasoning), else "<level> effort" (the Mac's start.ts `effortPhrase`).
#[uniffi::export]
pub fn effort_phrase(word: String) -> String {
    if word.eq_ignore_ascii_case("persistent") { "Persistent".to_string() } else { format!("{word} effort") }
}

/// The model a session goes on with when it's resumed at `place` (by its id) with `picked` picked:
/// that, else in Codealong the one it was on (`session_model`), which Codealong keeps, else its
/// account's default (the Mac's start.ts `startChoice` with `sessionModel`, since 0.50).
#[uniffi::export]
pub fn resume_model(account: StartAccount, place: Option<String>, picked: Option<String>, session_model: Option<String>) -> Option<String> {
    picked.or_else(|| session_model.filter(|m| place.as_deref() == Some("codealong") && !m.trim().is_empty())).or(account.default_model)
}

/// An effort level as it's named among `efforts` ("xhigh" is "Extra"), else as written (the Mac's
/// start.ts `effortLabel`); None for none.
fn effort_label(efforts: &[StartModel], id: Option<&str>) -> Option<String> {
    let id = id.map(str::trim).filter(|l| !l.is_empty())?;
    Some(efforts.iter().find(|e| e.id == id).map_or_else(|| id.to_string(), |e| e.label.clone()))
}

/// What a Mac can start, as the phone offers it.
fn start_choices(o: api::StartOptions) -> StartChoices {
    let listed = |m: &[api::ModelOption]| -> Vec<StartModel> { m.iter().map(|m| StartModel { id: m.id.clone(), label: m.label.clone(), efforts: m.efforts.clone() }).collect() };
    let (claude, claude_efforts) = (listed(&o.claude_models), listed(&o.claude_efforts));
    let accounts = o
        .accounts
        .iter()
        .map(|a| {
            // Macs before the models were listed for each account list Claude Code's alone, and
            // make a new worktree only for it.
            let older = a.models.is_empty() && a.harness == Harness::Claude;
            let place = |p: api::Place, starts: bool| {
                let tree = new_worktree_by(a, a.worktree || older, p).filter(|_| starts);
                a.places.iter().find(|o| o.place == p).map(|o| StartPlace {
                    id: p.word().to_string(),
                    label: o.label.clone(),
                    behind: o.behind,
                    isolates_in: o.isolates_in.clone(),
                    new_worktree_by: tree,
                    takes_model: place_takes_model(p, !starts),
                    note: place_note(p, o.behind, !starts),
                    modes: o.modes.as_ref().filter(|_| !starts).map(ResumeModes::from),
                })
            };
            let efforts = if a.efforts.is_empty() && a.harness == Harness::Claude { claude_efforts.clone() } else { listed(&a.efforts) };
            StartAccount {
                name: a.name.clone(),
                harness: a.harness.word().to_string(),
                places: a.places.iter().filter_map(|o| place(o.place, true)).collect(),
                place: start_place(a, &a.places.iter().map(|o| o.place).collect::<Vec<_>>()),
                unavailable: a.unavailable.clone(),
                default_model: a.default_model.clone(),
                default_effort: effort_label(&efforts, a.default_effort.as_deref()),
                default_effort_level: a.default_effort.clone(),
                default_effort_from: a.default_effort_from.clone(),
                preferred: a.preferred,
                models: if older { claude.clone() } else { listed(&a.models) },
                efforts,
                resumes: a.resumes.iter().filter_map(|p| place(*p, false)).collect(),
                resume: resume_place(a),
                switches_model: a.switches_model,
                switches_effort: a.switches_effort,
                switches_mid_turn: a.switches_mid_turn,
                switches_in_app: a.switches_in_app,
            }
        })
        .collect();
    StartChoices { accounts, models: claude }
}

/// What sending to a session that isn't running does, after "it isn't running, so" (start.ts
/// `resumeWords`). `app` is the terminal its Mac resumes it in.
fn resume_words(place: api::Place, app: &str, behind: bool) -> String {
    match place {
        api::Place::Background if behind => format!("this resumes it in {app}, behind its Mac\u{2019}s windows"),
        api::Place::Background => "this resumes it in the background".into(),
        api::Place::ClaudeApp => "the Claude app on its Mac opens it with this on the clipboard".into(),
        api::Place::CodexApp => "this goes on in the Codex app".into(),
        api::Place::Codealong => "Codealong runs it from now on".into(),
        api::Place::Terminal => format!("this resumes it in {app}"),
    }
}

/// What a session's reply box says before you write: the whole of it while the box is open, and
/// while it's folded to a line, only who a message goes to.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ReplyPlaceholder {
    /// "Send to claude", or "Answer claude" when its last reply asks you something.
    pub short: String,
    /// That, and how a message gets there (`placeholder`).
    pub full: String,
}

/// Who a reply goes to, as the reply box's words start.
fn reply_to(s: &Session) -> String {
    if s.asks { format!("Answer {}", s.account) } else { format!("Send to {}", s.account) }
}

/// What a session's reply box says before you write, as the Mac's does (SessionReply.tsx
/// `replyPlaceholder`): who it goes to, and how it gets there, as its Mac said (`way`), or, from
/// a Mac that doesn't say, as its state suggests. A session that isn't running goes on where
/// `resuming` says, else in a terminal.
fn placeholder(s: &Session, way: Option<&Way>, resuming: Option<(api::Place, bool)>, held_turn: bool) -> String {
    let to = reply_to(s);
    // A turn that ended on a reply asking you something is over: this starts the next one. So does
    // one that left only agents or a command running in the background, on a Mac that sends into a
    // turn its agent holds open for them (`held_turn`), unless messages already wait for it
    // (replyWays.ts `replyPlaceholder`).
    let after = s.status == PeerStatus::Working && !(held_turn && s.waits_in_background() && s.queued.is_empty());
    // Nor is one in a turn that waits only for you to allow a schedule's commands.
    let busy = after || (s.status == PeerStatus::Needs && s.need() != Some(Need::Reply) && !scheduled::only_schedule_asks(s));
    if s.hosted {
        return if busy { format!("{to}: it takes this after its current turn") } else { to };
    }
    // One working only on what its turn left in the background sits at its prompt: this starts a turn.
    let working = if s.status == PeerStatus::Working && !s.left_running() { ": it takes this in as it works" } else { "" };
    let off = "it isn\u{2019}t running, so";
    match way {
        Some(Way::Typed { app }) => format!("{to} via {app}{working}"),
        Some(Way::Background) => format!("{to} via its background job{working}"),
        Some(Way::Message) => format!("{to} as a message from Codealong{working}"),
        Some(Way::CodexApp) => format!("{to} via the Codex app{working}"),
        Some(Way::Opencode) => format!("{to} via OpenCode{working}"),
        Some(Way::Aside) => format!("{to} via Aside{working}"),
        Some(Way::Resume { app }) => {
            let (place, behind) = resuming.unwrap_or((api::Place::Terminal, false));
            format!("{to}: {off} {}", resume_words(place, app, behind))
        }
        Some(Way::ClaudeApp) => format!("{to}: {off} {}", resume_words(api::Place::ClaudeApp, "", false)),
        Some(Way::Antigravity) => format!("{to}: Antigravity on its Mac comes forward with this on the clipboard"),
        Some(Way::Cursor) => format!("{to}: Cursor on its Mac opens with this on the clipboard"),
        None if s.harness == Harness::Antigravity && s.surface == Surface::App => format!("{to}: Antigravity on its Mac comes forward with this on the clipboard"),
        None if s.harness == Harness::Cursor && s.surface == Surface::App => format!("{to}: Cursor on its Mac opens with this on the clipboard"),
        None if !s.live && s.harness == Harness::Claude && s.surface == Surface::App => format!("{to}: {off} {}", resume_words(api::Place::ClaudeApp, "", false)),
        None if !s.live && s.surface == Surface::Cli && matches!(s.harness, Harness::Claude | Harness::Codex | Harness::Antigravity) => format!("{to}: {off} this resumes it in a terminal"),
        None => format!("{to}{working}"),
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    pub(crate) fn row(key: &str, status: Status, since: i64, snoozed_until: Option<i64>, last_prompt_at: i64) -> SessionRow {
        SessionRow {
            key: key.into(),
            device: String::new(),
            device_name: String::new(),
            device_online: true,
            title: key.into(),
            headline: String::new(),
            detail: None,
            list_detail: None,
            status,
            stalled: false,
            harness: String::new(),
            account: String::new(),
            project: String::new(),
            repo: String::new(),
            worktree: String::new(),
            place: String::new(),
            place_across: String::new(),
            worktree_id: String::new(),
            pinned: None,
            branch: None,
            last_prompt_at,
            last_activity: since,
            status_since: Some(since),
            since,
            at_work: false,
            waits_on_helpers: false,
            hosted: false,
            section: section(status, snoozed_until, false),
            snoozed_until,
            snoozed_for_room: false,
            snoozed: false,
            snoozed_wake: None,
            started_at: None,
            live: true,
            in_app: false,
            answer_where: String::new(),
            send_why: String::new(),
            asks: false,
            pr: None,
            worktree_pr: None,
            prs: Vec::new(),
            row_prs: Vec::new(),
            prs_in_worktree: Vec::new(),
            seenable: false,
            unreadable: false,
            stoppable: false,
            steerable: false,
            model: None,
            effort: None,
            mode: None,
            modes: vec![], accepts_all: false, takes_accept_all: false,
            queued: vec![],
            unqueues: false,
            returned: vec![],
            queued_at: None,
            flagged: None,
            blocked: None,
            blocked_replies: None,
            incognito: false,
            cut_off: None,
            carries_on: false,
            mid_turn: false,
            remote_control: None,
            edits: false,
            fork: SessionFork::InBackground,
            rename: None,
            host_app: None,
            sides: false,
            origin: None,
            moved_to: None,
            goes_on_as: None,
            account_limit: None,
            peers: Vec::new(),
            chatter: None,
            queues_switches: false,
            switches_stopped: false,
            limit: None,
            api_error: None,
            signed_out: None,
            sign_in: None,
            quiet: false,
            quieted: false,
            unattended: false,
            helper_of: None,
            helpers: Vec::new(),
            headless: false,
            runs: None,
            suggestions: None,
            emblem: None,
            id: key.into(),
            archived: false,
            done: false,
            kept: None,
            done_after: None,
            arms_done: false,
            sends_done: false,
            raised: None,
            ahead: Vec::new(),
            out_of_line: false,
            paged_midturn: false,
            asked_midturn: false,
            calls: true,
            listens: true,
            clears_urgent: false,
            loud: false,
            can_be_loud: false,
            helps_an_agent: false,
            labels: vec![],
            agent_seen: None,
            side_answer: None,
            waits_on: None,
            works_on: false,
            background: None,
            input_asked: None,
            helper_waits: None,
            waits_elsewhere: false,
            orchestrator: None,
            snoozes: true,
            kept_by_orchestrator: false,
            bot: None,
            started_by: None,
            held_stamp: None,
            browser_tabs: vec![],
            aside: false,
            reading: false,
            finished: None,
            waits_finished: false,
            listening: false,
            at_a_prompt: false,
            schedule_asks: false,
            mark: Mark::Quiet,
            suggested_snooze: None,
        }
    }

    #[test]
    fn headless_runs_count_on_their_sessions_row_and_ones_without_one_are_listed() {
        let run = |key: &str, status: Status, from: Option<&str>| SessionRow {
            headless: true,
            unattended: status != Status::Needs,
            origin: from.map(|k| SessionOrigin { key: k.into(), title: None, words: "Started by another session".into() }),
            ..row(key, status, 0, None, 0)
        };
        let mut rows = vec![
            row("boss", Status::Working, 0, None, 0),
            run("a", Status::Working, Some("boss")),
            run("b", Status::Working, Some("boss")),
            run("c", Status::Idle, Some("boss")),
            run("asks", Status::Needs, Some("boss")),
            // A script in a terminal ran it, or its session isn't on any linked Mac's board.
            run("lone", Status::Working, None),
            run("gone", Status::Idle, Some("closed")),
        ];
        count_runs(&mut rows);
        let by = |k: &str| rows.iter().find(|r| r.key == k).unwrap().clone();
        assert_eq!(by("boss").runs.as_deref(), Some("4 runs, 2 at work, 1 waits on you"));
        assert!(by("a").unattended && by("c").unattended);
        assert!(!by("asks").unattended, "one that needs you waits on you");
        assert!(!by("lone").unattended && !by("gone").unattended, "listed as sessions of their own");
        assert_eq!(by("lone").runs, None);
    }

    #[test]
    fn runs_show_on_their_sessions_row_only_while_one_is_at_work_or_waits_on_you() {
        assert_eq!(runs_words(3, 0, 0), None, "every one done");
        assert_eq!(runs_words(1, 1, 0).as_deref(), Some("1 run, 1 at work"));
        assert_eq!(runs_words(3, 0, 2).as_deref(), Some("3 runs, 2 wait on you"));
        let run = |key: &str, status: Status| SessionRow {
            headless: true,
            unattended: true,
            origin: Some(SessionOrigin { key: "boss".into(), title: None, words: "Started by another session".into() }),
            ..row(key, status, 0, None, 0)
        };
        let mut rows = vec![row("boss", Status::Idle, 0, None, 0), run("a", Status::Idle), run("b", Status::Stopped)];
        count_runs(&mut rows);
        assert_eq!(rows[0].runs, None);
        // One waiting on its own reporting helpers is at work, as it's listed.
        let mut rows = vec![row("boss", Status::Idle, 0, None, 0), SessionRow { waits_on_helpers: true, ..run("a", Status::Idle) }];
        count_runs(&mut rows);
        assert_eq!(rows[0].runs.as_deref(), Some("1 run, 1 at work"));
    }

    #[test]
    fn a_row_calls_a_worktree_made_for_one_piece_of_work_by_its_repo() {
        use codealong_peer::model::{Origin, Reuse};
        let lane = |callsign: &str, origin: Origin, reuse: Option<Reuse>| Lane { callsign: callsign.into(), origin, reuse, ..Lane::new("/src/app-x", "Northwind", "app") };
        // One made for a piece of work goes by its repo, as its made-up name says little.
        let made = lane("brave-otter", Origin::ClaudeApp, None);
        assert_eq!(place_words(&made, "Northwind"), ("app".into(), "Northwind / app".into()));
        // A reusable one keeps its own name.
        let slot = lane("slot-2", Origin::Script, Some(Reuse::Free));
        assert_eq!(place_words(&slot, "Northwind"), ("slot-2".into(), "Northwind / slot-2".into()));
        // A main checkout is its repo, even while it's left for new work.
        let main = lane("app", Origin::Main, Some(Reuse::Free));
        assert_eq!(place_words(&main, "Northwind"), ("app".into(), "Northwind / app".into()));
        // A repo named as its project is said once, as the project.
        let named = Lane { repo: "northwind".into(), ..lane("brave-otter", Origin::ClaudeApp, None) };
        assert_eq!(place_words(&named, "Northwind"), ("northwind".into(), "Northwind".into()));
        assert_eq!(place_words(&made, ""), ("app".into(), "app".into()), "in no project");
        let accented = Lane { repo: "élan".into(), ..lane("brave-otter", Origin::ClaudeApp, None) };
        assert_eq!(place_words(&accented, "Élan").1, "Élan", "past ASCII too");
    }

    #[test]
    fn a_working_rows_time_is_how_long_it_has_worked_which_its_detail_doesnt_say_again() {
        assert_eq!(without_working_for(Some("{for:1700} \u{b7} running `yarn test`")).as_deref(), Some("running `yarn test`"));
        assert_eq!(without_working_for(Some("{for:1700}")), None);
        assert_eq!(without_working_for(Some("Stuck on `make` for {for:1700}")).as_deref(), Some("Stuck on `make` for {for:1700}"), "only the time it leads with");
        assert_eq!(without_working_for(Some("{for:soon} \u{b7} x")).as_deref(), Some("{for:soon} \u{b7} x"));

        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut lane = Lane::new("/src/app", "Northwind", "app");
        lane.callsign = "app".into();
        // A message sent while it works is a new ask, which its time counts from.
        let working = Session { status: PeerStatus::Working, status_since: Some(1_000), last_prompt_at: 5_000, last_activity: 9_000, detail: Some("{for:5000} \u{b7} running `yarn test`".into()), ..Session::new(Harness::Claude, "claude", "working") };
        let idle = Session { status: PeerStatus::Idle, status_since: Some(2_000), last_activity: 3_000, detail: Some("{for:5000} \u{b7} as it was".into()), ..Session::new(Harness::Claude, "claude", "idle") };
        lane.sessions = vec![working, idle];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac, &replica)]);
        let by = |k: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{k}"))).unwrap();
        assert_eq!((by("working").since, by("working").at_work, by("working").list_detail.as_deref()), (5_000, true, Some("running `yarn test`")));
        assert_eq!(by("working").detail.as_deref(), Some("{for:5000} \u{b7} running `yarn test`"), "kept whole where no time is beside it");
        assert_eq!((by("idle").since, by("idle").at_work, by("idle").list_detail.as_deref()), (2_000, false, Some("{for:5000} \u{b7} as it was")));
        assert_eq!((by("idle").place.as_str(), by("idle").place_across.as_str()), ("app", "Northwind / app"));
    }

    #[test]
    fn a_row_says_who_moved_it_to_the_top_what_its_agent_saw_and_what_answered_on_the_side() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{AgentSeen, Raised as Sent, SideAnswer as Answer};
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        let mine = Session { raised: Some(Sent { at: 5, ..Sent::default() }), ..Session::new(Harness::Claude, "claude", "mine") };
        let agents = Session { raised: Some(Sent { at: 6, agent: true, by: Some("claude:claude:boss".into()), by_title: Some("Orchestrator".into()), note: Some(" The deploy waits on it. ".into()), ..Sent::default() }), ..Session::new(Harness::Claude, "claude", "agents") };
        // One whose agent Codealong found no session for, or none its Mac lists still.
        let unnamed = Session { raised: Some(Sent { at: 6, agent: true, by: Some("claude:claude:gone".into()), note: Some(" ".into()), ..Sent::default() }), ..Session::new(Harness::Claude, "claude", "unnamed") };
        let compass = codealong_peer::model::Emblem { emoji: Some("\u{1f9ed}".into()), name: "compass".into(), ..Default::default() };
        let boss = Session { emblem: Some(compass), ..Session::new(Harness::Claude, "claude", "boss") };
        let seen = Session { agent_seen: Some(AgentSeen { at: 7, note: Some("Nothing new".into()) }), ..Session::new(Harness::Claude, "claude", "seen") };
        let side = Session { side_answer: Some(Answer { id: "1793-4".into(), open: true, at: 8 }), ..Session::new(Harness::Claude, "claude", "side") };
        lane.sessions = vec![mine, agents, unnamed, boss, seen, side];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac, &replica)]);
        let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(row("mine").raised.as_ref().map(|r| r.says.as_str()), Some("Moved to the top. It\u{2019}s first in every queue until you send it something or see its finished turn."));
        let up = row("agents").raised.clone().unwrap();
        assert_eq!((up.at, up.agent), (6, true));
        assert!(up.says.starts_with("Moved to the top by Orchestrator: The deploy waits on it. It\u{2019}s"), "{}", up.says);
        // An agent's is a comment of its: who, why, and its session to open. Yours is none.
        assert_eq!(row("mine").raised.as_ref().and_then(|r| r.by.clone()), None);
        let by = up.by.unwrap();
        assert_eq!((by.name.as_str(), up.note.as_deref(), by.session.as_deref()), ("Orchestrator", Some("The deploy waits on it."), Some(row("boss").key.as_str())));
        assert_eq!(by.face.and_then(|f| f.emoji).as_deref(), Some("\u{1f9ed}"));
        let up = row("unnamed").raised.clone().unwrap();
        let by = up.by.unwrap();
        assert_eq!((by.name.as_str(), up.note, by.session, by.face), ("An agent", None, None, None));
        assert_eq!(row("seen").agent_seen.as_deref(), Some("Seen by its agent, which said this turn needs nothing from you: Nothing new. Mark as unread makes it Your turn again."));
        assert_eq!(row("side").side_answer, Some(SideAnswer { id: "1793-4".into(), open: true, at: 8 }));
        // From a Mac before these, a row says none of it.
        assert_eq!((row("side").raised.clone(), row("side").agent_seen.clone(), row("seen").side_answer.clone()), (None, None, None));
    }

    /// Paged and urgent, as a Mac of 0.64 tells of them.
    #[test]
    fn a_row_says_it_paged_you_and_that_its_work_is_urgent_and_is_listed_by_it() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Helper, PageWent, Raised as Sent, RaisedAs as As};
        let mac = |app: &str| Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        let paged = |went: Option<PageWent>| Some(Sent { at: 700, kind: As::Paged, went, agent: true, note: Some("Customers can\u{2019}t pay.".into()), ..Sent::default() });
        let urgent = Some(Sent { at: 300, kind: As::Urgent, agent: true, note: Some("Checkout is down".into()), ..Sent::default() });
        let s = |id: &str, status: PeerStatus| Session { status, status_since: Some(100), last_prompt_at: 90, last_activity: 900, ..Session::new(Harness::Claude, "claude", id) };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { raised: paged(Some(PageWent::Sent)), paged: paged(Some(PageWent::Sent)), urgent: urgent.clone(), detail: Some("Customers can\u{2019}t pay.".into()), ..s("midturn", PeerStatus::Working) },
            Session { raised: paged(Some(PageWent::Held)), paged: paged(Some(PageWent::Held)), ..s("held", PeerStatus::Unread) },
            Session { raised: paged(Some(PageWent::Unsure)), paged: paged(Some(PageWent::Unsure)), ..s("unsure", PeerStatus::Unread) },
            Session { raised: urgent.clone(), urgent: urgent.clone(), ..s("urgent", PeerStatus::Working) },
            Session { raised: Some(Sent { kind: As::Urgent, ..Sent::default() }), urgent: Some(Sent { kind: As::Urgent, ..Sent::default() }), ..s("yours", PeerStatus::Unread) },
            Session {
                raised: Some(Sent { kind: As::Urgent, agent: true, by: Some("claude:claude:urgent".into()), by_title: Some("Fix checkout".into()), ..Sent::default() }),
                urgent: Some(Sent { kind: As::Urgent, agent: true, by: Some("claude:claude:urgent".into()), by_title: Some("Fix checkout".into()), ..Sent::default() }),
                helper: Some(Helper { parent: Some("claude:claude:urgent".into()), ..Helper::default() }),
                ..s("helper", PeerStatus::Needs)
            },
            s("plain", PeerStatus::Working),
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac("0.64.0"), &replica)]);
        let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        // With its turn going, it's with what needs you, since it paged you, and drawn so.
        let mid = row("midturn");
        assert_eq!((mid.section, mid.status, mid.listed_status(), mid.mark), (InboxSection::NeedsYou, Status::Working, Status::Needs, Mark::Needs));
        assert_eq!((mid.since, mid.status_since, mid.at_work, mid.seenable, mid.paged_midturn, mid.mid_turn), (700, Some(700), false, true, true, true));
        assert_eq!(status_at(mid), 700);
        // A chip for each of what it's ahead for, and the queues go by the first.
        let chips = |id: &str| row(id).ahead.iter().map(|a| a.label.clone()).collect::<Vec<_>>();
        assert_eq!((chips("midturn"), mid.raised.as_ref().map(|r| r.kind)), (vec!["Paged you".into(), "Urgent".into()], Some(RaisedAs::Paged)));
        assert!(mid.out_of_line && mid.clears_urgent && mid.raised.as_ref().is_some_and(|r| r.by.is_none()), "a page is its own to say, and no comment of another's");
        assert_eq!(mid.ahead[0].says, "Paged you: Customers can\u{2019}t pay. It\u{2019}s at the top until you send it something or mark it seen.");
        // One that may not have rung says so, and what ended its turn is as any's.
        assert_eq!((chips("held"), row("held").section), (vec!["Tried to page you".to_string()], InboxSection::YourTurn));
        assert!(row("held").ahead[0].until.starts_with("Your phone wasn\u{2019}t rung: another page"));
        assert!(row("unsure").ahead[0].until.starts_with("Your phone may not have rung"));
        // Urgent work is where it belongs, working or not, and says whose word it is.
        let work = row("urgent");
        assert_eq!((work.section, work.at_work, work.out_of_line, work.clears_urgent), (InboxSection::Working, true, false, true));
        assert!(work.ahead[0].says.starts_with("Urgent, its agent says: Checkout is down. It goes ahead of the rest"), "{}", work.ahead[0].says);
        assert!(row("yours").ahead[0].says.starts_with("Urgent, you said. It goes ahead of the rest"));
        assert_eq!(row("helper").ahead[0].says, "Urgent, as is the work it helps with in \u{201c}Fix checkout\u{201d}. It goes ahead until that work isn\u{2019}t.");
        assert!(!row("helper").clears_urgent, "a helper goes by the session it works for");
        assert_eq!((chips("plain"), row("plain").clears_urgent, row("plain").out_of_line), (vec![], false, false));
        // One cut off mid-turn is seen as a finished one is, which takes its page up.
        let mut cut = codealong_peer::model::Lane::new("/src/app", "App", "app");
        cut.sessions = vec![Session { cut_off: Some(5), paged: paged(None), ..s("cut", PeerStatus::Error) }, s("failed", PeerStatus::Error)];
        let cut = all_rows(&[(mac("0.64.0"), &Replica { lanes: vec![cut], ..Replica::default() })]);
        assert_eq!(cut.iter().map(|r| (r.id.as_str(), r.seenable)).collect::<Vec<_>>(), [("cut", true), ("failed", false)]);
    }

    /// A bot's session whose question to you is open while it works on needs you, since the latest was
    /// asked, as the Mac's queue has it (lanes.ts `midturnWait`, queueView.ts `queueWants`): in the
    /// order any question is, its turn as it was, and out of the way once it's snoozed or answered.
    #[test]
    fn a_bots_question_waits_on_you_while_its_turn_goes_on() {
        use codealong_peer::bots::{BotAsk, BotCard};
        use codealong_peer::feed::Replica;
        use codealong_peer::model::SessionBot;
        let s = |id: &str| Session { status: PeerStatus::Working, status_since: Some(500), last_prompt_at: 500, last_activity: 900, detail: Some("{for:500} \u{b7} Building".into()), ..Session::new(Harness::Claude, "claude", id) };
        let bot = |id: &str, current: bool, asked_at: Option<i64>| Some(SessionBot { id: id.into(), current, asked_at, ..Default::default() });
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { bot: bot("b-1", true, Some(300)), ..s("asks") },
            Session { bot: bot("b-1", true, Some(300)), snoozed_until: Some(i64::MAX), ..s("snoozed") },
            Session { bot: bot("b-1", false, Some(300)), ..s("before") },
            Session { bot: bot("b-1", true, None), ..s("answered") },
        ];
        let asks = vec![BotAsk { id: "ask-1".into(), at: 300, title: "Storage".into(), questions: ["Which disk?", "How much?"].map(|q| api::Question { question: q.into(), header: None, options: Vec::new(), multi_select: false, form: None }).to_vec(), ..Default::default() }];
        let replica = Replica { lanes: vec![lane], bots: vec![BotCard { id: "b-1".into(), asks, ..Default::default() }], ..Replica::default() };
        let mac = codealong_peer::client::Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.66.0".into(), loading: false, linked_back: true };
        let rows = all_rows(&[(mac, &replica)]);
        let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        let asking = row("asks");
        assert_eq!((asking.section, asking.mark, asking.asked_midturn, asking.paged_midturn), (InboxSection::NeedsYou, Mark::Needs, true, false));
        assert_eq!((asking.status, asking.mid_turn, asking.at_work, asking.listed_status()), (Status::Working, true, false, Status::Needs), "its turn goes on, and can be steered or stopped");
        assert_eq!((asking.since, asking.status_since, status_at(asking)), (300, Some(300), 300));
        assert_eq!(asking.list_detail.as_deref(), Some("2 questions \u{b7} Storage"));
        assert!(!asking.out_of_line && !asking.seenable, "a question isn't seen away, nor ahead of the rest");
        for id in ["snoozed", "before", "answered"] {
            assert_eq!((row(id).section, row(id).asked_midturn, row(id).since), (InboxSection::Working, false, 500), "{id}");
        }
    }

    /// How much you hear of a session, and of a bot by the session it has (lanes.ts `madeQuiet` and
    /// `canBeLoud`).
    #[test]
    fn a_row_says_its_session_is_loud_or_quiet_or_its_bot() {
        use codealong_peer::bots::Heard;
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Helper, Raised as Sent, RaisedAs as As, SessionBot};
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.64.0".into(), loading: false, linked_back: true };
        let s = |id: &str| Session { status: PeerStatus::Working, status_since: Some(100), last_activity: 900, ..Session::new(Harness::Claude, "claude", id) };
        let loud = |by: Option<&str>| Some(Sent { at: 300, kind: As::Loud, by: by.map(String::from), by_title: by.map(|_| "Offline maps".into()), ..Sent::default() });
        let bot = |heard: Heard, current: bool| Some(SessionBot { id: "b-1".into(), current, heard, ..Default::default() });
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { raised: loud(None), loud: loud(None), ..s("maps") },
            Session { raised: loud(Some("claude:claude:maps")), loud: loud(Some("claude:claude:maps")), helper: Some(Helper { parent: Some("claude:claude:maps".into()), ..Helper::default() }), status: PeerStatus::Needs, ..s("helper") },
            Session { quiet: true, ..s("quiet") },
            // Quiet after a turn that said nothing to you, whatever the bot is.
            Session { quiet: true, bot: bot(Heard::Normal, true), ..s("bots") },
            Session { bot: bot(Heard::Quiet, true), ..s("quiet-bots") },
            Session { bot: bot(Heard::Loud, false), ..s("bots-before") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac, &replica)]);
        let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        let said = |id: &str| (row(id).loud, row(id).quiet, row(id).can_be_loud);
        assert_eq!([said("maps"), said("helper"), said("quiet")], [(true, false, true), (false, false, false), (false, true, true)]);
        assert_eq!([said("bots"), said("quiet-bots"), said("bots-before")], [(false, false, true), (false, true, true), (false, false, false)]);
        // A Mac from before bots were says it of the session alone.
        assert_eq!(["bots", "quiet-bots", "quiet"].map(|id| row(id).quieted), [true, false, true]);
        // It's where it belongs, with a chip of its own.
        let maps = row("maps");
        assert_eq!((maps.out_of_line, maps.ahead.len(), maps.ahead[0].label.as_str(), maps.raised.as_ref().map(|r| r.kind)), (false, 1, "Loud", Some(RaisedAs::Loud)));
        assert!(maps.ahead[0].says.starts_with("Loud: it goes ahead of the rest each time it waits on you"));
        assert_eq!(row("helper").ahead[0].says, "Goes ahead with the session it helps, \u{201c}Offline maps\u{201d}, which is Loud.");
    }

    /// The comment's face and link: a bot's face before its session's emblem, an agent's on another
    /// Mac found there, and no link from a session that moved itself.
    #[test]
    fn who_moved_a_session_to_the_top_has_its_face_and_its_session_whichever_mac_its_on() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Emblem as Drawn, Raised as Sent, SessionBot};
        let mac = |short: &str| Device { key: format!("{short}-key"), short: short.into(), name: short.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let by = |id: &str| Some(Sent { at: 6, agent: true, by: Some(format!("claude:claude:{id}")), by_title: Some(id.into()), ..Sent::default() });
        let emblem = |emoji: &str| Some(Drawn { emoji: Some(emoji.into()), name: "it".into(), ..Default::default() });
        let session = |id: &str| Session::new(Harness::Claude, "claude", id);
        let replica = |sessions: Vec<Session>, bots: Vec<codealong_peer::api::BotCard>| {
            let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
            lane.sessions = sessions;
            Replica { lanes: vec![lane], bots, ..Replica::default() }
        };
        let kestrel = codealong_peer::api::BotCard { id: "b-1".into(), slug: "kestrel".into(), name: "Kestrel".into(), emoji: Some("\u{1fab6}".into()), ..Default::default() };
        let bot = Session { emblem: emblem("\u{1f9ed}"), bot: Some(SessionBot { id: "b-1".into(), slug: "kestrel".into(), name: "Kestrel".into(), current: true, n: 1, emoji: None, paused: false, asks_first: false, ..Default::default() }), ..session("bot") };
        let here = replica(vec![Session { raised: by("bot"), ..session("by-bot") }, Session { raised: by("far"), ..session("by-far") }, Session { raised: by("itself"), emblem: emblem("\u{1f9ed}"), ..session("itself") }, Session { raised: by("copied"), ..session("by-copied") }, Session { emblem: emblem("\u{1f9ed}"), ..session("copied") }, bot], vec![kestrel]);
        let there = replica(vec![Session { emblem: emblem("\u{26f5}"), ..session("far") }, session("copied")], Vec::new());
        let rows = all_rows(&[(mac("a"), &here), (mac("b"), &there)]);
        let found = |id: &str| {
            let by = rows.iter().find(|r| r.id == id).unwrap().raised.clone().unwrap().by.unwrap();
            (by.face.and_then(|f| f.emoji).unwrap(), by.mac, by.session)
        };
        assert_eq!(found("by-bot"), ("\u{1fab6}".into(), "a-key".into(), Some("@a:claude:claude:bot".into())));
        assert_eq!(found("by-far"), ("\u{26f5}".into(), "b-key".into(), Some("@b:claude:claude:far".into())));
        assert_eq!(found("itself"), ("\u{1f9ed}".into(), "a-key".into(), None));
        // On both Macs, its history copied from one to the other: neither is taken for it.
        let copied = rows.iter().find(|r| r.id == "by-copied").unwrap().raised.clone().unwrap().by.unwrap();
        assert_eq!((copied.name.as_str(), copied.face, copied.mac.as_str(), copied.session), ("copied", None, "", None));
    }

    #[test]
    fn a_row_wears_its_labels_and_its_menu_offers_its_macs() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::Label;
        let label = |id: &str, name: &str, color: &str| Label { id: id.into(), name: name.into(), color: color.into() };
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        let both = Session { labels: vec![label("l-2", "Ready", "green"), label("l-1", "bug", "plaid"), label("l-5", "Équipe", "teal")], ..Session::new(Harness::Claude, "claude", "both") };
        // Two labels the Mac keeps apart, since it matches names' case only in ASCII.
        let other = Session { labels: vec![label("l-1", "bug", "plaid"), label("l-3", "Atlas", "indigo"), label("l-4", " ", "red"), label("l-6", "équipe", "blue")], ..Session::new(Harness::Claude, "claude", "other") };
        let none = Session::new(Harness::Claude, "claude", "none");
        lane.sessions = vec![both, other, none];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac, &replica)]);
        let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        // In the order they were put on, and a color the Mac doesn't know is gray, as it draws it.
        assert_eq!(row("both").labels[..2], [SessionLabel { id: "l-2".into(), name: "Ready".into(), color: "green".into() }, SessionLabel { id: "l-1".into(), name: "bug".into(), color: "gray".into() }]);
        // From a Mac before labels, none.
        assert!(row("none").labels.is_empty());
        // The menu offers every label its Mac's sessions wear, once each, in order of name, checked
        // where it wears it, each sent by its id; one with no name isn't offered.
        let sessions: Vec<&Session> = replica.lanes.iter().flat_map(|l| l.sessions.iter()).collect();
        let offered = |id: &str| label_choices(&sessions, &sessions.iter().find(|s| s.id == id).unwrap().key).into_iter().map(|c| (c.label.name, c.worn, c.by)).collect::<Vec<_>>();
        let choice = |name: &str, worn: bool, by: &str| (name.to_string(), worn, by.to_string());
        assert_eq!(offered("both"), [choice("Atlas", false, "l-3"), choice("bug", true, "l-1"), choice("Ready", true, "l-2"), choice("Équipe", true, "l-5"), choice("équipe", false, "l-6")]);
        assert_eq!(offered("none"), [choice("Atlas", false, "l-3"), choice("bug", false, "l-1"), choice("Ready", false, "l-2"), choice("Équipe", false, "l-5"), choice("équipe", false, "l-6")]);
        // A label without an id goes by its name.
        let unnamed = Session { key: "k".into(), labels: vec![label("", "Later", "red")], ..Session::new(Harness::Claude, "claude", "k") };
        assert_eq!(label_choices(&[&unnamed], "k").into_iter().map(|c| (c.label.name, c.worn, c.by)).collect::<Vec<_>>(), [choice("Later", true, "Later")]);
    }

    #[test]
    fn a_side_answer_comes_up_once_and_a_closed_one_put_away_stays_away() {
        let answer = |at: i64, open: bool| SideAnswer { id: format!("s{at}"), open, at };
        // The first time, a closed one is kept as put away; an open one isn't.
        assert_eq!(side_answer_due(answer(8, false), None, 0), Some(8));
        assert_eq!(side_answer_due(answer(8, true), None, 3), Some(3));
        // Put away before, here or before the app last opened.
        assert_eq!(side_answer_due(answer(8, false), None, 8), None);
        assert_eq!(side_answer_due(answer(8, true), None, 9), None);
        // Up already since it opened.
        assert_eq!(side_answer_due(answer(8, true), Some(answer(8, true)), 0), None);
        assert_eq!(side_answer_due(answer(7, true), Some(answer(8, false)), 0), None);
        // Open as it came up, closed since with nothing more asked: up again, closed, and kept.
        assert_eq!(side_answer_due(answer(8, false), Some(answer(8, true)), 0), Some(8));
        // A later answer comes up.
        assert_eq!(side_answer_due(answer(9, true), Some(answer(8, false)), 8), Some(8));
    }

    #[test]
    fn a_side_conversation_is_stopped_and_steered_from_here_only_where_its_mac_gives_turns_ids() {
        let turn = |id: Option<&str>, done: bool| api::SideTurn { id: id.map(String::from), question: "q".into(), done, ..Default::default() };
        let side = |turns: Vec<api::SideTurn>, running: bool| SideConversation::from(api::Side { id: "7-1".into(), key: "k".into(), turns, running, ..Default::default() });
        // A Mac of 0.47 or later gives the turn its copy is on an id.
        assert!(side(vec![turn(Some("t1"), true), turn(Some("t2"), false)], true).controls);
        // One before gives none: it neither stops nor steers it from another device.
        assert!(!side(vec![turn(None, true), turn(None, false)], true).controls);
        // Kept turns from before it was updated don't count against it.
        assert!(side(vec![turn(None, true), turn(Some("t2"), false)], true).controls);
        // Nothing to stop or steer while it isn't answering.
        assert!(!side(vec![turn(Some("t1"), true)], false).controls);
        assert_eq!(side(vec![turn(Some("t1"), true)], false).turns[0].id.as_deref(), Some("t1"));
        // One closed while it answers, read where the kept ones are before its Mac tells of it.
        assert!(side_controls(true, &[turn(Some("t1"), true), turn(Some("t2"), false)]));
        assert!(!side_controls(false, &[turn(Some("t1"), true)]));
        assert!(!side_controls(true, &[turn(None, false)]));
    }

    #[test]
    fn a_side_conversations_bubble_says_where_it_stands() {
        let at = |running: bool, turns: u32, rev: u64| SideAt { running, turns, rev };
        let answer = |id: &str| Some(SideAnswer { id: id.into(), open: false, at: 8 });
        let stands = |kept: SideAt, told: Option<SideAt>, is_open: bool, unseen: Option<SideAnswer>| side_stands("7-1".into(), kept, told, is_open, unseen);
        // The open one, by what its Mac tells of it, whatever was kept.
        assert_eq!(stands(at(false, 1, 6), Some(at(true, 1, 6)), true, answer("7-1")), SideStands::Answering);
        // Closed as it answered: answering still, then answered, told of since it was read, and not by
        // what was told of before.
        assert_eq!(stands(at(true, 1, 5), None, false, None), SideStands::Answering);
        assert_eq!(stands(at(true, 1, 5), Some(at(false, 1, 6)), false, answer("7-1")), SideStands::Unseen);
        assert_eq!(stands(at(false, 2, 6), Some(at(true, 2, 6)), false, None), SideStands::Answered);
        // Another's answer is the one not seen.
        assert_eq!(stands(at(false, 1, 5), None, false, answer("8-1")), SideStands::Answered);
    }

    #[test]
    fn a_closed_side_conversation_shows_what_was_said_of_it_latest() {
        let turn = |id: &str, done: bool| SideTurn { id: Some(id.into()), question: id.into(), answer: String::new(), tools: vec![], tool: None, done, error: None, at: 0 };
        // Read as it answered, its Mac having told of change `told` by then.
        let kept = |turns: Vec<SideTurn>, answering: bool, told: u64| SideKept { id: "7-1".into(), started_at: 0, last_at: 0, controls: answering, turns, answering, told };
        let said = |turns: Vec<SideTurn>, running: bool, rev: u64| SideConversation { id: "7-1".into(), turns, running, ended: false, closed: true, controls: running, rev };
        let ids = |s: &SidePastShown| s.turns.iter().filter_map(|t| t.id.clone()).collect::<Vec<_>>();
        // Read with a question queued, then told of with it taken out: the told.
        let shown = side_past_shown(kept(vec![turn("t1", false), turn("t2", false)], true, 5), Some(said(vec![turn("t1", false)], true, 6)));
        assert_eq!((ids(&shown), shown.running), (vec!["t1".to_string()], true));
        // Told of before it was read again, with that question taken out on its Mac meanwhile, as
        // after reconnecting: what was read.
        let shown = side_past_shown(kept(vec![turn("t1", false)], true, 5), Some(said(vec![turn("t1", false), turn("t2", false)], true, 5)));
        assert_eq!((ids(&shown), shown.running, shown.controls), (vec!["t1".to_string()], true, true));
        // As many turns, the first answered and the next taken up meanwhile: what was read, so a
        // question the copy has taken up offers nothing to do to it as queued.
        let shown = side_past_shown(kept(vec![turn("t1", true), turn("t2", false)], true, 5), Some(said(vec![turn("t1", false), turn("t2", false)], true, 5)));
        assert_eq!(shown.turns.iter().map(|t| t.done).collect::<Vec<_>>(), [true, false]);
        // Read as it answered, nothing told of it then, then stopped from here, the queue drained:
        // the stop, which isn't answering.
        let shown = side_past_shown(kept(vec![turn("t1", false), turn("t2", false)], true, 0), Some(said(vec![turn("t1", true)], false, 7)));
        assert_eq!((ids(&shown), shown.running, shown.controls), (vec!["t1".to_string()], false, false));
        // Read as its Mac took the next question up, which it told of while the read was on its
        // way (change 6, after the 5 noted as the read set out): the told, so the question
        // taken up isn't offered as queued while the read lags behind it.
        let told = told_before([("7-1".to_string(), 5), ("8-1".to_string(), 0)].into_iter());
        assert_eq!(told.len(), 1);
        // The first read after it closed elsewhere, told of by then with its id unknown here: read
        // again, its id known; not for one noted as the read set out, nor one told nothing of.
        let listed = |id: &str, answering: bool| api::SideKept { id: id.into(), key: "k".into(), title: String::new(), started_at: 0, last_at: 0, turns: vec![], answering, answered_at: None };
        let cached = |id: &str| if id == "9-1" { 4 } else { 0 };
        assert_eq!(unsettled_sides(&[listed("9-1", true)], &told, cached), vec!["9-1".to_string()]);
        assert!(unsettled_sides(&[listed("9-1", false)], &told, cached).is_empty());
        assert!(unsettled_sides(&[listed("7-1", true), listed("8-1", true)], &told, cached).is_empty());
        // The read again didn't go through: the first stands, the one it couldn't place shown as
        // read, without Stop or Send now till its Mac tells of it again; the others as they were.
        let mut first = vec![kept(vec![turn("t1", true), turn("t2", false)], true, 0), SideKept { id: "9-1".into(), ..kept(vec![turn("u1", false), turn("u2", false)], true, 0) }];
        settle_unplaced(&mut first, &["9-1".to_string()], cached);
        assert_eq!((first[0].told, first[0].controls), (0, true));
        assert_eq!((first[1].told, first[1].controls), (4, false));
        let stale = SideConversation { id: "9-1".into(), ..said(vec![turn("u1", false), turn("u2", false), turn("u3", false)], true, 4) };
        let shown = side_past_shown(first[1].clone(), Some(stale.clone()));
        assert_eq!((ids(&shown), shown.controls), (vec!["u1".to_string(), "u2".into()], false));
        let shown = side_past_shown(first[1].clone(), Some(SideConversation { rev: 5, ..stale }));
        assert!(shown.controls);
        let read = kept(vec![turn("t1", true), turn("t2", false), turn("t3", false)], true, told["7-1"]);
        let shown = side_past_shown(read, Some(said(vec![turn("t1", true), turn("t2", false)], true, 6)));
        assert_eq!(ids(&shown), vec!["t1".to_string(), "t2".into()]);
        // Told of since the read with as many turns: the told, with the answer as it comes.
        let mut answering = turn("t1", false);
        answering.answer = "Because".into();
        let shown = side_past_shown(kept(vec![turn("t1", false)], true, 5), Some(said(vec![answering], true, 8)));
        assert_eq!(shown.turns[0].answer, "Because");
        // Read while it was the open one, as far as it had been answered, then closed answering:
        // the told, which has the question it's on.
        let shown = side_past_shown(kept(vec![turn("t1", true)], false, 0), Some(said(vec![turn("t1", true), turn("t2", false)], true, 3)));
        assert_eq!((ids(&shown), shown.running), (vec!["t1".to_string(), "t2".into()], true));
        // Nothing told of it: as kept.
        let shown = side_past_shown(kept(vec![turn("t1", false), turn("t2", false)], true, 0), None);
        assert_eq!((ids(&shown), shown.running, shown.controls), (vec!["t1".to_string(), "t2".into()], true, true));
        // A Mac before 0.47 says no change: the told where it has as many turns or more.
        let shown = side_past_shown(kept(vec![turn("t1", true)], false, 0), Some(said(vec![turn("t1", true), turn("t2", false)], true, 0)));
        assert_eq!(ids(&shown), vec!["t1".to_string(), "t2".into()]);
        let shown = side_past_shown(kept(vec![turn("t1", true), turn("t2", false)], true, 0), Some(said(vec![turn("t1", false)], true, 0)));
        assert_eq!(ids(&shown), vec!["t1".to_string(), "t2".into()]);
    }

    #[test]
    fn a_side_turn_at_work_says_so_with_its_clock_until_its_answered() {
        let turn = |answer: &str, tools: &[&str], tool: Option<&str>, done: bool, at: i64| SideTurn {
            id: None,
            question: "why?".into(),
            answer: answer.into(),
            tools: tools.iter().map(|t| t.to_string()).collect(),
            tool: tool.map(String::from),
            done,
            error: None,
            at,
        };
        let working = |words: Option<&str>, since: Option<i64>| Some(SideTurnLine { waits: false, words: words.map(String::from), since, queued: None });
        // Before the copy has done or said anything.
        assert_eq!(side_turn_line(turn("", &[], None, false, 5), true), working(Some("Reading the conversation"), Some(5)));
        // Once it has, a tool it runs, thought after one, the answer as it comes: the mark and the
        // clock alone, under them.
        assert_eq!(side_turn_line(turn("", &[], Some("Bash · `gcloud logging read`"), false, 5), true), working(None, Some(5)));
        assert_eq!(side_turn_line(turn("", &["Bash · `gcloud logging read`"], None, false, 5), true), working(None, Some(5)));
        assert_eq!(side_turn_line(turn("Because", &["Read"], None, false, 5), true), working(None, Some(5)));
        assert_eq!(side_turn_line(turn("I'll wait on it.", &["Bash · `sleep 150`"], Some("Bash · `sleep 150`"), false, 5), true), working(None, Some(5)));
        // A turn kept from before its Mac noted when it was asked has no clock.
        assert_eq!(side_turn_line(turn("", &[], None, false, 0), true), working(Some("Reading the conversation"), None));
        // One asked after the turn the copy is on is queued behind it.
        assert_eq!(side_turn_line(turn("", &[], None, false, 9), false), Some(SideTurnLine { waits: true, words: Some("Queued".into()), since: None, queued: None }));
        // From a Mac of 0.47 or later a queued one carries its id, for Send now, Edit and Remove.
        let with_id = SideTurn { id: Some("t-2".into()), ..turn("", &[], None, false, 9) };
        assert_eq!(side_turn_line(with_id.clone(), false).and_then(|l| l.queued), Some("t-2".into()));
        assert_eq!(side_turn_line(with_id, true).and_then(|l| l.queued), None);
        // Answered, or ended without one: nothing.
        assert_eq!(side_turn_line(turn("Because.", &[], None, true, 5), true), None);
        assert_eq!(side_turn_line(turn("", &[], None, true, 5), false), None);
    }

    #[test]
    fn a_working_session_says_what_it_waits_on_a_run_in_your_terminal_first() {
        use codealong_peer::model::RunningIn;
        let working = |id: &str| Session { status: PeerStatus::Working, ..Session::new(Harness::Claude, "claude", id) };
        // Shown on one line, and copied as it was written: its lines, and the spaces it quotes.
        let run = RunningIn { terminal: "Ghostty".into(), command: "echo first\n  echo 'a  b'\n".into(), yours: false };
        let both = Session { running: Some(run), background: Some("make watch".into()), ..working("both") };
        assert_eq!(
            waits_on(&both),
            Some(WaitsOn { lead: "Running in Ghostty".into(), command: Some("echo first echo 'a b'".into()), written: Some("echo first\n  echo 'a  b'".into()), agents: vec![], then: None, waiting: true, since: None })
        );
        // A command you ran for it says it's yours, and where what it prints goes.
        let yours = Session { running: Some(RunningIn { terminal: "Codealong".into(), command: "npm test".into(), yours: true }), ..working("yours") };
        assert_eq!(
            waits_on(&yours),
            Some(WaitsOn { lead: "Your command in Codealong".into(), command: Some("npm test".into()), written: Some("npm test".into()), agents: vec![], then: Some("What it prints goes to claude when it ends".into()), waiting: true, since: None })
        );
        let background = Session { background: Some("make watch".into()), ..working("bg") };
        assert_eq!(waits_on(&background), Some(WaitsOn { lead: "Waiting on".into(), command: Some("make watch".into()), written: Some("make watch".into()), agents: vec![], then: None, waiting: true, since: None }));
        // Agents it left running in the background, in its Mac's words for them, what each is
        // for listed where there are several; ahead of a command, as the Mac's thread has them.
        let agents = Session { agents: vec!["Review the diff".into(), " ".into(), "Run the tests".into()], excerpt: Some("Waiting on 3 background agents".into()), ..background.clone() };
        assert_eq!(waits_on(&agents), Some(WaitsOn { lead: "Waiting on 3 background agents".into(), command: None, written: None, agents: vec!["Review the diff".into(), "Run the tests".into()], then: None, waiting: true, since: None }));
        assert_eq!(waits_on(&Session { excerpt: None, ..agents.clone() }).map(|w| w.lead), Some("Waiting on its background agents".into()));
        // One, its Mac's line names.
        let one = Session { agents: vec!["Review the diff".into()], excerpt: Some("Waiting on a background agent · Review the diff".into()), ..agents };
        assert_eq!(waits_on(&one).map(|w| (w.lead, w.agents)), Some(("Waiting on a background agent · Review the diff".into(), vec![])));
        // Its Mac couldn't read the command.
        let unread = Session { background: Some("  ".into()), ..working("unread") };
        assert_eq!(waits_on(&unread).map(|w| (w.lead, w.command, w.written)), Some(("Waiting on a command in the background".into(), None, None)));
        // A turn that runs, one stalled, and one no longer working wait on nothing.
        assert_eq!(waits_on(&working("turn")), None);
        assert_eq!(waits_on(&Session { stalled_since: Some(5), ..both.clone() }), None);
        assert_eq!(waits_on(&Session { status: PeerStatus::Needs, ..both.clone() }), None);
        // The one whose turn runs says so in its place, while its Mac is there to.
        assert_eq!((works_on(&working("turn"), true), works_on(&working("turn"), false), works_on(&both, true)), (true, false, false));
        assert!(!works_on(&Session { stalled_since: Some(5), ..working("stuck") }, true));
        assert!(!works_on(&Session { status: PeerStatus::Needs, ..working("asks") }, true));
    }

    #[test]
    fn an_archived_session_is_done_while_what_was_made_for_it_is_kept_with_a_check_for_its_box() {
        let now = now_ms();
        const DAY: i64 = 24 * 3_600_000;
        // Before the phone's calendar says, a week back; what it says once it's said, but not a
        // week stale or still to come.
        set_week_start(0);
        assert_eq!(week_start(now), now - 7 * DAY);
        set_week_start(now - 6 * DAY);
        assert_eq!(week_start(now), now - 6 * DAY);
        // A clock change's hour more than a week back (midnight six days ago, as summer time ends).
        set_week_start(now - 7 * DAY - 3_600_000);
        assert_eq!(week_start(now), now - 7 * DAY - 3_600_000);
        set_week_start(now - 9 * DAY);
        assert_eq!(week_start(now), now - 7 * DAY);
        set_week_start(now + DAY);
        assert_eq!(week_start(now), now - 7 * DAY);

        let gone = Session { status: PeerStatus::Idle, archived: true, ..Session::new(Harness::Claude, "claude", "gone") };
        assert_eq!(mark_of(&gone, Status::Idle, false, false, false, true), Mark::Done);
        assert_eq!(mark_of(&gone, Status::Idle, false, false, false, false), Mark::Archived);
        // At work or waiting on you, that's its mark, as for any archived one.
        assert_eq!(mark_of(&Session { status: PeerStatus::Needs, ..gone.clone() }, Status::Needs, false, false, false, true), Mark::Needs);

        // From a Mac of 0.54 or later, as its board says (board/done.rs `is_done`): Done within its
        // days, its chip saying how long; past them while its worktree waits or is held, Kept;
        // then, or archived without Mark as done, Archived.
        use codealong_peer::model::DoneKept;
        let kept = |at: i64, until: i64, waits: bool, held: Option<&str>| Session { done: Some(DoneKept { at, until, waits, held: held.map(String::from), by_starter: false }), ..gone.clone() };
        let (done, chip) = done_stage(&kept(now - DAY, now + 2 * DAY, true, None), true, 0, now);
        assert!(done);
        assert_eq!(chip, Some(DoneKeptChip { until: Some(now + 2 * DAY), says: format!("Done: what was made for it goes {{until:{}}}, so until then it can come back as it was. Then it\u{2019}s cleaned up and archived.", now + 2 * DAY) }));
        let held = done_stage(&kept(now - 9 * DAY, now - 6 * DAY, true, Some("its pull request is open")), true, 0, now);
        assert_eq!(held, (true, Some(DoneKeptChip { until: None, says: "Done: its worktree is kept (its pull request is open). It\u{2019}s cleaned up and archived once nothing keeps it.".into() })));
        assert_eq!(done_stage(&kept(now - 9 * DAY, now - 6 * DAY, true, None), true, 0, now).1.map(|c| c.says), Some("Done: its worktree goes at the next cleanup, unless something in it would be lost.".into()));
        assert_eq!(done_stage(&kept(now - 9 * DAY, now - 6 * DAY, false, None), true, 0, now), (false, None), "its days up and its worktree gone: Archived");
        assert_eq!(done_stage(&gone, true, 0, now), (false, None), "archived, not marked done: Archived at once");
        assert_eq!(done_stage(&Session { archived: false, ..kept(now, now + DAY, true, None) }, true, 0, now), (false, None), "only an archived one");

        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |app: &str| Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        set_week_start(now - 3 * DAY);
        let mut lane = Lane::new("/src/app", "Northwind", "app");
        lane.sessions = vec![
            Session { last_activity: now - 2 * DAY, ..gone.clone() },
            Session { key: "claude:claude:older".into(), last_activity: now - 4 * DAY, ..gone.clone() },
            Session { key: "claude:claude:live".into(), archived: false, last_activity: now - DAY, ..gone.clone() },
            Session { key: "claude:claude:kept".into(), last_activity: now - 5 * DAY, ..kept(now - 5 * DAY, now + DAY, true, None) },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        // A Mac before 0.54 keeps no record of what's kept: what it called Recently done, archived
        // since this week began, is Done, with no chip.
        let rows = session_rows(&[(mac("0.53.0"), &replica)], true);
        let by = |rows: &[SessionRow], k: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{k}"))).cloned().unwrap();
        assert_eq!((by(&rows, "gone").done, by(&rows, "gone").mark, by(&rows, "gone").kept), (true, Mark::Done, None));
        assert_eq!((by(&rows, "older").done, by(&rows, "older").mark), (false, Mark::Archived));
        assert!(!by(&rows, "live").done, "only archived ones");
        // One of 0.54 goes by what it says it keeps, however long ago it was active.
        let rows = session_rows(&[(mac("0.54.0"), &replica)], true);
        assert_eq!((by(&rows, "gone").done, by(&rows, "gone").mark), (false, Mark::Archived));
        assert_eq!((by(&rows, "kept").done, by(&rows, "kept").mark, by(&rows, "kept").kept.and_then(|k| k.until)), (true, Mark::Done, Some(now + DAY)));
        set_week_start(0);
    }

    #[test]
    fn a_session_whose_turn_is_over_while_its_reporting_helpers_work_is_listed_and_drawn_waiting_on_them() {
        use codealong_peer::model::WaitingHelpers;
        let now = now_ms();
        let idle = Session { status: PeerStatus::Idle, status_since: Some(now - 600_000), last_prompt_at: now - 900_000, excerpt: Some("Sent tasks.".into()), ..Session::new(Harness::Claude, "claude", "boss") };
        let boss = Session { waiting_helpers: Some(WaitingHelpers { working: 2, waiting: 1, since: now - 300_000 }), ..idle.clone() };
        // The Mac's words for them, and how long since the earliest began.
        assert_eq!(waits_on(&boss), Some(WaitsOn { lead: "Waiting on 3 helpers · 1 needs you".into(), command: None, written: None, agents: vec![], then: None, waiting: true, since: Some(now - 300_000) }));
        assert_eq!(mark_of(&boss, Status::Idle, false, false, false, false), Mark::Waiting);
        let words = |working, waiting| waiting_helpers_words(&WaitingHelpers { working, waiting, since: 0 });
        assert_eq!([words(1, 0), words(0, 1), words(0, 2), words(3, 0)], ["Waiting on 1 helper", "Waiting on 1 helper · needs you", "Waiting on 2 helpers · 2 need you", "Waiting on 3 helpers"].map(String::from));
        // In its Mac's words where it sends them.
        assert_eq!(waits_on(&Session { detail: Some("Waiting on 3 helpers".into()), ..boss.clone() }).map(|w| w.lead), Some("Waiting on 3 helpers".into()));
        // A time its Mac doesn't know isn't said.
        assert_eq!(waits_on(&Session { waiting_helpers: Some(WaitingHelpers { working: 1, waiting: 0, since: 0 }), ..idle.clone() }).and_then(|w| w.since), None);
        // Stopped too; not snoozed, nor working (its own turn says what it does), nor from a Mac
        // that doesn't say.
        assert!(waits_on(&Session { status: PeerStatus::Stopped, ..boss.clone() }).is_some());
        let snoozed = Session { snoozed_until: Some(now + 3_600_000), ..boss.clone() };
        assert_eq!((waits_on(&snoozed), mark_of(&snoozed, Status::Idle, true, false, false, false)), (None, Mark::Quiet));
        assert_eq!(waits_on(&Session { status: PeerStatus::Working, ..boss.clone() }), None);
        assert_eq!((waits_on(&idle), mark_of(&idle, Status::Idle, false, false, false, false)), (None, Mark::Quiet));

        // Listed with what's working, its time since the earliest helper began, as the Mac lists it.
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.46.0".into(), loading: false, linked_back: true };
        let mut lane = Lane::new("/src/app", "Northwind", "app");
        lane.sessions = vec![boss.clone(), Session { ..Session::new(Harness::Claude, "claude", "plain") }];
        lane.sessions[1].status = PeerStatus::Idle;
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = all_rows(&[(mac, &replica)]);
        let by = |k: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{k}"))).unwrap();
        let row = by("boss");
        assert_eq!((row.section, row.since, row.at_work, row.waits_on_helpers, row.mark), (InboxSection::Working, now - 300_000, true, true, Mark::Waiting));
        assert_eq!(row.waits_on.as_ref().map(|w| w.lead.as_str()), Some("Waiting on 3 helpers · 1 needs you"));
        let row = by("plain");
        assert_eq!((row.section, row.at_work, row.waits_on_helpers), (InboxSection::Recent, false, false));
        // Listed however long ago you last prompted it, as what's working is.
        assert!(in_inbox(&SessionRow { last_prompt_at: 0, ..by("boss").clone() }, now));
        assert!(!in_inbox(&SessionRow { last_prompt_at: 0, ..by("plain").clone() }, now));
        // Among what's working, the longest at it first, by when its earliest helper began, which its
        // time says, though its own turn ended just now.
        let just_ended = SessionRow { status_since: Some(now - 10_000), ..by("boss").clone() };
        let working = SessionRow { key: "w".into(), status: Status::Working, status_since: Some(now - 200_000), since: now - 200_000, section: InboxSection::Working, waits_on_helpers: false, ..by("boss").clone() };
        assert_eq!(inbox_order(&just_ended, &working), std::cmp::Ordering::Less);
    }

    #[test]
    fn a_session_whose_command_of_yours_runs_waits_on_it_with_no_turn_to_stop() {
        use codealong_peer::model::RunningIn;
        let yours = Session {
            status: PeerStatus::Working,
            running: Some(RunningIn { terminal: "Ghostty".into(), command: "npm test".into(), yours: true }),
            ..Session::new(Harness::Claude, "claude", "yours")
        };
        // Drawn waiting, as on what its turn left running: no turn runs, so nothing to stop, and a
        // prompt starts one.
        assert_eq!(mark_of(&yours, Status::Working, false, false, false, false), Mark::Waiting);
        assert!(!turn_running(&yours));
        // One you allowed for its agent is its turn's.
        let allowed = Session { running: Some(RunningIn { yours: false, ..yours.running.clone().unwrap() }), ..yours.clone() };
        assert_eq!(mark_of(&allowed, Status::Working, false, false, false, false), Mark::Working);
        assert!(turn_running(&allowed));
    }

    #[test]
    fn a_session_lists_what_its_agent_left_running_in_the_background_as_the_macs_header_does() {
        let task = |id: &str, command: &str| BackgroundTask { id: id.into(), command: command.into(), started_at: 1_000, ..Default::default() };
        let base = Session::new(Harness::Claude, "claude", "bg");
        assert_eq!(background_commands(&base), None);
        let session = Session {
            tasks: vec![
                BackgroundTask { about: "Start the dev server".into(), ..task("b1", "npm run dev\n  --port 4321") },
                BackgroundTask { monitor: true, about: "Watch the deploy".into(), ..task("b2", "") },
                BackgroundTask { ended_at: Some(9_000), status: Some("completed".into()), exit_code: Some(0), ..task("b3", "cargo test") },
                BackgroundTask { ended_at: Some(9_000), status: Some("failed".into()), exit_code: Some(1), ..task("b4", "make lint") },
                BackgroundTask { ended_at: Some(9_000), status: Some("killed".into()), ..task("b5", "tail -f log") },
                BackgroundTask { ended_at: Some(9_000), status: Some("stopped".into()), ..task("b6", "sleep 900") },
                BackgroundTask { ended_at: Some(9_000), status: Some("completed".into()), exit_code: Some(2), ..task("b7", "grep -r x") },
                BackgroundTask { ended_at: Some(9_000), status: Some("failed".into()), ..task("b8", "") },
                BackgroundTask { monitor: true, ended_at: Some(9_000), status: Some("expired".into()), ..task("b9", "tail -f build.log") },
            ],
            ..base.clone()
        };
        let got = background_commands(&session).unwrap();
        // Counted by what runs while any does, as the Mac's chip counts them.
        assert_eq!((got.words.as_str(), got.running), ("2 commands running in the background", true));
        let c = &got.commands;
        assert_eq!(c.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9"], "in its Mac's order");
        // The command on one line to name it, as written to copy; what it's for under it.
        assert_eq!((c[0].name.as_str(), c[0].written.as_deref(), c[0].about.as_deref()), ("npm run dev --port 4321", Some("npm run dev\n  --port 4321"), Some("Start the dev server")));
        // A Monitor its harness didn't record the command of is named by what it's for.
        assert_eq!((c[1].name.as_str(), c[1].written.as_deref(), c[1].monitor), ("Watch the deploy", None, true));
        assert_eq!(c[1].about.as_deref(), Some("Monitor: each line it prints goes to the agent \u{b7} Watch the deploy"));
        assert_eq!(c[7].name, "A command its harness didn\u{2019}t record");
        assert_eq!(
            c.iter().map(|c| c.state.as_str()).collect::<Vec<_>>(),
            [
                "Running \u{b7} {for:1000}",
                "Running \u{b7} {for:1000}",
                "Done \u{b7} {ago:9000}",
                "Failed \u{b7} exit 1 \u{b7} {ago:9000}",
                "Stopped \u{b7} {ago:9000}",
                "Stopped as its session ended \u{b7} {ago:9000}",
                "Ended \u{b7} exit 2 \u{b7} {ago:9000}",
                "Failed \u{b7} {ago:9000}",
                // A Monitor whose time ran out says so, as the Mac's list does.
                "Ran out of time \u{b7} {ago:9000}",
            ]
        );
        assert_eq!(c.iter().map(|c| c.running).collect::<Vec<_>>(), [true, true, false, false, false, false, false, false, false]);
        // With none running, what ended a little while ago.
        let ended = Session { tasks: session.tasks[2..3].to_vec(), ..base.clone() };
        assert_eq!(background_commands(&ended).map(|b| (b.words, b.running)), Some(("1 command ended in the background".into(), false)));
        let one = Session { tasks: session.tasks[..1].to_vec(), ..base };
        assert_eq!(background_commands(&one).map(|b| b.words), Some("1 command running in the background".into()));
    }

    #[test]
    fn what_a_background_command_printed_is_its_last_lines() {
        assert_eq!(last_lines("", 40), None);
        assert_eq!(last_lines(" \n\n  \n", 40), None, "only blanks is nothing printed yet");
        assert_eq!(last_lines("  ready on 4321\n\n", 40).as_deref(), Some("  ready on 4321"), "its own indent stays");
        let many: String = (1..=50).map(|n| format!("line {n}\n")).collect();
        let got = last_lines(&many, 40).unwrap();
        assert_eq!((got.lines().count(), got.lines().next(), got.lines().last()), (40, Some("line 11"), Some("line 50")));
    }

    #[test]
    fn a_command_waiting_at_a_question_in_its_terminal_says_to_answer_it_there() {
        let base = Session { status: PeerStatus::Needs, ..Session::new(Harness::Claude, "claude", "in") };
        let input = Session { excerpt: Some(format!("{TERMINAL_ASKS}`Continue? [y/N]`")), ..base.clone() };
        assert_eq!(
            input_note(&input).as_deref(),
            Some("A command it runs waits for you to type something in its terminal on its Mac: `Continue? [y/N]`. Answer it there: what you send here goes to the session, not the command.")
        );
        // What's typed here isn't its answer, so it sits at no prompt.
        assert!(!input.waits_at_a_prompt());
        assert_eq!(input_note(&Session { excerpt: Some(TERMINAL_ASKS.into()), ..base.clone() }).as_deref(), Some("A command it runs waits for you to type something in its terminal on its Mac. Answer it there: what you send here goes to the session, not the command."));
        // Not a call to allow, nor one that's stopped needing you.
        assert_eq!(input_note(&Session { excerpt: Some("Bash \u{b7} `ls`".into()), ..base.clone() }), None);
        assert_eq!(input_note(&Session { status: PeerStatus::Working, ..input }), None);
    }

    #[test]
    fn what_waits_on_you_past_a_prompt_is_a_terminal_a_helper_or_a_turn_gone_quiet() {
        let says = |excerpt: &str| Session { status: PeerStatus::Needs, excerpt: Some(excerpt.into()), ..Session::new(Harness::Claude, "claude", "in") };
        assert!(waits_elsewhere(&says(&format!("{TERMINAL_ASKS}`Continue? [y/N]`"))));
        assert!(waits_elsewhere(&says(&format!("{START_WAITS}Codex: Hooks need review"))));
        assert!(waits_elsewhere(&Session { stalled_since: Some(5), ..says("Asks you \u{b7} Which kettle?") }));
        // At a prompt, or its reply asks you something, is here to answer.
        assert!(!waits_elsewhere(&says("Asks you \u{b7} Which kettle?")) && !waits_elsewhere(&Session { asks: true, ..says("Shall I go on?") }));
    }

    #[test]
    fn a_helper_waiting_before_it_starts_says_to_answer_it_on_its_mac() {
        let base = Session { status: PeerStatus::Needs, ..Session::new(Harness::Claude, "claude", "in") };
        let start = Session { excerpt: Some(format!("{START_WAITS}Codex: Hooks need review")), ..base.clone() };
        assert_eq!(
            start_note(&start).as_deref(),
            Some("A helper it started waits in its terminal on its Mac before it starts. Codex: Hooks need review. Answer it there, from the helper's line under this session's title: what you send here goes to the session.")
        );
        // What's typed here goes to the session, not the helper: it sits at no prompt, and no turn
        // runs, so Stop and Send now don't show.
        assert!(!start.waits_at_a_prompt());
        assert!(!turn_running(&start));
        // Where its screen wasn't read, the Mac says it hasn't started; and words that end a
        // sentence of their own keep it.
        let unread = Session { excerpt: Some(format!("{START_WAITS}Codex hasn't started in Rex")), ..base.clone() };
        assert!(start_note(&unread).unwrap().contains(" Codex hasn't started in Rex. Answer it there"));
        let asks = Session { excerpt: Some(format!("{START_WAITS}Codex: Trust this folder?")), ..base.clone() };
        assert!(start_note(&asks).unwrap().contains(" Codex: Trust this folder? Answer it there"));
        assert!(start_note(&Session { excerpt: Some(START_WAITS.into()), ..base.clone() }).unwrap().starts_with("A helper it started waits in its terminal on its Mac before it starts. Answer it there"));
        // Not a command at a question, a call to allow, nor one that's stopped needing you.
        assert_eq!(start_note(&Session { excerpt: Some(format!("{TERMINAL_ASKS}`Continue? [y/N]`")), ..base.clone() }), None);
        assert_eq!(start_note(&Session { excerpt: Some("Bash \u{b7} `ls`".into()), ..base.clone() }), None);
        assert_eq!(start_note(&Session { status: PeerStatus::Working, ..start }), None);
    }

    #[test]
    fn an_api_error_that_ended_a_turn_says_what_went_wrong_and_offers_try_again() {
        use codealong_peer::model::{ApiError, ConnectionLost};
        let base = Session::new(Harness::Claude, "claude", "err");
        let error = Some(ApiError { at: 5, said: "529 Overloaded. This is a server-side issue, usually temporary. \n".into() });
        let overloaded = Session { api_error: error.clone(), ..base.clone() };
        assert_eq!(
            api_error_note(&overloaded, Status::Unread),
            Some(ApiErrorNote {
                says: "Its last turn ended on an API error: 529 Overloaded. This is a server-side issue, usually temporary.".into(),
                says_alone: "Its last turn ended on an API error: 529 Overloaded. This is a server-side issue, usually temporary. Send it something to try again.".into(),
                lost: false,
                button: Some("Try again".into()),
                message: TRY_AGAIN.into(),
            })
        );
        // A lost connection its Mac carries on by itself: Try now, and it says so either way.
        let lost = Session { api_error: Some(ApiError { at: 5, said: "No response from API".into() }), connection_lost: Some(ConnectionLost { at: 5, continues: true }), ..base.clone() };
        let note = api_error_note(&lost, Status::Unread).unwrap();
        assert_eq!(note.says, "Its last turn ended on an API error: No response from API. Codealong tells it to carry on once the API can be reached again.");
        assert_eq!(note.says_alone, note.says);
        assert_eq!((note.lost, note.button.as_deref()), (true, Some("Try now")));
        // A Mac from before 2026-11-11 sends only the lost connection, without its words.
        let older = Session { connection_lost: Some(ConnectionLost { at: 5, continues: false }), ..base.clone() };
        let note = api_error_note(&older, Status::Idle).unwrap();
        assert_eq!(note.says, "Its last turn ended because it couldn\u{2019}t reach its API: the machine slept, or the network dropped.");
        assert_eq!(note.says_alone, "Its last turn ended because it couldn\u{2019}t reach its API: the machine slept, or the network dropped. Send it something to try again.");
        // Words that are only spaces are none.
        let blank = Session { api_error: Some(ApiError { at: 5, said: " . ".into() }), ..older.clone() };
        assert_eq!(api_error_note(&blank, Status::Idle).map(|n| n.says), api_error_note(&older, Status::Idle).map(|n| n.says));
        // Archived, there's no button; working again, or with no error, there's no note.
        assert_eq!(api_error_note(&Session { archived: true, ..overloaded.clone() }, Status::Unread).and_then(|n| n.button), None);
        assert_eq!(api_error_note(&overloaded, Status::Working), None);
        assert_eq!(api_error_note(&base, Status::Unread), None);
    }

    #[test]
    fn a_turn_its_sign_in_ended_says_so_and_who_carries_it_on() {
        use codealong_peer::model::SignedOut;
        let base = Session::new(Harness::Claude, "claude2", "out");
        let out = |continues: bool, said: &str| Session { signed_out: Some(SignedOut { at: 5, said: said.into(), continues, read_out: None }), ..base.clone() };
        assert_eq!(
            signed_out_words(&out(true, "OAuth token revoked · Please run /login. "), Status::Unread, false).as_deref(),
            Some("Its last turn ended because claude2\u{2019}s sign-in was turned down: OAuth token revoked · Please run /login. Codealong tells it to carry on once the account is signed in again, which often comes right by itself in a minute or two.")
        );
        // Where its Mac won't carry it on, it's signed in there, and sent something.
        assert_eq!(
            signed_out_words(&out(false, " "), Status::Idle, false).as_deref(),
            Some("Its last turn ended because claude2\u{2019}s sign-in was turned down. Sign in to it on the Mac it runs on, then send it something to go on.")
        );
        // With Sign in… beside it, the sign-in goes without saying where.
        assert_eq!(
            signed_out_words(&out(false, " "), Status::Idle, true).as_deref(),
            Some("Its last turn ended because claude2\u{2019}s sign-in was turned down. Once you\u{2019}ve signed in, send it something to go on.")
        );
        // At work again it's past it; without one, there's nothing to say.
        assert_eq!(signed_out_words(&out(true, "Login expired"), Status::Working, false), None);
        assert_eq!(signed_out_words(&base, Status::Unread, false), None);
    }

    #[test]
    fn a_reply_whose_work_goes_on_later_is_offered_a_snooze_until_then() {
        use codealong_peer::model::SessionInsight;
        const NOW: i64 = 1_000_000_000;
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let read = |insight: SessionInsight| Session { insight: Some(insight), ..Session::new(Harness::Claude, "claude", "later") };
        let jev = read(SessionInsight { waits_until: Some(NOW + DAY), ..Default::default() });
        assert_eq!(
            suggested_snooze(&jev, false, false, NOW, true),
            Some(SuggestedSnooze {
                until: NOW + DAY,
                offered_till: NOW + DAY - SNOOZE_WORTH_MS,
                why: SnoozeWhy::Reply,
                because: "as Jev read its reply".into(),
                by: Some("Jev\u{2019}s read".into()),
                label: format!("Until {{at:{}}}, as Jev read its reply", NOW + DAY),
                button: None,
                does: None,
            })
        );
        // An agent's tag says who, and what it noted.
        let tagged = read(SessionInsight { waits_until: Some(NOW + DAY), by: Some("k".into()), by_title: Some("Orchestrator".into()), note: Some("The freeze lifts Monday.".into()), ..Default::default() });
        assert_eq!(suggested_snooze(&tagged, false, false, NOW, true).map(|s| (s.because, s.by)), Some(("as Orchestrator read its reply".into(), Some("Tagged by Orchestrator: The freeze lifts Monday.".into()))));
        let unnamed = read(SessionInsight { waits_until: Some(NOW + DAY), by: Some("k".into()), ..Default::default() });
        assert_eq!(suggested_snooze(&unnamed, false, false, NOW, true).map(|s| (s.because, s.by)), Some(("as an agent read its reply".into(), Some("Tagged by an agent".into()))));
        // Jev's day under a tag that read something else is Jev's, without the agent's note.
        let jevs_under_tag = read(SessionInsight { waits_by_jev: true, ..tagged.insight.clone().unwrap() });
        assert_eq!(suggested_snooze(&jevs_under_tag, false, false, NOW, true).map(|s| (s.because, s.by)), Some(("as Jev read its reply".into(), Some("Jev\u{2019}s read".into()))));
        // None beside a reply read as asking you something, which waits on you now, as a Mac
        // before the rule could send; one less sure it asks still offers it.
        assert_eq!(suggested_snooze(&read(SessionInsight { asks_you: Some(0.7), ..jev.insight.clone().unwrap() }), false, false, NOW, true), None);
        assert_eq!(suggested_snooze(&read(SessionInsight { asks_you: Some(0.9), ..tagged.insight.clone().unwrap() }), false, false, NOW, true), None);
        assert_eq!(suggested_snooze(&read(SessionInsight { asks_you: Some(0.2), ..jev.insight.clone().unwrap() }), false, false, NOW, true).map(|s| s.until), Some(NOW + DAY));
        // None once it's all but here or gone by, while it's snoozed or archived, and for a
        // reply that names no time.
        assert_eq!(suggested_snooze(&read(SessionInsight { waits_until: Some(NOW + SNOOZE_WORTH_MS), ..Default::default() }), false, false, NOW, true), None);
        assert_eq!(suggested_snooze(&read(SessionInsight { waits_until: Some(NOW - DAY), ..Default::default() }), false, false, NOW, true), None);
        assert_eq!(suggested_snooze(&jev, false, true, NOW, true), None);
        assert_eq!(suggested_snooze(&Session { archived: true, ..jev.clone() }, false, false, NOW, true), None);
        assert_eq!(suggested_snooze(&read(SessionInsight::default()), false, false, NOW, true), None);
        // Nor for an orchestrator's session, which isn't snoozed.
        let orchestrator = codealong_peer::model::Orchestrator { schedule: "s-1".into(), project: None, paused: false, looked_at: None };
        assert_eq!(suggested_snooze(&Session { orchestrator: Some(orchestrator), ..jev.clone() }, false, false, NOW, true), None);
        // A reply's time is offered while it works too.
        assert_eq!(suggested_snooze(&jev, true, false, NOW, true).map(|s| s.why), Some(SnoozeWhy::Reply));
        // Not for a bot's session, whose reply names when something it watches is due; a usage
        // limit that stopped it is still offered.
        let bot = Some(codealong_peer::model::SessionBot { id: "b-1".into(), slug: "watch".into(), name: "Watch".into(), emoji: None, n: 3, current: true, paused: false, asks_first: false, ..Default::default() });
        assert_eq!(suggested_snooze(&Session { bot: bot.clone(), ..jev.clone() }, false, false, NOW, true), None);
        let limit = SessionLimit { meter: Some("session".into()), resets_at: Some(NOW + DAY), spend_capped: false, at: NOW - 1, move_to: None, continues: false, model: None };
        assert_eq!(suggested_snooze(&Session { bot, limit: Some(limit), ..jev.clone() }, false, false, NOW, true).map(|s| s.why), Some(SnoozeWhy::Limit));
    }

    #[test]
    fn a_session_stopped_at_its_usage_limit_is_offered_a_snooze_until_it_lifts() {
        use codealong_peer::model::SessionInsight;
        const NOW: i64 = 1_000_000_000;
        const HOUR: i64 = 60 * 60 * 1000;
        const DAY: i64 = 24 * HOUR;
        let limit = SessionLimit { meter: Some("session".into()), resets_at: Some(NOW + 3 * HOUR), spend_capped: false, at: NOW - HOUR, move_to: None, continues: true, model: None };
        let stopped = Session { limit: Some(limit.clone()), ..Session::new(Harness::Claude, "claude", "limited") };
        assert_eq!(
            suggested_snooze(&stopped, false, false, NOW, true),
            Some(SuggestedSnooze {
                until: NOW + 3 * HOUR,
                offered_till: NOW + 3 * HOUR - SNOOZE_WORTH_MS,
                why: SnoozeWhy::Limit,
                because: "when its limit lifts".into(),
                by: None,
                label: format!("Until {{at:{}}}, when its limit lifts", NOW + 3 * HOUR),
                button: Some("Snooze until it lifts".into()),
                does: Some(format!("It leaves what waits on you until {{at:{}}}, when the limit lifts", NOW + 3 * HOUR)),
            })
        );
        // The limit's time comes ahead of a reply's (snooze.ts `suggestedSnooze`).
        let read_too = Session { insight: Some(SessionInsight { waits_until: Some(NOW + DAY), ..Default::default() }), ..stopped.clone() };
        assert_eq!(suggested_snooze(&read_too, false, false, NOW, true).map(|s| (s.why, s.until)), Some((SnoozeWhy::Limit, NOW + 3 * HOUR)));
        // Working again, or with the limit all but lifted, a reply's time is offered, if any.
        assert_eq!(suggested_snooze(&read_too, true, false, NOW, true).map(|s| s.why), Some(SnoozeWhy::Reply));
        assert_eq!(suggested_snooze(&stopped, true, false, NOW, true), None);
        let lifting = Session { limit: Some(SessionLimit { resets_at: Some(NOW + SNOOZE_WORTH_MS), ..limit.clone() }), ..read_too.clone() };
        assert_eq!(suggested_snooze(&lifting, false, false, NOW, true).map(|s| s.why), Some(SnoozeWhy::Reply));
        // A Mac before 0.34 offers the same lift, and none for a limit that doesn't say when it
        // lifts; none is offered one snoozed or archived.
        assert_eq!(suggested_snooze(&stopped, false, false, NOW, false).map(|s| (s.why, s.until)), Some((SnoozeWhy::Limit, NOW + 3 * HOUR)));
        let unsaid = Session { limit: Some(SessionLimit { resets_at: None, ..limit.clone() }), ..stopped.clone() };
        assert_eq!(suggested_snooze(&unsaid, false, false, NOW, false), None);
        assert_eq!(suggested_snooze(&stopped, false, true, NOW, true), None);
        assert_eq!(suggested_snooze(&Session { archived: true, ..stopped.clone() }, false, false, NOW, true), None);
    }

    #[test]
    fn a_session_out_of_credits_or_told_no_time_is_offered_a_snooze_until_it_has_room() {
        const NOW: i64 = 1_000_000_000_000;
        const HOUR: i64 = 60 * 60 * 1000;
        const DAY: i64 = 24 * HOUR;
        let lifts = NOW + DAY;
        let limit = SessionLimit { meter: Some("week".into()), resets_at: Some(lifts), spend_capped: true, at: NOW - HOUR, move_to: None, continues: false, model: None };
        let stopped = Session { limit: Some(limit.clone()), status: PeerStatus::Error, ..Session::new(Harness::Claude, "claude", "limited") };
        // Out of credits: buying more frees it before the limit lifts, which is the latest.
        let room = suggested_snooze(&stopped, false, false, NOW, true).unwrap();
        assert_eq!((room.why, room.until, room.label.as_str(), room.button.as_deref()), (SnoozeWhy::Room, lifts, "Until it has room", Some("Snooze until it has room")));
        assert_eq!(room.does.unwrap(), format!("It leaves what waits on you until its account has room again: once credits are bought, its spend limit is raised or a reset is used, and when the limit lifts, {{at:{lifts}}}, at the latest"));
        // No time said: a month after the refusal at the latest, and nothing once that's all but here.
        let unsaid = Session { limit: Some(SessionLimit { resets_at: None, spend_capped: false, meter: None, ..limit.clone() }), ..stopped.clone() };
        let month = NOW - HOUR + 31 * DAY;
        let room = suggested_snooze(&unsaid, false, false, NOW, true).unwrap();
        assert_eq!((room.why, room.until), (SnoozeWhy::Room, month));
        assert_eq!(room.does.unwrap(), format!("It leaves what waits on you until its account has room again: once another turn on it goes through or its usage reads room, and {{at:{month}}} at the latest"));
        let long_ago = Session { limit: Some(SessionLimit { at: NOW - 31 * DAY + 60_000, ..unsaid.limit.clone().unwrap() }), ..unsaid.clone() };
        assert_eq!(suggested_snooze(&long_ago, false, false, NOW, true), None);
        assert_eq!(suggested_snooze(&stopped, true, false, NOW, true), None);
        // A Mac before 0.34 snoozes until the lift: offered as that, and nothing for no time.
        assert_eq!(suggested_snooze(&stopped, false, false, NOW, false).map(|s| s.why), Some(SnoozeWhy::Limit));
        assert_eq!(suggested_snooze(&unsaid, false, false, NOW, false), None);
    }

    #[test]
    fn a_held_message_can_be_written_again_unless_it_only_names_part_of_itself() {
        assert_eq!(held_words("Run the tests").as_deref(), Some("Run the tests"));
        // Square brackets of its own are words like any.
        assert_eq!(held_words("See [Image] and [#3]").as_deref(), Some("See [Image] and [#3]"));
        assert_eq!(held_words("Look at [Image #1]"), None);
        assert_eq!(held_words("[Pasted text #2 +40 lines]"), None);
        assert_eq!(held_words("Before [...Truncated text #3 +9 lines] after"), None);
    }

    #[test]
    fn moved_to_the_top_goes_first_in_its_section_and_stays_in_it() {
        let raised = |row: SessionRow, at: i64, agent: bool| SessionRow { raised: Some(Raised::moved(at, agent)), ..row };
        let mut rows = [
            row("older", Status::Needs, 10, None, 0),
            row("newer", Status::Needs, 20, None, 0),
            raised(row("agents", Status::Needs, 30, None, 0), 900, true),
            raised(row("yours", Status::Needs, 40, None, 0), 100, false),
            // A move to the top leads Your turn too, ahead of a longer wait; but it's still Your turn.
            row("ended", Status::Unread, 5, None, 0),
            raised(row("read", Status::Unread, 50, None, 0), 100, false),
        ];
        rows.sort_by(inbox_order);
        assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["yours", "agents", "older", "newer", "read", "ended"]);
    }

    #[test]
    fn an_archived_session_is_called_where_its_mac_brings_it_back() {
        let of = |change: fn(&mut Session)| {
            let mut s = Session { archived: true, status: PeerStatus::Idle, ..Session::new(Harness::Claude, "claude", "a") };
            change(&mut s);
            s
        };
        let talks = |s: &Session, app: &str| super::talks(s, app, &[]);
        assert!(talks(&of(|_| ()), "0.64.0") && !talks(&of(|_| ()), "0.63.0"));
        assert!(talks(&of(|s| s.archived = false), "0.61.0"));
        // What went on elsewhere isn't brought back for it, nor what a bot has gone on from, whether
        // or not it says it was the bot's.
        assert!(!talks(&of(|s| s.moved_to = Some("claude:claude:b".into())), "0.64.0"));
        let kept = |key: &str| codealong_peer::api::BotCard { id: "b-1".into(), kept: Some(key.into()), ..Default::default() };
        assert!(!super::talks(&of(|_| ()), "0.64.0", &[kept("claude:claude:a")]) && super::talks(&of(|_| ()), "0.64.0", &[kept("claude:claude:b")]));
        let past: codealong_peer::api::BotCard = serde_json::from_value(serde_json::json!({ "id": "b-1", "past": [{ "key": "claude:claude:a" }] })).unwrap();
        assert!(!super::talks(&of(|_| ()), "0.64.0", &[past]));
        // One that waits on an answer can be called, but begins to listen only once it has it.
        let lane = |s: Session| { let mut l = codealong_peer::model::Lane::new("/src/app", "App", "app"); l.sessions = vec![s]; l };
        let mac = codealong_peer::client::Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.64.0".into(), loading: false, linked_back: true };
        let row = |s: Session| session_rows(&[(mac.clone(), &codealong_peer::feed::Replica { lanes: vec![lane(s)], ..Default::default() })], true).remove(0);
        let waits = row(of(|s| s.status = PeerStatus::Needs));
        assert!(waits.archived && waits.calls && !waits.listens);
        assert!(row(of(|_| ())).listens);
        assert!(!talks(&of(|s| s.bot = Some(codealong_peer::model::SessionBot { id: "b-1".into(), slug: "kestrel".into(), name: "Kestrel".into(), current: false, n: 1, emoji: None, paused: false, asks_first: false, ..Default::default() })), "0.64.0"));
    }

    /// The main repo's overlays.rs `everything_ahead_of_the_rest_goes_in_one_order`.
    #[test]
    fn everything_ahead_of_the_rest_goes_in_one_order() {
        let up = |key: &str, since: i64, kind: RaisedAs, at: i64, agent: bool| SessionRow { raised: Some(Raised::moved(at, agent).as_a(kind)), ..row(key, Status::Needs, since, None, 0) };
        let mut rows = [
            row("rest-new", Status::Needs, 999, None, 0),
            row("rest-old", Status::Needs, 1, None, 0),
            up("moved-by-agent-old", 2, RaisedAs::Move, 930, true),
            up("moved-by-agent", 990, RaisedAs::Move, 995, true),
            // Urgent ones are equal, whoever said so and whenever: the longest wait first.
            up("urgent-new", 980, RaisedAs::Urgent, 100, true),
            up("urgent-old", 3, RaisedAs::Urgent, 995, false),
            // So are Loud ones.
            up("loud-new", 985, RaisedAs::Loud, 0, false),
            up("loud-old", 6, RaisedAs::Loud, 995, false),
            up("paged-old", 4, RaisedAs::Paged, 700, true),
            up("paged", 970, RaisedAs::Paged, 900, true),
            up("yours-old", 5, RaisedAs::Move, 600, false),
            up("yours", 960, RaisedAs::Move, 800, false),
        ];
        rows.sort_by(inbox_order);
        assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["yours", "yours-old", "paged", "paged-old", "urgent-old", "urgent-new", "loud-old", "loud-new", "moved-by-agent", "moved-by-agent-old", "rest-old", "rest-new"]);
    }

    #[test]
    fn a_finished_turn_comes_after_the_rest_of_your_turn_but_not_ahead_of_one_moved_up() {
        let finished = |row: SessionRow| SessionRow { waits_finished: true, ..row };
        let mut rows = [
            finished(row("done-new", Status::Unread, 90, None, 0)),
            row("ended", Status::Unread, 50, None, 0),
            finished(SessionRow { raised: Some(Raised::moved(1, false)), ..row("done-up", Status::Unread, 10, None, 0) }),
            row("older", Status::Unread, 20, None, 0),
        ];
        rows.sort_by(inbox_order);
        assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["done-up", "older", "ended", "done-new"]);
    }

    #[test]
    fn archived_sessions_a_mac_serves_when_asked_are_listed_with_its_feed_once_read() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::Lane;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let s = |id: &str| Session { last_prompt_at: now_ms(), ..Session::new(Harness::Claude, "claude", id) };
        let mut lane = Lane::new("/src/app", "App", "app");
        lane.sessions = vec![s("live")];
        let replica = Replica { lanes: vec![lane], archived_on_demand: true, archived_counts: [("/src/app".to_string(), 2)].into(), ..Replica::default() };
        let entry = |lane: &Lane, id: &str| (archive::Entry { lane: lane.clone(), session: Session { archived: true, ..s(id) } }, serde_json::json!({ "id": id }));
        // One archived in a worktree the feed lists (its header as it was when archived), one in
        // a worktree it no longer lists, and one brought back since it was read.
        let (header, gone) = (Lane::new("/src/app", "Elsewhere", "stale"), Lane::new("/src/old", "App", "old"));
        let mut kept = archive::Archive::default();
        let asked: Vec<String> = ["a", "b", "live"].map(|id| format!("claude:claude:{id}")).to_vec();
        kept.take_named("m", &asked, Some(vec![entry(&header, "a"), entry(&gone, "b"), entry(&header, "live")]), std::time::Instant::now());
        let rows = session_rows_with(&[(mac.clone(), &replica)], true, &kept);
        let by = |id: &str| rows.iter().find(|r| r.key == format!("@m:claude:claude:{id}")).cloned().unwrap();
        let a = by("a");
        assert!(a.archived);
        assert_eq!((a.repo.as_str(), a.project.as_str(), a.mark), ("app", "App", Mark::Archived), "in the worktree the feed lists");
        assert_eq!(by("b").repo, "old", "as its Mac sent it");
        assert!(!by("live").archived, "what the feed lists goes over what was read before");
        assert_eq!(rows.iter().filter(|r| r.key == "@m:claude:claude:live").count(), 1);
        // The list leaves them out, as it leaves out archived ones a feed lists.
        assert_eq!(session_rows_with(&[(mac.clone(), &replica)], false, &kept).iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["@m:claude:claude:live"]);
        // A Mac gone back to a build that lists them itself, or with none archived now, says
        // what it has: what was read of it before isn't listed.
        let older = Replica { archived_on_demand: false, ..replica.clone() };
        let none_left = Replica { archived_counts: [("App".to_string(), 0)].into(), ..replica.clone() };
        for r in [&older, &none_left] {
            assert_eq!(session_rows_with(&[(mac.clone(), r)], true, &kept).iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["@m:claude:claude:live"]);
        }
    }

    #[test]
    fn a_link_by_a_whole_key_is_asked_of_the_macs_that_serve_archived_sessions() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |short: &str| Device { key: format!("{short}-key"), short: short.into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let (serving, older) = (Replica { archived_on_demand: true, ..Replica::default() }, Replica::default());
        let feeds = [(mac("n"), &serving), (mac("o"), &older), (mac("p"), &serving)];
        // Written with its Mac, it's that Mac's; else on the Mac whose conversation has it, else on
        // any that serves them. A name short of a whole key isn't asked for.
        assert_eq!(archived_link_keys(&feeds, "@o:claude:claude:abc", None), ["@o:claude:claude:abc"]);
        assert_eq!(archived_link_keys(&feeds, "claude:claude:abc", Some("p")), ["@p:claude:claude:abc"]);
        assert_eq!(archived_link_keys(&feeds, "claude:claude:abc", Some("o")), Vec::<String>::new());
        assert_eq!(archived_link_keys(&feeds, "claude:claude:abc", None), ["@n:claude:claude:abc", "@p:claude:claude:abc"]);
        assert_eq!(archived_link_keys(&feeds, "abc12", None), Vec::<String>::new());
    }

    #[test]
    fn a_session_says_what_the_mac_says_of_it_set_aside_finished_or_hearing() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::Finished;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let s = |id: &str, status: PeerStatus| Session { status, last_prompt_at: now_ms(), ..Session::new(Harness::Claude, "claude", id) };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            // Set aside while it needs you: listed with what's working, drawn waiting.
            Session { aside: Some(5), excerpt: Some("Bash · `make`".into()), ..s("aside", PeerStatus::Needs) },
            // Set aside once, but its side conversation's done and it's Your turn: as it is.
            Session { aside: Some(5), ..s("over", PeerStatus::Unread) },
            Session { reading: Some(5), ..s("reading", PeerStatus::Unread) },
            Session { reading: Some(5), ..s("read-needs", PeerStatus::Needs) },
            Session { finished: Some(Finished { sure: true, why: vec!["#12 merged".into(), "todo done".into()] }), ..s("done", PeerStatus::Unread) },
            Session { finished: Some(Finished { sure: false, why: vec!["its reply reads as done".into()] }), ..s("looks", PeerStatus::Idle) },
            // Sent a prompt since: working, and no longer finished.
            Session { finished: Some(Finished { sure: true, why: vec!["#12 merged".into()] }), ..s("again", PeerStatus::Working) },
            Session { listening: true, ..s("hears", PeerStatus::Working) },
            // Hearing, but it needs you: that shows.
            Session { listening: true, excerpt: Some("Bash · `make`".into()), ..s("hears-needs", PeerStatus::Needs) },
            Session { agents: vec!["Review".into()], ..s("agents", PeerStatus::Working) },
            Session { stalled_since: Some(1), ..s("stuck", PeerStatus::Working) },
            Session { asks: true, excerpt: Some("Asks you · Want the PR?".into()), ..s("asks", PeerStatus::Needs) },
        ];
        let mut put_away = codealong_peer::model::Lane::new("/src/old", "App", "old");
        put_away.sessions = vec![Session { archived: true, ..s("archived", PeerStatus::Idle) }, Session { archived: true, ..s("archived-working", PeerStatus::Working) }];
        let replica = Replica { lanes: vec![lane, put_away], ..Replica::default() };
        let rows = session_rows(&[(mac, &replica)], true);
        let by = |id: &str| rows.iter().find(|r| r.key == format!("@m:claude:claude:{id}")).unwrap().clone();

        let aside = by("aside");
        assert!(aside.aside);
        assert_eq!((aside.section, aside.mark), (InboxSection::Working, Mark::Waiting));
        assert!(aside.at_a_prompt, "it still waits at its prompt, for when it's back");
        let over = by("over");
        assert!(!over.aside);
        assert_eq!((over.section, over.mark), (InboxSection::YourTurn, Mark::Unread));
        // Its reply waits a moment to be read: with what's working, and drawn so.
        let read = by("reading");
        assert!(read.reading && !read.aside);
        assert_eq!((read.status, read.section, read.mark), (Status::Unread, InboxSection::Working, Mark::Working));
        // Read, it's anything but Your turn: as it is.
        let read_needs = by("read-needs");
        assert!(!read_needs.reading);
        assert_eq!((read_needs.section, read_needs.mark), (InboxSection::NeedsYou, Mark::Needs));

        let done = by("done");
        assert!(done.waits_finished);
        assert_eq!(done.finished.as_ref().map(|f| (f.sure, f.label.as_str())), Some((true, "Finished")));
        assert_eq!(done.finished.unwrap().says, "Finished: #12 merged, todo done.");
        let looks = by("looks");
        assert!(!looks.waits_finished, "seen already, it's not yours to read");
        assert_eq!(looks.finished.map(|f| (f.sure, f.label)), Some((false, "Looks finished".to_string())));
        assert_eq!(by("again").finished, None);

        assert_eq!(by("hears").mark, Mark::Hearing);
        assert!(by("hears").listening);
        assert_eq!(by("hears-needs").mark, Mark::Needs);
        assert_eq!(by("agents").mark, Mark::Waiting);
        assert_eq!(by("stuck").mark, Mark::Stuck);
        assert!(!by("asks").at_a_prompt, "a reply that asks you something sits at no prompt");
        assert_eq!(by("asks").mark, Mark::Needs);
        assert_eq!(by("archived").mark, Mark::Archived);
        assert_eq!(by("archived-working").mark, Mark::Working, "archiving ends nothing: one at work shows that");
    }

    #[test]
    fn a_mac_sends_what_some_page_follows_and_a_page_lets_go_of_its_own_alone() {
        let mut leases = Vec::new();
        assert_eq!(leased(&mut leases, "a", 1, true), ["a"]);
        assert_eq!(leased(&mut leases, "b", 2, true), ["a", "b"]);
        // The same session's page again, over the other: and asked again, the same lease.
        assert_eq!(leased(&mut leases, "a", 3, true), ["a", "b"]);
        assert_eq!(leased(&mut leases, "a", 3, true), ["a", "b"]);
        // The first page's late letting go leaves the newer one's.
        assert_eq!(leased(&mut leases, "a", 1, false), ["b", "a"]);
        assert_eq!(leased(&mut leases, "a", 3, false), ["b"]);
        assert_eq!(leased(&mut leases, "b", 2, false), Vec::<String>::new());
        // Letting go of what was never held changes nothing.
        assert_eq!(leased(&mut leases, "c", 9, false), Vec::<String>::new());
    }

    #[test]
    fn a_turn_runs_while_it_works_is_stuck_or_holds_for_your_answer_at_a_prompt() {
        let s = |status| Session { status, ..Session::new(Harness::Claude, "claude", "a") };
        assert!(turn_running(&s(PeerStatus::Working)));
        assert!(turn_running(&Session { excerpt: Some("Bash · `make`".into()), ..s(PeerStatus::Needs) }));
        assert!(turn_running(&Session { stalled_since: Some(1), ..s(PeerStatus::Working) }));
        // Its turn ended: on a reply that asks you, or leaving work in the background.
        assert!(!turn_running(&Session { asks: true, excerpt: Some("Asks you · Want the PR?".into()), ..s(PeerStatus::Needs) }));
        assert!(!turn_running(&Session { background: Some("make watch".into()), ..s(PeerStatus::Working) }));
        assert!(!turn_running(&Session { agents: vec!["Review".into()], ..s(PeerStatus::Working) }));
        // A command left in the background that sits still is stuck, its turn still over.
        assert!(!turn_running(&Session { stalled_since: Some(1), background: Some("acme login".into()), ..s(PeerStatus::Needs) }));
        for over in [PeerStatus::Unread, PeerStatus::Idle, PeerStatus::Stopped, PeerStatus::Error] {
            assert!(!turn_running(&s(over)));
        }
    }

    #[test]
    fn a_box_says_a_session_that_waits_on_its_background_takes_a_prompt_as_a_new_turn() {
        let s = Session { status: PeerStatus::Working, live: true, agents: vec!["Review".into()], ..Session::new(Harness::Claude, "claude", "a") };
        assert_eq!(placeholder(&s, Some(&Way::Background), None, false), "Send to claude via its background job");
        let turn = Session { agents: vec![], ..s.clone() };
        assert_eq!(placeholder(&turn, Some(&Way::Background), None, false), "Send to claude via its background job: it takes this in as it works");
        // Codealong runs it: a Mac since 0.46 sends it in at once, though its agent holds the turn
        // open for what it left running, unless messages wait already; one before holds it.
        let hosted = Session { hosted: true, ..s };
        assert_eq!(placeholder(&hosted, None, None, true), "Send to claude");
        assert_eq!(placeholder(&hosted, None, None, false), "Send to claude: it takes this after its current turn");
        let waiting = Session { queued: vec![codealong_peer::model::QueuedMessage::new("q", 5, "And this")], ..hosted.clone() };
        assert_eq!(placeholder(&waiting, None, None, true), "Send to claude: it takes this after its current turn");
        assert_eq!(placeholder(&Session { agents: vec![], ..hosted }, None, None, true), "Send to claude: it takes this after its current turn");
    }

    #[test]
    fn a_link_names_a_session_on_the_mac_it_was_written_on() {
        let on = |key: &str, id: &str| SessionRow { id: id.into(), ..row(key, Status::Idle, 0, None, 0) };
        let rows = vec![on("@aaa:claude:claude:abc-1", "abc-1"), on("@aaa:codex:work:7f3a", "7f3a"), on("@bbb:claude:claude:abc-2", "abc-2"), on("@bbb:claude:claude:xyz", "xyz")];
        let named = |name: &str, mac: Option<&str>| session_named_in(&rows, name, mac);
        // By its key on its Mac, by its id, or the start of only one's.
        assert_eq!(named("claude:claude:abc-1", Some("aaa")).as_deref(), Some("@aaa:claude:claude:abc-1"));
        assert_eq!(named("7f3a", Some("aaa")).as_deref(), Some("@aaa:codex:work:7f3a"));
        assert_eq!(named("codex:work", Some("aaa")).as_deref(), Some("@aaa:codex:work:7f3a"));
        // Only that Mac's: another's of the same start isn't, and one on another Mac is named
        // with it.
        assert_eq!(named("claude:claude:abc", Some("aaa")).as_deref(), Some("@aaa:claude:claude:abc-1"));
        assert_eq!(named("xyz", Some("aaa")), None);
        assert_eq!(named("@bbb:claude:claude:xyz", Some("aaa")).as_deref(), Some("@bbb:claude:claude:xyz"));
        // From elsewhere, any Mac's, as long as only one's.
        assert_eq!(named("xyz", None).as_deref(), Some("@bbb:claude:claude:xyz"));
        assert_eq!(named("claude:claude:abc", None), None);
        assert_eq!(named("", Some("aaa")), None);
    }

    /// A link read in a conversation of a Mac that isn't linked any more names nothing, rather
    /// than a session of the same name on another Mac; one written with its Mac still names it.
    #[test]
    fn a_link_from_a_mac_no_longer_linked_names_nothing_elsewhere() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |short: &str| Device { key: format!("key-{short}"), short: short.into(), name: short.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let replica = Replica::default();
        let feeds = [(mac("bbb"), &replica)];
        assert_eq!(link_mac(&feeds, Some("key-bbb"), "xyz"), Some(Some("bbb".into())));
        assert_eq!(link_mac(&feeds, None, "xyz"), Some(None));
        assert_eq!(link_mac(&feeds, Some("key-aaa"), "xyz"), None);
        assert_eq!(link_mac(&feeds, Some("key-aaa"), "@bbb:claude:claude:xyz"), Some(None));
    }

    /// A link to a bot opens the session it keeps going on the Mac whose conversation has the link,
    /// as the Mac's codealongLinks.ts `remoteBotSession` reads one from another Mac's: by its slug
    /// or id, the start of only one bot's, or its name; never an archived session or another
    /// Mac's bot of the same slug.
    #[test]
    fn a_link_to_a_bot_names_the_session_it_keeps_going() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::SessionBot;
        let mac = |short: &str| Device { key: format!("key-{short}"), short: short.into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let bot = |id: &str, slug: &str, name: &str, n: u32, current: bool| Some(SessionBot { id: id.into(), slug: slug.into(), name: name.into(), emoji: None, n, current, paused: false, asks_first: false, ..Default::default() });
        let session = |id: &str, b| Session { bot: b, ..Session::new(Harness::Claude, "claude", id) };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            session("one", bot("b-0a1b2c3d", "ops-watch", "Ops watch", 1, false)),
            session("two", bot("b-0a1b2c3d", "ops-watch", "Ops watch", 2, true)),
            session("old", bot("b-9f8e7d6c", "triage", "Triage", 1, true)),
            session("plain", None),
        ];
        lane.sessions[2].archived = true;
        let mut other = codealong_peer::model::Lane::new("/src/web", "Web", "web");
        other.sessions = vec![session("elsewhere", bot("b-5a5a5a5a", "ops-watch", "Ops watch", 1, true)), session("orch", bot("b-11112222", "opsy", "Opsy", 1, true))];
        let (a, b) = (Replica { lanes: vec![lane], ..Replica::default() }, Replica { lanes: vec![other], ..Replica::default() });
        let feeds = [(mac("aaa"), &a), (mac("bbb"), &b)];
        let named = |name: &str, on: Option<&str>| bot_session_in(&feeds, name, on);
        // Its current session, by slug, handle, id or name, on the Mac the link was written on.
        for name in ["ops-watch", "bot:ops-watch", "BOT:Ops-Watch", "b-0a1b2c3d", "Ops Watch"] {
            assert_eq!(named(name, Some("aaa")).as_deref(), Some("@aaa:claude:claude:two"), "{name}");
        }
        assert_eq!(named("ops", Some("aaa")).as_deref(), Some("@aaa:claude:claude:two"));
        // Not an archived one's, nor one that isn't a bot's.
        assert_eq!(named("triage", Some("aaa")), None);
        assert_eq!(named("plain", Some("aaa")), None);
        // On another Mac, its own bot of that slug; from elsewhere, none where two bots fit.
        assert_eq!(named("ops-watch", Some("bbb")).as_deref(), Some("@bbb:claude:claude:elsewhere"));
        assert_eq!(named("ops", Some("bbb")), None);
        assert_eq!(named("ops-watch", None), None);
        assert_eq!(named("opsy", None).as_deref(), Some("@bbb:claude:claude:orch"));
        assert_eq!(named("bot:", Some("aaa")), None);
        // A Mac that isn't linked has none.
        assert_eq!(named("ops-watch", Some("zzz")), None);
    }

    #[test]
    fn every_session_has_a_row_when_asked_for_and_the_lists_rows_stay_as_they_were() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::SessionOrigin as Origin;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        // A headless run of an archived session.
        let run = Session { headless: true, origin: Some(Origin { key: "claude:claude:old".into(), how: OriginHow::Started }), ..Session::new(Harness::Claude, "claude", "run") };
        lane.sessions = vec![Session { archived: true, ..Session::new(Harness::Claude, "claude", "old") }, Session::new(Harness::Claude, "claude", "new"), run];
        // A worktree in no project, which the list leaves out while nothing in it needs you.
        let mut scratch = codealong_peer::model::Lane::new("/scratch", "Elsewhere", "scratch");
        scratch.hidden = true;
        scratch.sessions = vec![Session { status: PeerStatus::Working, ..Session::new(Harness::Claude, "claude", "aside") }];
        let replica = Replica { lanes: vec![lane, scratch], ..Replica::default() };
        let feeds = [(mac, &replica)];
        let keys = |rows: &[SessionRow]| rows.iter().map(|r| (r.key.trim_start_matches("@m:claude:claude:").to_string(), r.archived)).collect::<Vec<_>>();
        let listed = all_rows(&feeds);
        assert_eq!(keys(&listed), [("new".to_string(), false), ("run".into(), false)]);
        // Sessions includes the unfiled worktree and its pill, but not the archive.
        assert_eq!(keys(&unarchived_rows(&feeds)), [("new".to_string(), false), ("run".into(), false), ("aside".into(), false)]);
        assert_eq!(session_projects(&feeds, &[]), ["App", "Elsewhere"]);
        assert_eq!(quick::working_in(&feeds, &["Elsewhere".into()]), 1);
        let every = session_rows(&feeds, true);
        assert_eq!(keys(&every), [("new".to_string(), false), ("run".into(), false), ("old".into(), true), ("aside".into(), false)]);
        // The run is listed as a session of its own either way, and the archived one counts none.
        assert_eq!(every[..2], listed[..]);
        assert!(!every[1].unattended);
        assert_eq!(every[2].runs, None);
    }

    #[test]
    /// A session Codealong runs takes a switch mid-turn only from a Mac that holds one for its next
    /// turn (0.32); from one before, it waits for the turn to end, as that Mac says.
    fn a_switch_mid_turn_is_held_only_where_its_mac_holds_it() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |app: &str| Device { key: app.into(), short: app.into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![Session { hosted: true, live: true, ..Session::new(Harness::Claude, "claude", "hosted") }, Session { live: true, ..Session::new(Harness::Claude, "claude", "terminal") }];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let queues = |app: &str| session_rows(&[(mac(app), &replica)], true).iter().map(|r| r.queues_switches).collect::<Vec<_>>();
        assert_eq!(queues("0.32.0"), [true, false]);
        assert_eq!(queues("0.31.1"), [false, false]);
    }

    #[test]
    /// A session Codealong runs switches its model or effort while it isn't running only on a Mac
    /// that picks it up again to (0.33); one in a terminal never does. On such a Mac a usage
    /// limit's stop says who has room whatever its harness, as only Claude Code's did before.
    fn a_stopped_session_codealong_runs_switches_and_any_limit_says_who_has_room_from_0_33() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |app: &str| Device { key: app.into(), short: app.into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        let limit = SessionLimit { meter: Some("session".into()), resets_at: Some(i64::MAX / 2), spend_capped: false, at: 1, move_to: Some("claude2".into()), continues: false, model: None };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { hosted: true, ..Session::new(Harness::Codex, "codex", "hosted") },
            Session::new(Harness::Claude, "claude", "terminal"),
            Session { limit: Some(limit.clone()), ..Session::new(Harness::Codex, "codex", "limited") },
            Session { limit: Some(limit), ..Session::new(Harness::Claude, "claude", "claude-limited") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = |app: &str| session_rows(&[(mac(app), &replica)], true);
        let row = |rows: &[SessionRow], id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).cloned().unwrap();
        let room = |rows: &[SessionRow], id: &str| row(rows, id).limit.unwrap().says.contains("claude2 has room: move it there on its Mac to go on now.");
        let (new, old) = (rows("0.33.0"), rows("0.32.0"));
        assert!(row(&new, "hosted").switches_stopped && !row(&new, "terminal").switches_stopped);
        assert!(!row(&old, "hosted").switches_stopped);
        // Another provider's account may be the one with room on a 0.33 Mac (start.rs
        // `limit_moves`), so the words go by the Mac, not the harness.
        assert!(room(&new, "limited") && room(&new, "claude-limited"));
        assert!(!room(&old, "limited") && room(&old, "claude-limited"));
        assert!(!row(&old, "limited").limit.unwrap().says.contains("No other account"));
    }

    #[test]
    /// What Codealong holds for a session it runs can be taken out whether or not its agent takes a
    /// message mid-turn; Send now still goes by `steerable`. What it gave back is listed for the
    /// box, and one cut off is carried on in Codealong from 0.41, while it isn't running.
    fn codealong_held_messages_come_out_and_a_cut_off_one_carries_on_from_0_41() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::QueuedMessage;
        let mac = |app: &str| Device { key: app.into(), short: app.into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        let held = |id: &str| QueuedMessage::new(id, 1, format!("Message {id}"));
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { hosted: true, live: true, status: codealong_peer::model::Status::Working, queued: vec![held("q-1")], ..Session::new(Harness::Codex, "codex", "hosted") },
            Session { live: true, status: codealong_peer::model::Status::Working, steerable: true, queued: vec![held("q-2")], ..Session::new(Harness::Codex, "codex", "app") },
            Session { live: true, status: codealong_peer::model::Status::Working, queued: vec![held("q-3")], ..Session::new(Harness::Claude, "claude", "terminal") },
            Session { hosted: true, cut_off: Some(5), returned_queued: vec![held("q-4"), held("q-5")], ..Session::new(Harness::Claude, "claude", "cut") },
            Session { hosted: true, live: true, cut_off: Some(5), ..Session::new(Harness::Claude, "claude", "cut-live") },
            Session { cut_off: Some(5), ..Session::new(Harness::Claude, "claude", "cut-terminal") },
            Session { live: true, stalled_since: Some(5), ..Session::new(Harness::Claude, "claude", "stuck") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = |app: &str| session_rows(&[(mac(app), &replica)], true);
        let row = |rows: &[SessionRow], id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).cloned().unwrap();
        let (new, old) = (rows("0.41.0"), rows("0.40.0"));
        let takes = |id: &str| (row(&new, id).unqueues, row(&new, id).steerable);
        assert_eq!([takes("hosted"), takes("app"), takes("terminal")], [(true, false), (true, true), (false, false)]);
        assert_eq!(row(&new, "cut").returned.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["Message q-4", "Message q-5"]);
        assert!(row(&new, "cut").carries_on && row(&new, "cut").cut_off.is_some());
        // Running again, in a terminal, or on a Mac with no such Carry on: the note alone.
        assert!(!row(&new, "cut-live").carries_on && !row(&new, "cut-terminal").carries_on && !row(&old, "cut").carries_on);
        assert!(row(&old, "cut").cut_off.is_some());
        // A message to one working or stuck mid-turn waits on that turn; to one idle, it starts one.
        assert!(row(&new, "hosted").mid_turn && row(&new, "stuck").mid_turn && !row(&new, "cut").mid_turn);
        // One of yours is yours to edit; another session's is its card, with nothing to edit.
        let plain = &row(&new, "hosted").queued[0];
        assert!(plain.not_yours.is_none() && plain.words.as_deref() == Some("Message q-1"));
    }

    /// A session whose account's sign-in was turned down is offered Sign in… beside that, where
    /// its Mac lists the account as wanting it and can sign it in for the phone now.
    #[test]
    fn a_signed_out_session_offers_its_accounts_sign_in_where_its_mac_can() {
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{SignedOut, Usage};
        let usage = Usage { account: "claude".into(), harness: Harness::Claude, plan: None, meters: Vec::new(), as_of: None, error: None, needs_sign_in: true, loading: false, no_limits: false, preferred: false, rate_limited: false, extra_usable: None, signed_in_as: None };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![Session { status: PeerStatus::Idle, signed_out: Some(SignedOut { at: 5, said: String::new(), continues: false, read_out: None }), ..Session::new(Harness::Claude, "claude", "out") }];
        let replica = Replica { lanes: vec![lane], usage: vec![usage], ..Replica::default() };
        let mac = |app: &str, remote_control: bool| codealong_peer::client::Device { key: "m".into(), short: "m".into(), name: "Studio".into(), online: true, since: None, last_seen: None, remote_control, app: app.into(), loading: false, linked_back: true };
        let row = |app: &str, remote_control: bool| session_rows(&[(mac(app, remote_control), &replica)], true).pop().unwrap();
        let here = row("0.42.0", true);
        assert_eq!(here.sign_in.map(|a| a.name), Some("claude".to_string()));
        assert!(here.signed_out.unwrap().ends_with("Once you\u{2019}ve signed in, send it something to go on."));
        // Signed in again, it still says to send it something, beside Sign in, until something is.
        let mut again = replica.clone();
        again.usage[0].needs_sign_in = false;
        again.usage[0].signed_in_as = Some(codealong_peer::model::SignedInAs { email: Some("me@example.com".into()), ..Default::default() });
        assert_eq!(again.usage[0].signed_in(), Some(true));
        let row_again = session_rows(&[(mac("0.42.0", true), &again)], true).pop().unwrap();
        assert!(row_again.sign_in.is_some_and(|a| !a.signed_out));
        assert!(row_again.signed_out.unwrap().ends_with("Once you\u{2019}ve signed in, send it something to go on."));
        // Where it doesn't let the phone act, it's signed in on the Mac itself.
        let there = row("0.42.0", false);
        assert!(there.sign_in.is_none());
        assert!(there.signed_out.unwrap().contains("Sign in to it on the Mac it runs on"));
    }

    /// Another session's message a session holds shows as its card will once it goes in: the
    /// sender (a link where this phone lists it on that Mac), FYI, and its words without the byline
    /// written for the agent that gets it; never offered to edit.
    #[test]
    fn another_sessions_held_message_is_its_card() {
        use codealong_peer::feed::Replica;
        use codealong_peer::model::QueuedMessage;
        let agents = |from: &str, key: Option<&str>, fyi: bool| QueuedMessage {
            said: Some("Merged **#12**; rebase onto main.".into()),
            from: Some(from.into()),
            from_key: key.map(String::from),
            fyi,
            ..QueuedMessage::new("q-1", 5, "Message from session “Fix” (claude:claude:fix):\n\nMerged **#12**; rebase onto main.")
        };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { live: true, status: codealong_peer::model::Status::Working, steerable: true, queued: vec![agents("Fix", Some("claude:claude:fix"), true)], ..Session::new(Harness::Claude, "claude", "app") },
            Session { title: "Fix it".into(), ..Session::new(Harness::Claude, "claude", "fix") },
            Session { live: true, status: codealong_peer::model::Status::Working, queued: vec![agents("Gone", Some("claude:claude:gone"), false)], ..Session::new(Harness::Claude, "claude", "other") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = session_rows(&[(codealong_peer::client::Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.42.0".into(), loading: false, linked_back: true }, &replica)], true);
        let held = |id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).unwrap().queued[0].clone();
        let app = held("app");
        let card = app.not_yours.clone().unwrap();
        assert_eq!(card.said, "Merged **#12**; rebase onto main.");
        assert_eq!((card.card.title.as_str(), card.card.line.as_deref(), card.card.fyi, card.card.whole), ("[Fix](codealong://session/claude:claude:fix)", Some("Merged #12; rebase onto main."), true, false));
        assert_eq!(app.words, None);
        assert_eq!(held("other").not_yours.unwrap().card.title, "Gone");
    }

    /// Codealong's own message a session holds (a PR's news waiting for its turn to end) shows as
    /// Codealong's card will once it goes in, by the line its Mac wrote for it, never offered to
    /// edit (the Mac's ThreadRows.tsx `heldItem`); one listed by its header alone, and one from a
    /// Mac before 2026-12-05, which doesn't say, shows as listed.
    #[test]
    fn codealongs_own_held_message_is_its_card() {
        use codealong_peer::feed::Replica;
        use codealong_peer::glance::{About, Glance, Part, Pr};
        use codealong_peer::model::{OwnMessage, QueuedMessage};
        let text = "[Codealong \u{b7} PR news \u{b7} not from your user; reply here]\nOn your PR #7 \u{201c}Fix it\u{201d} (https://github.com/o/r/pull/7):\n- ken approved it.";
        let said = "On your PR #7 \u{201c}Fix it\u{201d} (https://github.com/o/r/pull/7):\n- ken approved it.";
        let glance = Glance { about: About::Pr, pr: Some(Pr { number: 7, title: "Fix it".into(), url: Some("https://github.com/o/r/pull/7".into()) }), parts: vec![Part { line: "ken approved it".into(), ..Part::default() }], ..Glance::default() };
        let own = QueuedMessage { own: Some(OwnMessage { glance, said: said.into() }), ..QueuedMessage::new("q-1", 5, text) };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { live: true, status: codealong_peer::model::Status::Working, steerable: true, queued: vec![own], ..Session::new(Harness::Claude, "claude", "app") },
            Session { live: true, status: codealong_peer::model::Status::Working, queued: vec![QueuedMessage::new("q-2", 6, text)], ..Session::new(Harness::Claude, "claude", "older") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = session_rows(&[(codealong_peer::client::Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.43.0".into(), loading: false, linked_back: true }, &replica)], true);
        let held = |id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).unwrap().queued[0].clone();
        let app = held("app");
        let card = app.not_yours.clone().unwrap();
        assert_eq!(card.said, said);
        assert_eq!((card.card.icon, card.card.title.as_str(), card.card.head_only, card.card.line.clone()), (CardIcon::Pr, "ken approved [#7](https://github.com/o/r/pull/7)", true, None));
        assert_eq!(app.words, None);
        // From a Mac that doesn't mark it, it's listed as written, as that Mac's windows list it.
        let older = held("older");
        assert!(older.not_yours.is_none() && older.text == text);
    }

    #[test]
    /// A session out of credits is offered a snooze until its account has room only on a Mac that
    /// keeps one (0.34), and a row snoozed so says it while it's snoozed.
    fn a_snooze_until_room_is_offered_and_shown_from_0_34() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |app: &str| Device { key: app.into(), short: app.into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        let now = now_ms();
        let limit = SessionLimit { meter: Some("week".into()), resets_at: Some(now + 86_400_000), spend_capped: true, at: now, move_to: None, continues: false, model: None };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session { limit: Some(limit), status: PeerStatus::Error, ..Session::new(Harness::Claude, "claude", "capped") },
            Session { snoozed_until: Some(now + 3_600_000), snoozed_for_room: true, ..Session::new(Harness::Claude, "claude", "snoozed") },
            Session { snoozed_until: Some(now - 1), snoozed_for_room: true, ..Session::new(Harness::Claude, "claude", "woken") },
            Session { snoozed_until: Some(now + 1_800_000), snoozed_wake: Some(codealong_peer::model::SnoozeWake::ChecksDone), ..Session::new(Harness::Claude, "claude", "ci") },
            Session { snoozed_until: Some(now - 1), snoozed_wake: Some(codealong_peer::model::SnoozeWake::TurnDone), ..Session::new(Harness::Claude, "claude", "turn-ended") },
            Session { status: PeerStatus::Working, snoozed_until: Some(now + 1_800_000), snoozed_wake: Some(codealong_peer::model::SnoozeWake::TurnDone), ..Session::new(Harness::Claude, "claude", "turn") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = |app: &str| session_rows(&[(mac(app), &replica)], true);
        let row = |rows: &[SessionRow], id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).cloned().unwrap();
        let (new, old) = (rows("0.34.0"), rows("0.33.0"));
        assert_eq!(row(&new, "capped").suggested_snooze.map(|s| s.why), Some(SnoozeWhy::Room));
        assert_eq!(row(&old, "capped").suggested_snooze.map(|s| s.why), Some(SnoozeWhy::Limit));
        assert!(row(&new, "snoozed").snoozed_for_room);
        assert!(!row(&new, "woken").snoozed_for_room);
        // What ends a snooze sooner goes with it while it's snoozed: room, as a 0.34 Mac says it
        // alone, and from 0.38 the rest.
        assert_eq!(row(&new, "snoozed").snoozed_wake, Some(SnoozeWake::Room));
        assert_eq!(row(&new, "ci").snoozed_wake, Some(SnoozeWake::ChecksDone));
        assert_eq!(row(&new, "turn-ended").snoozed_wake, None);
        assert_eq!(row(&new, "woken").snoozed_wake, None);
        // One snoozed until its turn ends is listed with what's working, and can still be woken.
        let turn = row(&new, "turn");
        assert!(turn.snoozed && turn.snoozed_until.is_none() && turn.section == InboxSection::Working);
        assert_eq!(turn.snoozed_wake, Some(SnoozeWake::TurnDone));
        assert!(!row(&new, "woken").snoozed && row(&new, "ci").snoozed);
    }

    #[test]
    /// Who a session has been messaging lately shows as the Mac's header has it, the most first
    /// and two at most, by their titles now where the Mac lists them; its row's chip only while
    /// it goes back and forth with one.
    fn a_session_says_who_it_has_been_messaging_and_its_row_when_back_and_forth() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::PeerTalk as Talk;
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let talk = |key: &str, title: &str, count: u32, flips: u32| Talk { key: key.into(), title: title.into(), count, flips, last_at: 5 };
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            Session {
                title: "Coordinate".into(),
                peers: vec![talk("claude:work:docs", "Docs (old)", 6, 3), talk("claude:work:gone", "Gone one", 4, 1), talk("claude:work:third", "Third", 1, 0)],
                ..Session::new(Harness::Claude, "claude", "lead")
            },
            Session { title: "Write the docs".into(), peers: vec![talk("claude:claude:lead", "Coordinate", 1, 0)], ..Session::new(Harness::Claude, "work", "docs") },
            Session { title: "Quiet".into(), ..Session::new(Harness::Claude, "work", "quiet") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = session_rows(&[(mac, &replica)], true);
        let row = |id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).unwrap();
        let lead = row("lead");
        assert_eq!(
            lead.peers.iter().map(|p| (p.key.as_str(), p.listed, p.words.as_str(), p.ping_pong)).collect::<Vec<_>>(),
            [("@m:claude:work:docs", true, "6 messages with \u{201c}Write the docs\u{201d}", true), ("@m:claude:work:gone", false, "4 messages with \u{201c}Gone one\u{201d}", false)]
        );
        assert_eq!(lead.peers[0].detail, "In 2 hours, back and forth 3 times, the latest {ago:5}: one session could own it");
        assert_eq!(lead.peers[1].detail, "In 2 hours, the latest {ago:5}");
        assert_eq!(lead.chatter.as_ref().map(|c| (c.count, c.says.as_str())), Some((6, "Back and forth with \u{201c}Write the docs\u{201d} 3 times: 6 messages in the last 2 hours")));
        // A message one way isn't back and forth.
        assert_eq!(row("docs").peers.iter().map(|p| p.words.as_str()).collect::<Vec<_>>(), ["1 message with \u{201c}Coordinate\u{201d}"]);
        assert!(row("docs").chatter.is_none());
        assert!(row("quiet").peers.is_empty() && row("quiet").chatter.is_none());
    }

    #[test]
    fn a_session_moved_to_another_account_says_where_it_went_and_its_copy_where_it_came_from() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Helper, SessionOrigin as Origin};
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let from = |key: &str, how: OriginHow| Some(Origin { key: key.into(), how });
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            // Moved from claude to work, then on to home; a first try at the move left a copy that
            // stopped, archived.
            Session { archived: true, title: "Fix the header".into(), ..Session::new(Harness::Claude, "claude", "first") },
            Session { archived: true, last_activity: 5, origin: from("claude:claude:first", OriginHow::Fork), ..Session::new(Harness::Claude, "work", "tried") },
            Session { archived: true, last_activity: 9, title: "Fix the header".into(), origin: from("claude:claude:first", OriginHow::Fork), ..Session::new(Harness::Claude, "work", "second") },
            Session { live: true, title: "Fix the header".into(), origin: from("claude:work:second", OriginHow::Fork), ..Session::new(Harness::Claude, "home", "third") },
            // A fork on the same account, a helper and a start aren't moves.
            Session { origin: from("claude:home:third", OriginHow::Fork), ..Session::new(Harness::Claude, "home", "fork") },
            Session { helper: Some(Helper { parent: Some("claude:home:third".into()), ..Helper::default() }), origin: from("claude:home:third", OriginHow::Started), ..Session::new(Harness::Claude, "claude", "helper") },
            Session { origin: from("claude:home:third", OriginHow::Started), ..Session::new(Harness::Claude, "work", "started") },
            Session { origin: from("claude:claude:gone", OriginHow::Fork), ..Session::new(Harness::Claude, "work", "orphan") },
            Session { origin: from("claude:work:gone", OriginHow::Fork), ..Session::new(Harness::Claude, "work", "lost-fork") },
            Session { origin: from("claude:claude:gone", OriginHow::Started), ..Session::new(Harness::Claude, "work", "lost-start") },
            // Handed off from another provider's session (handoff.rs) that's gone since.
            Session { origin: from("codex:codex:gone", OriginHow::Fork), ..Session::new(Harness::Claude, "codex", "handed") },
        ];
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let rows = session_rows(&[(mac, &replica)], true);
        let row = |id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).unwrap();
        let moved = |id: &str| row(id).moved_to.as_ref().map(|m| (m.key.as_str(), m.words.as_str(), m.says.as_str()));
        let came = |id: &str| row(id).origin.as_ref().map(|o| o.words.as_str());
        // Each one moved goes to the copy that carries it on now, along the chain.
        assert_eq!(moved("first"), Some(("@m:claude:home:third", "Moved to home", "Moved to “Fix the header” on home")));
        assert_eq!(moved("second"), Some(("@m:claude:home:third", "Moved to home", "Moved to “Fix the header” on home")));
        assert_eq!(moved("third"), None);
        assert_eq!(moved("fork"), None);
        assert_eq!(came("third"), Some("Moved from “Fix the header”"));
        assert_eq!(came("fork"), Some("Forked from “Fix the header”"));
        assert_eq!(came("helper"), Some("Helper of “Fix the header”"));
        assert_eq!(came("started"), Some("Started by “Fix the header”"));
        // One whose origin has gone from the board goes by the keys: another account's is a move.
        assert_eq!(came("orphan"), Some("Moved from another session"));
        assert_eq!(row("orphan").origin.as_ref().map(|o| o.title.clone()), Some(None));
        assert_eq!(came("lost-fork"), Some("Forked from another session"));
        assert_eq!(came("lost-start"), Some("Started by another session"));
        // Another harness's is a move too, even under an account of the same name.
        assert_eq!(came("handed"), Some("Moved from another session"));
        // A Mac before 0.35 says nothing of where one goes on, so its box stays its own.
        assert!(rows.iter().all(|r| r.goes_on_as.is_none()));
    }

    #[test]
    fn a_session_its_mac_says_moved_goes_on_as_its_copy_and_its_helpers_follow_it() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::{DeviceInfo, Replica};
        use codealong_peer::model::{Helper, SessionOrigin as Origin};
        let mac = || Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.35.0".into(), loading: false, linked_back: true };
        let from = |key: &str, how: OriginHow| Some(Origin { key: key.into(), how });
        let helper = |parent: &str, pr: Option<&str>| Some(Helper { parent: Some(parent.into()), pr: pr.map(str::to_string), ..Helper::default() });
        let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
        lane.sessions = vec![
            // Moved from claude to codex, which its Mac says; one handed off and kept open isn't.
            Session { archived: true, title: "Lead the docs".into(), moved_to: Some("codex:codex:copy".into()), api_error: Some(codealong_peer::model::ApiError { at: 1, said: "529 Overloaded.".into() }), ..Session::new(Harness::Claude, "claude", "lead") },
            Session { live: true, title: "Lead the docs".into(), origin: from("claude:claude:lead", OriginHow::Fork), ..Session::new(Harness::Codex, "codex", "copy") },
            Session { title: "Kept open".into(), ..Session::new(Harness::Claude, "claude", "kept") },
            Session { origin: from("claude:claude:kept", OriginHow::Fork), ..Session::new(Harness::Codex, "codex", "kept-copy") },
            // Handed off and kept open to one account, then moved to another: the copy its Mac
            // names goes first, though the kept one worked later.
            Session { title: "Twice".into(), moved_to: Some("codex:codex:moved-on".into()), ..Session::new(Harness::Claude, "claude", "twice") },
            Session { live: true, last_activity: 50, title: "Twice kept".into(), origin: from("claude:claude:twice", OriginHow::Fork), ..Session::new(Harness::Claude, "work", "kept-on") },
            Session { last_activity: 10, title: "Twice moved".into(), origin: from("claude:claude:twice", OriginHow::Fork), ..Session::new(Harness::Codex, "codex", "moved-on") },
            // Its Mac names a copy it no longer lists: nothing to go on as here.
            Session { moved_to: Some("codex:codex:gone".into()), ..Session::new(Harness::Claude, "claude", "lost") },
            // Moved on, then on again, each naming the next: the row and the box both go to the last.
            Session { archived: true, moved_to: Some("claude:work:hop-b".into()), ..Session::new(Harness::Claude, "claude", "hop-a") },
            Session { archived: true, moved_to: Some("claude:home:hop-c".into()), ..Session::new(Harness::Claude, "work", "hop-b") },
            Session { title: "Hopped".into(), ..Session::new(Harness::Claude, "home", "hop-c") },
            // A headless run its Mac says moved: no chip on its row, as on the Mac, but its page's line.
            Session { headless: true, moved_to: Some("claude:home:hop-c".into()), ..Session::new(Harness::Claude, "claude", "run") },
            // Helpers the lead started before it moved: their Mac follows the move.
            Session { title: "Write the guide".into(), origin: from("claude:claude:lead", OriginHow::Started), helper: helper("codex:codex:copy", None), ..Session::new(Harness::Claude, "claude", "helper") },
            // One forked from an earlier helper is still the lead's.
            Session { origin: from("claude:claude:helper", OriginHow::Fork), helper: helper("codex:codex:copy", None), ..Session::new(Harness::Claude, "claude", "forked-helper") },
            // A PR's automatic review goes by where it came from.
            Session { origin: from("claude:claude:lead", OriginHow::Started), helper: helper("codex:codex:copy", Some("northwind/app#7")), ..Session::new(Harness::Claude, "claude", "review") },
            // A parent its Mac no longer lists: by its origin, as before.
            Session { origin: from("claude:claude:lead", OriginHow::Started), helper: helper("claude:claude:elsewhere", None), ..Session::new(Harness::Claude, "claude", "orphan-helper") },
            // A helper with no origin written down still says whose it is.
            Session { helper: helper("codex:codex:copy", None), ..Session::new(Harness::Claude, "claude", "unwritten") },
        ];
        let fed = |app: &str, reads: u32| Replica { lanes: vec![lane.clone()], device: DeviceInfo { app: app.into(), ..DeviceInfo::default() }, reads, ..Replica::default() };
        let replica = fed("0.35.0", codealong_peer::feed::READS);
        let rows = session_rows(&[(mac(), &replica)], true);
        let row = |id: &str| rows.iter().find(|r| r.key.ends_with(&format!(":{id}"))).unwrap();
        let goes = |id: &str| row(id).goes_on_as.as_ref().map(|m| (m.key.as_str(), m.words.as_str(), m.says.as_str()));
        assert_eq!(goes("lead"), Some(("@m:codex:codex:copy", "Moved to codex", "Moved to “Lead the docs” on codex")));
        assert_eq!((goes("hop-a").map(|m| m.0), row("hop-a").moved_to.as_ref().map(|m| m.key.as_str())), (Some("@m:claude:home:hop-c"), Some("@m:claude:home:hop-c")));
        assert_eq!(goes("copy"), None);
        assert_eq!(goes("kept"), None);
        assert_eq!(goes("lost"), None);
        let moved = |id: &str| row(id).moved_to.as_ref().map(|m| m.key.as_str());
        assert_eq!((goes("twice").map(|m| m.0), moved("twice")), (Some("@m:codex:codex:moved-on"), Some("@m:codex:codex:moved-on")));
        // Nor is one handed off and kept open said to have moved, as lineage would have it: its
        // Mac says where its moves went (lineage.ts `movedTargets` from 441f49cb).
        assert_eq!(moved("kept"), None);
        assert_eq!(moved("copy"), None);
        assert_eq!((moved("run"), goes("run").map(|m| m.0)), (None, Some("@m:claude:home:hop-c")));
        // Lanes kept from before the Mac updated, or read whole by a build of this app that didn't
        // keep `moved_to`, say nothing of moves, though the Mac connected now does: by lineage.
        for kept in [fed("0.34.0", codealong_peer::feed::READS), fed("0.35.0", 33)] {
            let rows = session_rows(&[(mac(), &kept)], true);
            let row = rows.iter().find(|r| r.key.ends_with(":kept")).unwrap();
            assert_eq!(row.moved_to.as_ref().map(|m| m.key.as_str()), Some("@m:codex:codex:kept-copy"));
        }
        // What ended its turn is said, but nothing to send it, nor a button: it takes nothing here.
        let error = row("lead").api_error.clone().unwrap();
        assert_eq!((error.says.as_str(), error.says_alone.as_str(), error.button), ("Its last turn ended on an API error: 529 Overloaded.", "Its last turn ended on an API error: 529 Overloaded.", None));
        let came = |id: &str| row(id).origin.as_ref().map(|o| (o.key.as_str(), o.words.as_str()));
        assert_eq!(came("helper"), Some(("@m:codex:codex:copy", "Helper of “Lead the docs”")));
        assert_eq!(came("forked-helper"), Some(("@m:codex:codex:copy", "Helper of “Lead the docs”")));
        assert_eq!(came("unwritten"), Some(("@m:codex:codex:copy", "Helper of “Lead the docs”")));
        assert_eq!(came("review"), Some(("@m:claude:claude:lead", "Started by “Lead the docs”")));
        // The tree follows the Mac's current parent, including reviews, independent of origin.
        assert_eq!(row("review").helper_of.as_deref(), Some("@m:codex:codex:copy"));
        assert_eq!(row("unwritten").helper_of.as_deref(), Some("@m:codex:codex:copy"));
        assert_eq!(row("kept-copy").helper_of, None);
        assert_eq!(came("orphan-helper"), Some(("@m:claude:claude:lead", "Started by “Lead the docs”")));
    }

    /// A helper on one Mac that a session or a bot on another started is listed under that one,
    /// whichever session the bot keeps going now, and one a bot's move left behind under the bot
    /// where it went (devices.ts `linkedSessions`).
    #[test]
    fn helpers_on_one_mac_go_under_their_parents_on_another() {
        use codealong_peer::bots::BotCard;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Helper, SessionOrigin as Origin};
        let device = |short: &str| codealong_peer::client::Device { key: format!("key-{short}"), short: short.into(), name: short.into(), online: true, since: None, last_seen: None, remote_control: true, app: "0.52.0".into(), loading: false, linked_back: true };
        let lane = |sessions: Vec<Session>| {
            let mut lane = codealong_peer::model::Lane::new("/src/app", "App", "app");
            lane.sessions = sessions;
            lane
        };
        let titled = |id: &str, title: &str| Session { title: title.into(), ..Session::new(Harness::Claude, "claude", id) };
        let helper = |id: &str, parent: &str| Session {
            origin: Some(Origin { key: parent.into(), how: OriginHow::Started }),
            helper: Some(Helper { parent: Some(parent.into()), report: true, ..Helper::default() }),
            delegation: Some("launch".into()),
            ..titled(id, id)
        };
        let atlas = |session: Option<&str>| BotCard { id: "b-1".into(), slug: "atlas".into(), name: "Atlas".into(), session: session.map(String::from), carried: vec!["@mini:claude:claude:left".into(), "@mini:claude:claude:taken".into(), "claude:claude:near".into()], ..BotCard::default() };
        let book = |session: Option<&str>| Replica { lanes: vec![lane(vec![titled("lead", "Lead the docs"), titled("now", "Atlas"), Session { delegation: None, ..helper("near", "claude:claude:before") }, helper("attached", "bot:b-1")])], bots: vec![atlas(session)], ..Replica::default() };
        let mini = Replica {
            lanes: vec![lane(vec![
                helper("docs", "@book:claude:claude:lead"),
                helper("build", "@book:bot:b-1"),
                helper("gone", "@book:claude:claude:gone"),
                Session { delegation: None, ..helper("left", "claude:claude:before") },
                // Made your own after the bot moved: nobody's helper.
                Session { helper: Some(Helper { yours: true, ..Helper::default() }), origin: None, ..titled("taken", "taken") },
                titled("own", "Own"),
                Session { delegation: None, ..helper("local", "claude:claude:own") },
            ])],
            ..Replica::default()
        };
        let of = |book: &Replica| {
            let rows = session_rows(&[(device("book"), book), (device("mini"), &mini)], true);
            move |key: &str| {
                let r = rows.iter().find(|r| r.key == key).unwrap();
                (r.helper_of.clone(), r.origin.clone().map(|o| (o.key, o.words, o.title.is_some())))
            }
        };
        let says = |key: &str, words: &str, opens: bool| (Some(key.to_string()), Some((key.to_string(), words.to_string(), opens)));
        let row = of(&book(Some("claude:claude:now")));
        assert_eq!(row("@mini:claude:claude:docs"), says("@book:claude:claude:lead", "Helper of “Lead the docs”", true));
        assert_eq!(row("@mini:claude:claude:build"), says("@book:claude:claude:now", "Helper of “Atlas”", true));
        assert_eq!(row("@mini:claude:claude:left"), says("@book:claude:claude:now", "Helper of “Atlas”", true));
        assert_eq!(row("@book:claude:claude:near"), says("@book:claude:claude:now", "Helper of “Atlas”", true));
        assert_eq!(row("@mini:claude:claude:gone"), says("@book:claude:claude:gone", "Helper of another session", false));
        assert_eq!(row("@mini:claude:claude:taken"), (None, None));
        assert_eq!(row("@mini:claude:claude:local"), says("@mini:claude:claude:own", "Helper of “Own”", true));
        // Between sessions, a bot's helpers wait under no row rather than under the wrong one.
        let row = of(&book(None));
        assert_eq!(row("@mini:claude:claude:build"), says("@book:b-1", "Helper of another session", false));
        assert_eq!(row("@book:claude:claude:attached").0.as_deref(), Some("@book:b-1"));
        // Listed under the session it works for across Macs, as one family.
        let book = book(Some("claude:claude:now"));
        let mut rows = session_rows(&[(device("book"), &book), (device("mini"), &mini)], true);
        let all: Vec<&SessionRow> = rows.iter().collect();
        let families = helpers::families(&all, |_| true);
        let under = |key: &str| families.iter().find(|f| f.key == key).unwrap().helpers.iter().map(|h| h.row.title.clone()).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(under("@book:claude:claude:lead"), ["docs".to_string()].into());
        // One of a bot's that waits on you is under the bot's session in what needs you. By
        // project lists that session apart, so there its helper has a row of its own.
        for r in &mut rows {
            match r.key.as_str() {
                "@book:claude:claude:now" => r.bot = Some(BotOf { id: "b-1".into(), handle: "bot:atlas".into(), name: "Atlas".into(), current: true, session: "session 2".into(), asks_first: false, paused: None }),
                "@mini:claude:claude:build" => (r.status, r.section, r.unattended) = (Status::Needs, InboxSection::NeedsYou, false),
                _ => {}
            }
        }
        let now = now_ms();
        let home = quick::quick_list(&rows, &[], "", "", &[], &[], false, now);
        let needs = home.sections.iter().find(|s| s.group == quick::QuickGroup::NeedsYou).unwrap();
        let QuickRow::Session { row: bot, .. } = &needs.rows[0] else { panic!() };
        assert_eq!((bot.key.as_str(), bot.helpers.iter().any(|h| h.row.key == "@mini:claude:claude:build")), ("@book:claude:claude:now", true));
        let groups = lists::project_groups(&rows, &Default::default(), &Default::default(), "", now);
        let listed: Vec<&str> = groups.iter().flat_map(|p| p.worktrees.iter()).flat_map(|w| w.sessions.iter()).map(|r| r.key.as_str()).collect();
        assert!(listed.contains(&"@mini:claude:claude:build") && !listed.contains(&"@book:claude:claude:now"), "{listed:?}");
    }

    #[test]
    fn moves_go_by_what_a_mac_says_where_it_says_them_else_by_lineage() {
        use codealong_peer::model::SessionOrigin as Origin;
        let from = |key: &str| Some(Origin { key: key.into(), how: OriginHow::Fork });
        let sessions = [
            // Handed off to codex and kept open: a fork onto another account by lineage.
            Session::new(Harness::Claude, "claude", "kept"),
            Session { origin: from("claude:claude:kept"), ..Session::new(Harness::Codex, "codex", "kept-copy") },
            // Resumed in another worktree on the same account, which its Mac counts as a move.
            Session { archived: true, moved_to: Some("claude:claude:resumed".into()), ..Session::new(Harness::Claude, "claude", "resumed-from") },
            Session::new(Harness::Claude, "claude", "resumed"),
            // Moved on, then on again: each says the copy it goes on as, and the chain is followed.
            Session { archived: true, moved_to: Some("claude:work:b".into()), ..Session::new(Harness::Claude, "claude", "a") },
            Session { archived: true, moved_to: Some("claude:home:c".into()), origin: from("claude:claude:a"), ..Session::new(Harness::Claude, "work", "b") },
            Session { origin: from("claude:work:b"), ..Session::new(Harness::Claude, "home", "c") },
            // A headless run and one naming itself are no moves.
            Session { headless: true, moved_to: Some("claude:claude:resumed".into()), ..Session::new(Harness::Claude, "claude", "run") },
            Session { moved_to: Some("claude:claude:self".into()), ..Session::new(Harness::Claude, "claude", "self") },
        ];
        let by_key: std::collections::HashMap<&str, &Session> = sessions.iter().map(|s| (s.key.as_str(), s)).collect();
        let targets = |said: bool| {
            let mut t: Vec<(&str, &str)> = moved_targets(&by_key, said).into_iter().map(|(k, s)| (k, s.key.as_str())).collect();
            t.sort();
            t
        };
        assert_eq!(targets(true), [("claude:claude:a", "claude:home:c"), ("claude:claude:resumed-from", "claude:claude:resumed"), ("claude:work:b", "claude:home:c")]);
        // A Mac before 0.35 says nothing of moves, so they're read from lineage, as its windows do.
        assert_eq!(targets(false), [("claude:claude:a", "claude:home:c"), ("claude:claude:kept", "codex:codex:kept-copy"), ("claude:work:b", "claude:home:c")]);
    }

    #[test]
    fn a_side_conversations_message_without_its_id_goes_by_when_it_came() {
        let turn = |at: i64| SideTurn { id: None, question: "Why?".into(), answer: String::new(), tools: vec![], tool: None, done: true, error: None, at };
        let kept = |id: &str, started_at: i64| SideKept { id: id.into(), started_at, last_at: started_at, turns: vec![turn(started_at)], answering: false, controls: false, told: 0 };
        let open = |id: &str, at: i64| SideConversation { id: id.into(), turns: vec![turn(at)], running: true, ended: false, closed: false, controls: false, rev: 0 };
        let earlier = vec![kept("a", 100), kept("b", 300)];
        assert_eq!(side_for_message(None, earlier.clone(), 250), Some("a".into()));
        assert_eq!(side_for_message(None, earlier.clone(), 300), Some("b".into()));
        assert_eq!(side_for_message(None, earlier.clone(), 50), None);
        // The open one, not kept yet, counts from its first question.
        assert_eq!(side_for_message(Some(open("c", 400)), earlier.clone(), 450), Some("c".into()));
        assert_eq!(side_for_message(Some(open("b", 300)), earlier.clone(), 450), Some("b".into()));
        // With no time, only the only one.
        assert_eq!(side_for_message(None, vec![kept("a", 100)], 0), Some("a".into()));
        assert_eq!(side_for_message(None, earlier, 0), None);
        assert_eq!(side_for_message(None, vec![], 100), None);
    }

    #[test]
    fn the_inbox_reads_as_the_macs_sessions_view() {
        let mut rows = vec![
            row("idle-old", Status::Idle, 10, None, 100),
            row("turn-old", Status::Unread, 20, None, 0),
            row("needs-new", Status::Needs, 50, None, 0),
            row("snoozed-later", Status::Needs, 5, Some(900), 0),
            row("working", Status::Working, 40, Some(800), 0),
            row("error-old", Status::Error, 30, None, 0),
            row("turn-new", Status::Unread, 60, None, 0),
            row("snoozed-sooner", Status::Unread, 5, Some(700), 0),
            row("idle-new", Status::Stopped, 10, None, 300),
        ];
        rows.sort_by(inbox_order);
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        // Needs you the longest wait first, errors with them, and Your turn as well; a
        // running session stays in Working though snoozed; snoozed ones the soonest back first.
        assert_eq!(keys, ["error-old", "needs-new", "turn-old", "turn-new", "working", "snoozed-sooner", "snoozed-later", "idle-new", "idle-old"]);
        assert_eq!(rows[4].section, InboxSection::Working);
    }
}

#[cfg(test)]
mod project_tests {
    use super::*;

    fn slugs(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn projects_line_up_by_repo_then_by_name() {
        // What the Macs send, the first Mac's lanes first.
        let lanes = [
            ("Codealong", slugs(&["codealong/codealong"])),
            ("Garden", slugs(&[])),
            ("Elsewhere", slugs(&["someone/scratch"])),
            ("Work", slugs(&["acme/app"])),
            ("App", slugs(&["acme/app"])),
            ("garden", slugs(&[])),
        ];
        let p = Projects::new(lanes.iter().map(|(n, s)| (*n, s.clone())));
        // The second Mac's worktree of a repo goes where the first Mac has it, even from no project.
        assert_eq!(p.of("Elsewhere", &slugs(&["codealong/codealong"])).as_deref(), Some("Codealong"));
        assert_eq!(p.of("App", &slugs(&["acme/app"])).as_deref(), Some("Work"));
        // A repo by the name GitHub gives it now lines up too.
        assert_eq!(p.of("Elsewhere", &slugs(&["old/name", "acme/app"])).as_deref(), Some("Work"));
        // No repo in common: a project of the same name, spelled as the first Mac spells it.
        assert_eq!(p.of("garden", &[]).as_deref(), Some("Garden"));
        // In no project on any Mac.
        assert_eq!(p.of("Elsewhere", &slugs(&["someone/scratch"])), None);
        assert_eq!(p.of("Elsewhere", &[]), None);

        // An orchestrator for a Mac's "App" keeps watch over what the list calls Work, where the
        // first Mac has its repo; one for a project of no worktree there goes by its name.
        let app = codealong_peer::model::Lane { repo_slug: Some("acme/app".into()), ..codealong_peer::model::Lane::new("/src/app", "App", "app") };
        let lanes = [app];
        assert_eq!(p.orchestrated(&lanes, "app"), "Work");
        assert_eq!(p.orchestrated(&lanes, "garden"), "Garden");
        assert_eq!(p.orchestrated(&lanes, "Kestrel"), "Kestrel");
        use codealong_peer::model::Orchestrator;
        let o = Orchestrator { schedule: "s-1".into(), project: Some("App".into()), paused: false, looked_at: None };
        let shown = orchestrator_of(&o, |n| p.orchestrated(&lanes, n));
        assert_eq!(shown.project.as_deref(), Some("Work"));
        assert_eq!(shown.words, "Keeps watch over Work");
    }

    #[test]
    fn projects_list_by_name_with_elsewhere_last() {
        let names = ["garden", "Elsewhere", "Codealong", "Garden", "Codealong", "api"];
        assert_eq!(project_list(names.into_iter()), ["api", "Codealong", "garden", "Garden", "Elsewhere"]);
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    /// Kept apart only by a Mac that keeps it: one before would start it as any other, so it isn't
    /// asked to.
    #[test]
    fn a_session_is_started_incognito_only_on_a_mac_that_keeps_it_apart() {
        use codealong_peer::client::Device;
        let mac = |app: &str| Device { key: "k".into(), short: "k".into(), name: "Studio".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
        assert_eq!((not_apart(&mac("0.68.0")), not_apart(&mac("0.70.1"))), (None, None));
        for old in ["0.67.0", ""] {
            assert_eq!(not_apart(&mac(old)).as_deref(), Some("Codealong on Studio can\u{2019}t keep a session apart yet: update it there, or turn Incognito off."));
        }
    }

    /// Its row offers a watching bot no snooze on an older Mac, whichever way it's offered: from its
    /// menu, or until a limit another session of its account hit lifts. Its page asks one of the bot too
    /// where its Mac keeps it there, which holds when the bot has gone on in another session since.
    #[test]
    fn a_watching_bots_row_offers_a_snooze_only_where_it_holds() {
        use codealong_peer::api::BotCard;
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Orchestrator, SessionBot};
        let now = now_ms();
        let watching = Session { orchestrator: Some(Orchestrator::default()), bot: Some(SessionBot { id: "b-1".into(), current: true, ..Default::default() }), ..Session::new(Harness::Claude, "work", "claude:work:s") };
        let limit = SessionLimit { meter: Some("session".into()), at: now - 60_000, resets_at: Some(now + 3 * 3_600_000), ..Default::default() };
        let refused = Session { limit: Some(limit), ..Session::new(Harness::Claude, "work", "claude:work:other") };
        let key = watching.key.clone();
        let lane = Lane { sessions: vec![watching, refused], ..Lane::new("/me/atlas", "Atlas", "atlas") };
        let replica = Replica { lanes: vec![lane], bots: vec![BotCard { id: "b-1".into(), session: Some(key.clone()), ..Default::default() }], ..Default::default() };
        let on = |app: &str| {
            let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: app.into(), loading: false, linked_back: true };
            let feeds = [(mac, &replica)];
            let rows = session_rows(&feeds, true);
            let row = rows.iter().find(|r| r.key == remote_key("m", &key)).unwrap();
            let note = row.account_limit.as_ref().expect("its account is at a limit");
            (row.snoozes, note.snooze.is_some(), bots::bot_rows(&feeds, &rows).remove(0).snoozed_as)
        };
        assert_eq!(on("0.67.0"), (false, false, vec![remote_key("m", &key)]));
        assert_eq!(on("0.68.0"), (true, true, vec![remote_key("m", "bot:b-1"), remote_key("m", &key)]));
    }

    /// A bot that keeps watch over a project is snoozed as any session is, on a Mac that keeps its
    /// snooze when it goes on in another; an orchestrator's session from before bots never is.
    #[test]
    fn a_bots_session_is_snoozed_where_its_mac_keeps_that_on_the_bot() {
        use codealong_peer::model::{Orchestrator, SessionBot};
        let s = Session::new(Harness::Claude, "claude", "s");
        let watching = Session { orchestrator: Some(Orchestrator::default()), ..s.clone() };
        let bots = Session { bot: Some(SessionBot { current: true, ..Default::default() }), ..watching.clone() };
        let can = |s: &Session| (snoozes(s, "0.67.0"), snoozes(s, "0.68.0"));
        assert_eq!((can(&s), can(&watching), can(&bots)), ((true, true), (false, false), (false, true)));
        assert_eq!(can(&Session { orchestrator: None, ..bots.clone() }), (true, true), "one that keeps watch over nothing");
        assert_eq!(can(&Session { archived: true, ..bots }), (false, false));
    }

    pub(crate) fn account(places: &[api::Place], chosen: Option<api::Place>) -> api::StartAccount {
        api::StartAccount {
            name: "claude".into(),
            harness: codealong_peer::model::Harness::Claude,
            places: places.iter().map(|p| api::PlaceOption { place: *p, label: p.word().into(), behind: false, service: false, isolates_in: Vec::new(), modes: None }).collect(),
            chosen,
            unavailable: None,
            default_model: None,
            default_effort: None,
            default_effort_from: None,
            preferred: false,
            models: vec![],
            efforts: vec![],
            worktree: false,
            codealong_worktree: false,
            resumes: vec![],
            switches_model: false,
            switches_effort: false,
            switches_mid_turn: false,
            switches_in_app: false,
            usage_cap: None,
            buffer: None,
        }
    }

    #[test]
    fn a_start_from_the_phone_goes_where_nobody_needs_to_be_at_the_mac() {
        use api::Place::*;
        let at = |places: &[api::Place], chosen| start_place(&account(places, chosen), places);
        assert_eq!(at(&[Terminal, Background, ClaudeApp, Codealong], Some(Terminal)).as_deref(), Some("codealong"));
        assert_eq!(at(&[Terminal, Background], None).as_deref(), Some("background"));
        assert_eq!(at(&[CodexApp, Terminal], Some(Terminal)).as_deref(), Some("terminal"));
        assert_eq!(at(&[CodexApp, Terminal], None).as_deref(), Some("codex-app"));
        assert_eq!(at(&[], None), None);
        // A background that's a terminal behind the Mac's windows is a terminal all the same.
        let mut behind = account(&[Terminal, Background], Some(Terminal));
        behind.places[1].behind = true;
        assert_eq!(start_place(&behind, &[Terminal, Background]).as_deref(), Some("terminal"));
    }

    /// As the Mac's machineLoad.test.ts has it of `repoOnMachine`.
    #[test]
    fn a_start_moved_to_another_mac_keeps_its_repo() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let lane = |id: &str, project: &str, repo: &str, slug: Option<&str>| Lane { repo_slug: slug.map(Into::into), ..Lane::new(id, project, repo) };
        let source = |l: Lane| Lane { codealong: true, ..l };
        let chats = || Lane { starts_chats: true, ..Lane::new("/chats", "", "chats") };
        let book = Replica {
            lanes: vec![
                lane("/me/api", "Atlas", "api", Some("acme/api")),
                lane("/me/api-task", "Atlas", "api", Some("acme/api")),
                lane("/me/notes", "Atlas", "notes", None),
                source(lane("/me/codealong", "Codealong", "codealong", Some("me/codealong"))),
                chats(),
            ],
            ..Replica::default()
        };
        let onto = |from: &str, lanes: Vec<Lane>| repo_on_mac(&[(mac("book"), &book), (mac("mini"), &Replica { lanes, ..Replica::default() })], "book", from, "mini").map(|r| (r.repo, r.worktree));
        let named = |repo: &str| Some((repo.to_string(), None));
        let site = || lane("/m/site", "Atlas", "site", Some("acme/site"));
        // From a worktree of it, to whichever that Mac has, whatever it calls it: in other
        // capitals, under another folder's name, or by the name GitHub gave it since.
        assert_eq!(onto("/me/api-task", vec![site(), lane("/m/api", "Atlas", "api", Some("Acme/API"))]), named("api"));
        assert_eq!(onto("/me/api", vec![site(), lane("/m/acme-api", "Atlas", "acme-api", Some("acme/api"))]), named("acme-api"));
        assert_eq!(onto("/me/api", vec![Lane { repo_slug_now: Some("acme/api".into()), ..lane("/m/api", "Atlas", "api", Some("acme/old-api")) }]), named("api"));
        // A plain folder of its name isn't it, nor another GitHub repo's.
        assert_eq!(onto("/me/api", vec![lane("/m/api", "Atlas", "api", None), lane("/m/api-g", "Atlas", "api", Some("globex/api"))]), None);
        // Beside another repo of its name there, a worktree says which: its main checkout.
        let main = Lane { origin: codealong_peer::model::Origin::Main, last_activity: 1, ..lane("/m/api", "Atlas", "api", Some("acme/api")) };
        let others = || vec![Lane { last_activity: 9, ..lane("/m/api-g", "Atlas", "api", Some("globex/api")) }, Lane { last_activity: 5, ..lane("/m/api-task", "Atlas", "api", Some("acme/api")) }];
        let main_of_api = main.clone();
        assert_eq!(onto("/me/api", [others(), vec![main]].concat()), Some(("api".into(), Some("/m/api".into()))));
        assert_eq!(onto("/me/api", others()), Some(("api".into(), Some("/m/api-task".into()))));
        // A new worktree is then made from that repo's checkout, and the worktree menu lists that
        // repo's, though the other's is as much a main checkout, worked in since.
        let mut both = [others(), vec![main_of_api]].concat();
        both[0].origin = codealong_peer::model::Origin::Main;
        let mini = Replica { lanes: both, ..Replica::default() };
        let menu = |id: &str| {
            let of = repo_around(&[(mac("mini"), &mini)], "mini", id);
            let trees = repo_worktrees(&of.iter().collect::<Vec<_>>());
            (trees.from.map(|w| w.id), trees.main.map(|w| w.id), trees.others.into_iter().map(|w| w.id).collect::<Vec<_>>())
        };
        let its = (Some("/m/api".to_string()), Some("/m/api".to_string()), vec!["/m/api-task".to_string()]);
        assert_eq!((menu("/m/api"), menu("/m/api-task")), (its.clone(), its));
        assert_eq!(menu("/m/api-g"), (Some("/m/api-g".into()), Some("/m/api-g".into()), vec![]));
        assert_eq!(menu("/gone"), (None, None, vec![]));
        // Without a GitHub repo, a plain folder of its name in its project.
        assert_eq!(onto("/me/notes", vec![lane("/m/notes", "Atlas", "notes", None)]), named("notes"));
        assert_eq!(onto("/me/notes", vec![lane("/m/notes", "Kestrel", "notes", None)]), None);
        // Codealong's source only among worktrees that are Codealong's, a fork of it too.
        let unrelated = || lane("/m/codealong", "Codealong", "codealong", Some("me/codealong"));
        assert_eq!(onto("/me/codealong", vec![unrelated(), source(lane("/m/fork", "Codealong", "codealong-fork", Some("codealong/codealong")))]), named("codealong-fork"));
        assert_eq!(onto("/me/codealong", vec![unrelated(), site()]), None);
        // That Mac's own default from a chat, nothing, or a repo it hasn't got.
        assert_eq!(onto("/chats", vec![site(), chats()]), None);
        assert_eq!(onto("/gone", vec![site()]), None);
        assert_eq!(onto("/me/api", vec![site()]), None);
    }

    #[test]
    fn a_place_says_what_it_is_and_whether_a_model_picked_goes_there() {
        use api::Place::*;
        let mut codex = account(&[Terminal, Background, CodexApp, Codealong], None);
        codex.name = "codex".into();
        codex.harness = Harness::Codex;
        codex.places[1].behind = true;
        codex.resumes = vec![Terminal, Background, CodexApp, Codealong];
        let mut claude = account(&[Background, ClaudeApp], None);
        claude.resumes = vec![Background, ClaudeApp];
        let o = api::StartOptions { accounts: vec![codex, claude], codex_projects: vec![], claude_models: vec![], claude_efforts: vec![], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() };
        let c = start_choices(o);
        let of = |places: &[StartPlace]| places.iter().map(|p| (p.id.clone(), p.takes_model, p.note.clone())).collect::<Vec<_>>();
        let row = |id: &str, takes: bool, note: &str| (id.to_string(), takes, note.to_string());
        // The Codex app starts a thread on the model picked, but goes on with one on its own.
        assert_eq!(
            of(&c.accounts[0].places),
            [
                row("terminal", true, "A new tab on its Mac, in front"),
                row("background", true, "A tab behind its Mac\u{2019}s windows"),
                row("codex-app", true, "A new thread there, on the model picked"),
                row("codealong", true, "Codealong runs it, with no terminal"),
            ]
        );
        assert_eq!(of(&c.accounts[0].resumes)[2], row("codex-app", false, "On the app\u{2019}s own model"));
        assert_eq!(
            of(&c.accounts[1].resumes),
            [row("background", true, "No window; a terminal can attach any time"), row("claude-app", false, "On the app\u{2019}s own model")]
        );
        assert_eq!(of(&c.accounts[1].places)[1], row("claude-app", false, "On the app\u{2019}s own model"));
    }

    /// The effort a start goes on unless one's picked, named as its level is (the Mac's start.ts
    /// `effortDefaultLabel`, since 2026-12-06): as written where its Mac names a level it doesn't
    /// list, and none from a Mac before, or where nothing sets one.
    #[test]
    fn a_start_says_the_effort_it_goes_on_by_default() {
        let level = |id: &str, label: &str| api::ModelOption::new(id, label);
        let with = |default: Option<&str>| {
            let mut a = account(&[api::Place::Terminal], None);
            a.default_effort = default.map(String::from);
            let o = api::StartOptions { accounts: vec![a], codex_projects: vec![], claude_models: vec![], claude_efforts: vec![level("high", "High"), level("xhigh", "Extra")], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() };
            start_choices(o).accounts[0].default_effort.clone()
        };
        assert_eq!(with(Some("xhigh")).as_deref(), Some("Extra"));
        assert_eq!(with(Some("turbo")).as_deref(), Some("turbo"));
        assert_eq!(with(Some(" ")), None);
        assert_eq!(with(None), None);
        // It's said for the model a start goes on unless one's picked: another can go on
        // another, by the harness's own settings or by what that model takes.
        let mut a = account(&[api::Place::Terminal], None);
        (a.default_model, a.default_effort, a.default_effort_from) = (Some("opus".into()), Some("xhigh".into()), Some("account".into()));
        let o = api::StartOptions { accounts: vec![a], codex_projects: vec![], claude_models: vec![], claude_efforts: vec![level("xhigh", "Extra")], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() };
        let a = start_choices(o).accounts.remove(0);
        assert_eq!(default_effort_for(a.clone(), None).as_deref(), Some("Extra"));
        assert_eq!(default_effort_for(a.clone(), Some("opus".into())).as_deref(), Some("Extra"));
        // Codealong's settings start any model on it.
        assert_eq!(default_effort_for(a.clone(), Some("sonnet".into())).as_deref(), Some("Extra"));
        let native = StartAccount { default_effort_from: Some("native".into()), ..a };
        assert_eq!(default_effort_for(native, Some("sonnet".into())), None);
    }

    /// A model that takes fewer effort levels than its account (Codex's older ones: no Ultra or
    /// Persistent) offers only those, keeping the one a session is on; a default it doesn't take
    /// is said as the nearest it does where Codealong's settings set it, and not where the
    /// harness's own do (the Mac's start.ts `effortsForModel`, `defaultEffortForModel`).
    #[test]
    fn a_model_offers_the_effort_levels_it_takes() {
        let levels = ["low", "medium", "high", "xhigh", "max", "ultra", "persistent"];
        let mut a = account(&[api::Place::Terminal, api::Place::Codealong], None);
        a.name = "codex".into();
        a.harness = Harness::Codex;
        a.efforts = levels.iter().map(|l| api::ModelOption::new(*l, l.to_uppercase())).collect();
        let mut astra = api::ModelOption::new("gpt-6.3-astra", "GPT-6.3 Astra");
        astra.efforts = levels.iter().map(|l| l.to_string()).collect();
        let mut luna = api::ModelOption::new("gpt-6.1-luna", "GPT-6.1 Luna");
        luna.efforts = ["low", "medium", "high", "max"].map(String::from).to_vec();
        a.models = vec![astra, luna, api::ModelOption::new("gpt-5.5", "GPT-5.5")];
        (a.default_model, a.default_effort, a.default_effort_from) = (Some("gpt-6.1-luna".into()), Some("ultra".into()), Some("account".into()));
        let o = |a: api::StartAccount| api::StartOptions { accounts: vec![a], codex_projects: vec![], claude_models: vec![], claude_efforts: vec![], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() };
        let c = start_choices(o(a.clone())).accounts.remove(0);
        let ids = |e: Vec<StartModel>| e.into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(efforts_for(c.clone(), Some("gpt-6.1-luna".into()), None)), ["low", "medium", "high", "max"]);
        // The one it starts on unless you pick one is the default model's.
        assert_eq!(ids(efforts_for(c.clone(), None, None)), ["low", "medium", "high", "max"]);
        assert_eq!(ids(efforts_for(c.clone(), Some("gpt-6.3-astra".into()), None)).len(), 7);
        // A model that lists none, or one not listed, takes them all.
        assert_eq!(ids(efforts_for(c.clone(), Some("gpt-5.5".into()), None)).len(), 7);
        assert_eq!(ids(efforts_for(c.clone(), Some("gpt-9".into()), None)).len(), 7);
        // A session on a level its model doesn't list keeps it among them.
        assert_eq!(ids(efforts_for(c.clone(), Some("gpt-6.1-luna".into()), Some("xhigh".into()))), ["low", "medium", "high", "xhigh", "max"]);
        // A running session whose Mac doesn't say its model is offered all its account's levels,
        // not those of the model a new one starts on.
        assert_eq!(ids(session_efforts(c.clone(), None, Some("high".into()))).len(), 7);
        assert_eq!(ids(session_efforts(c.clone(), Some("gpt-6.1-luna".into()), Some("xhigh".into()))), ["low", "medium", "high", "xhigh", "max"]);
        // Ultra on Luna goes on Max, the nearest below it, as Codealong's settings set it; on
        // Astra, picked, it's Ultra, which Codealong starts that on too.
        assert_eq!(default_effort_for(c.clone(), None).as_deref(), Some("MAX"));
        assert_eq!(default_effort_for(c.clone(), Some("gpt-6.3-astra".into())).as_deref(), Some("ULTRA"));
        a.default_effort = Some("persistent".into());
        let c = start_choices(o(a.clone())).accounts.remove(0);
        assert_eq!(default_effort_for(c.clone(), Some("gpt-6.1-luna".into())).as_deref(), Some("MAX"));
        // The harness's own settings: only for the model it starts on, and only a level it takes.
        a.default_effort_from = Some("native".into());
        assert_eq!(default_effort_for(start_choices(o(a.clone())).accounts.remove(0), None), None);
        a.default_effort = Some("high".into());
        let c = start_choices(o(a.clone())).accounts.remove(0);
        assert_eq!(default_effort_for(c.clone(), None).as_deref(), Some("HIGH"));
        assert_eq!(default_effort_for(c.clone(), Some("gpt-6.3-astra".into())), None);
        // Below it all, the nearest above.
        let only_high = [StartModel { id: "high".into(), label: "High".into(), efforts: vec![] }];
        assert_eq!(nearest_effort(&c.efforts, &only_high, "low").as_deref(), Some("high"));
        assert_eq!(nearest_effort(&c.efforts, &only_high, "turbo"), None);
        assert_eq!(effort_phrase("Persistent".into()), "Persistent");
        assert_eq!(effort_phrase("High".into()), "High effort");
        // Resumed in Codealong with no model picked, a session goes on with its own; elsewhere on
        // the account's default.
        let model = |place: &str, picked: Option<&str>| resume_model(c.clone(), Some(place.into()), picked.map(String::from), Some("gpt-6.3-astra".into()));
        assert_eq!(model("codealong", None).as_deref(), Some("gpt-6.3-astra"));
        assert_eq!(model("terminal", None).as_deref(), Some("gpt-6.1-luna"));
        assert_eq!(model("codealong", Some("gpt-5.5")).as_deref(), Some("gpt-5.5"));
    }

    /// The main repo's reusable.test.ts, for `joinsWork`.
    #[test]
    fn new_work_joins_only_a_worktree_that_holds_some() {
        use codealong_peer::model::{GitInfo, Origin};
        let kept = |change: &dyn Fn(&mut Lane)| {
            let mut l = Lane::new("/src/app-1", "App", "app");
            l.origin = Origin::Script;
            change(&mut l);
            joins_work(&l)
        };
        let pr = |state: &str| serde_json::from_value::<codealong_peer::model::Pr>(serde_json::json!({ "number": 1, "title": "T", "url": "u", "state": state, "checks": { "passed": 0, "failed": 0, "pending": 0, "skipped": 0, "failing": [] }, "merge": "unknown", "updatedAt": 0, "mergedAt": null, "closedAt": null })).unwrap();
        let git = |dirty: u32, base_ahead: u32| Some(GitInfo { dirty, base_ahead: Some(base_ahead), ..GitInfo::default() });
        // A reusable one says so by what it holds.
        for (reuse, joins) in [(Reuse::Open, true), (Reuse::Review, true), (Reuse::Free, false), (Reuse::Landed, false)] {
            assert_eq!(kept(&|l| l.reuse = Some(reuse)), joins);
        }
        // One kept for its own work: its PR open, an agent at it, changes or commits of its own.
        assert!(!kept(&|_| ()));
        assert!(kept(&|l| l.pr = Some(pr("draft"))) && !kept(&|l| l.pr = Some(pr("merged"))));
        assert!(kept(&|l| l.sessions = vec![Session { status: PeerStatus::Working, ..Session::new(Harness::Claude, "claude", "a") }]));
        assert!(!kept(&|l| l.sessions = vec![Session { status: PeerStatus::Working, visitor: Some("worked here".into()), ..Session::new(Harness::Claude, "claude", "a") }]));
        assert!(kept(&|l| l.git = git(2, 0)) && kept(&|l| l.git = git(0, 1)));
        assert!(!kept(&|l| (l.git, l.pr) = (git(0, 1), Some(pr("merged")))), "merged, its commits landed");
        // Never the main checkout, nor chats.
        assert!(!kept(&|l| (l.origin, l.git) = (Origin::Main, git(2, 1))) && !kept(&|l| (l.chats, l.git) = (true, git(2, 1))));
    }

    #[test]
    fn older_macs_list_claude_codes_models_alone() {
        let mut claude = account(&[api::Place::Terminal, api::Place::Background, api::Place::Codealong], None);
        claude.resumes = vec![api::Place::Terminal, api::Place::Background, api::Place::Codealong];
        let mut codex = account(&[api::Place::Terminal], None);
        codex.name = "codex".into();
        codex.harness = Harness::Codex;
        codex.models = vec![api::ModelOption::new("gpt-5.5", "GPT-5.5")];
        let o = api::StartOptions { accounts: vec![claude, codex], codex_projects: vec![], claude_models: vec![api::ModelOption::new("opus", "Opus")], claude_efforts: vec![], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() };
        let c = start_choices(o);
        // A Mac that lists no models for Claude Code's account lists them for all of Claude Code,
        // which makes a new worktree from a terminal there; nobody makes Codex one on such a Mac.
        let by = |a: &StartAccount| a.places.iter().map(|p| p.new_worktree_by.clone()).collect::<Vec<_>>();
        assert_eq!((c.accounts[0].models[0].id.as_str(), by(&c.accounts[0])), ("opus", vec![Some("Claude Code".into()), Some("Claude Code".into()), None]));
        assert_eq!((c.accounts[1].models[0].id.as_str(), by(&c.accounts[1])), ("gpt-5.5", vec![None]));
        assert_eq!(c.accounts[0].resumes.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["terminal", "background", "codealong"]);
        // A start from the phone goes to Codealong, and so does a session going on.
        assert_eq!((c.accounts[0].place.as_deref(), c.accounts[0].resume.as_deref()), (Some("codealong"), Some("codealong")));
        assert!(c.accounts[1].resumes.is_empty() && c.accounts[1].resume.is_none());
    }

    #[test]
    fn a_session_goes_on_in_codealong_where_its_account_offers_it() {
        use api::Place::*;
        let at = |resumes: &[api::Place], chosen| {
            let mut a = account(&[Terminal, Background, ClaudeApp, Codealong], chosen);
            a.resumes = resumes.to_vec();
            resume_place(&a)
        };
        // As a Mac of 0.30 lists them, and as an older one did: Codealong either way.
        assert_eq!(at(&[Codealong, Terminal, Background, ClaudeApp], None).as_deref(), Some("codealong"));
        assert_eq!(at(&[Terminal, Background, ClaudeApp, Codealong], Some(Terminal)).as_deref(), Some("codealong"));
        // Without its adapter there, the harness's background service, then where it usually starts.
        assert_eq!(at(&[Terminal, Background], Some(Terminal)).as_deref(), Some("background"));
        assert_eq!(at(&[Terminal, ClaudeApp], Some(ClaudeApp)).as_deref(), Some("claude-app"));
        assert_eq!(at(&[], None), None);
        // A background that's a terminal behind the Mac's windows is a terminal all the same.
        let mut behind = account(&[Terminal, Background], Some(Terminal));
        behind.resumes = vec![Terminal, Background];
        behind.places[1].behind = true;
        assert_eq!(resume_place(&behind).as_deref(), Some("terminal"));
    }

    #[test]
    fn an_older_macs_refusal_of_a_side_question_says_to_update_it() {
        assert_eq!(side_refused("Antigravity has no side conversations.", "Mini").as_deref(), Some("Codealong on Mini is from before Antigravity sessions could be asked on the side: update it there."));
        assert_eq!(side_refused("That session isn't running.", "Mini"), None);
    }

    #[test]
    fn codealong_makes_a_new_worktree_where_the_harness_makes_none() {
        use api::Place::*;
        let all = [Terminal, Background, CodexApp, Codealong];
        let by = |a: api::StartAccount| start_choices(api::StartOptions { accounts: vec![a], codex_projects: vec![], claude_models: vec![], claude_efforts: vec![], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() }).accounts[0].places.iter().map(|p| p.new_worktree_by.clone()).collect::<Vec<_>>();
        let codex = |codealong_worktree: bool| api::StartAccount { name: "codex".into(), harness: Harness::Codex, models: vec![api::ModelOption::new("gpt-5.5", "GPT-5.5")], codealong_worktree, ..account(&all, None) };
        let codealong = || Some("Codealong".to_string());
        // Codex makes none on its command line: Codealong does, there and for its own sessions,
        // and the app has its own choice.
        assert_eq!(by(codex(true)), [codealong(), codealong(), None, codealong()]);
        // A Mac before 2026-11-20 makes none for it.
        assert_eq!(by(codex(false)), [None, None, None, None]);
        // Claude Code makes its own on its command line; Codealong makes its own sessions'.
        let claude = api::StartAccount { worktree: true, codealong_worktree: true, models: vec![api::ModelOption::new("opus", "Opus")], ..account(&[Terminal, Background, ClaudeApp, Codealong], None) };
        assert_eq!(by(claude), [Some("Claude Code".into()), Some("Claude Code".into()), None, codealong()]);
        // A session going on never takes one.
        let mut resumes = codex(true);
        resumes.resumes = vec![Terminal, Codealong];
        let c = start_choices(api::StartOptions { accounts: vec![resumes], codex_projects: vec![], claude_models: vec![], claude_efforts: vec![], groups: vec![], auto_group: String::new(), project_defaults: Default::default(), auto_picks: Default::default(), reviewers: Default::default() });
        assert!(c.accounts[0].resumes.iter().all(|p| p.new_worktree_by.is_none()));
    }
}

/// How many lines of what a background command printed are shown (BackgroundBits.tsx
/// `OUTPUT_LINES`).
const TASK_OUTPUT_LINES: usize = 40;

/// The last `n` lines of what a command printed, without the blank ones it ends on (background.ts
/// `lastLines`); none when it printed nothing but blanks.
fn last_lines(output: &str, n: usize) -> Option<String> {
    let trimmed = output.trim_end();
    if trimmed.trim().is_empty() {
        return None;
    }
    let lines: Vec<&str> = trimmed.split('\n').collect();
    Some(lines[lines.len().saturating_sub(n)..].join("\n"))
}

/// How long a file that isn't a picture is given to get to a Mac, as one Mac gives it on its way to
/// another: a PDF or a log is often nearer the most one can be than a photo is.
const FILE_WAIT: std::time::Duration = std::time::Duration::from_secs(180);

/// Why a file of `bytes` can't go with what you write, where it's too big to: said before it's read,
/// since one past the length of a line would close the connection to its Mac.
#[uniffi::export]
pub fn file_too_big(name: String, bytes: u64) -> Option<String> {
    (bytes > api::FILE_MAX_BYTES as u64).then(|| format!("\u{201c}{name}\u{201d} is over {} MB, too big to send.", api::FILE_MAX_BYTES / (1024 * 1024)))
}

/// What a Mac's refusal of a request it doesn't know (`doesn't know how to …`, as every Mac since
/// 2026-09-29 says it) means here: its Codealong is older than the phone's.
fn older_mac(e: String, client: &Client, device: &str, to: &str) -> String {
    if !e.contains("doesn't know how to") {
        return e;
    }
    format!("Update Codealong on {} to {to}.", mac_name(client, device))
}

/// A Mac's name, as the phone lists it.
fn mac_name(client: &Client, device: &str) -> String {
    client.devices().into_iter().find(|d| d.key == device || d.short == device).map(|d| d.name).unwrap_or_else(|| "that Mac".into())
}

/// What a Mac's refusal to ask a session on the side means here, when its harness "has no side
/// conversations." there (harness.rs `Adapter::side`): the phone offers them only where a Mac of
/// today has them (`SessionRow::sides`), so it's a Mac from before they came to that harness
/// (Antigravity's in 0.28), an update away.
fn side_refused(e: &str, mac: &str) -> Option<String> {
    let harness = e.strip_suffix(" has no side conversations.")?;
    Some(format!("Codealong on {mac} is from before {harness} sessions could be asked on the side: update it there."))
}
