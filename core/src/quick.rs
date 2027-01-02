//! The quick search, as the Mac's quick panel has it (the main repo's `src/quick.ts` and
//! `src/route.ts`). With nothing typed this is Sessions in Needs you first order, including
//! older sessions. Typed words find sessions, then PRs: every word has to be in what
//! describes them, or, for a session, in what was said in it (each Mac's text search). A Mac
//! asked where the typed text goes (Jev, through it) adds suggestions above them.

use std::collections::HashMap;

use codealong_peer::api;
use codealong_peer::feed::{remote_key, split_remote};
use codealong_peer::model::{Merge, PrState};

use crate::asked::PrAsked;
use crate::bots::BotRow;
use crate::queue::Waits;
use crate::todos::DueRow;
use crate::working::Working;
use crate::{all_rows, all_worktrees, made_from, new_work_in, now_ms, start_worktree_in, Core, CoreError, Feeds, InboxSection, SessionRow, SnoozeWake, Status, Worktree, JOIN_AT};

/// A search lists this many sessions and PRs at most.
const FOUND_SESSIONS: usize = 9;
const FOUND_PRS: usize = 4;
/// Suggestions at most.
const SUGGESTIONS: usize = 3;
/// Bots a prompt is offered to without asking who else could take it, at most (quickBots.ts `OFFERED`).
const OFFERED: usize = 3;
/// One you've written to within this long is one you use (quickBots.ts `LATELY_MS`).
const LATELY_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// A runner-up gets a row when it's at least this likely.
const RUNNER_UP: f64 = 0.15;
/// A bot this likely, by all that's for it, is what its session is suggested as (route.ts `MORE_AT`).
const MORE_AT: f64 = 0.05;
/// New work gets its own worktree when Jev is at least this sure it wants one.
const OWN_WORKTREE: f64 = 0.6;
/// Typed text shorter than this is a search, not worth asking about.
const MIN_ROUTE_CHARS: usize = 8;
/// The shortest search that's sent to the Macs' text search: fewer letters match nearly everything.
const TEXT_SEARCH_MIN: usize = 3;

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickGroup {
    /// Hearing a meeting now, above the pinned ones, as the Mac's Sessions view leads with them
    /// while they hear (lists.rs `listening_of`).
    Listening,
    /// Pinned on their Macs, in each Mac's order, as the Mac's Sessions view leads with them.
    Pinned,
    /// Ahead of the rest of what waits on you, here or from a Mac: moved to the top, having paged
    /// you, or on urgent work (`SessionRow::raised`). Every queue goes to them first, whatever they
    /// wait as, so they're listed apart, as the Mac's quick panel lists them under Ahead of the rest.
    /// One still running stays with Working until its turn ends, but for one that paged you.
    Top,
    NeedsYou,
    YourTurn,
    /// PRs that wait on your review, as the Mac's Review requested lists them.
    Reviews,
    /// The ones whose repo puts its reviews first, where another kind comes between them and the
    /// rest (`queue_sections`).
    FirstReviews,
    /// Your own PRs that are ready to merge, where a Mac's queue has them (Settings › Queue).
    Merges,
    /// Todos that are due, the same.
    Due,
    Working,
    /// What a search finds, a bot's session by its bot's name too (`security`, `bot:security`),
    /// among the rest: whether what's typed is for a bot is Jev's to say, as for any session.
    Sessions,
    Prs,
    Recent,
}

/// A line of what was said in a session that has every typed word, from its Mac's text search.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SaidHit {
    /// The session's key here (`@<device>:<key>`).
    pub key: String,
    pub snippet: String,
    /// You wrote it; otherwise the agent did.
    pub you: bool,
    pub at: i64,
    /// How well that line matched: higher is better. Macs of earlier builds don't say.
    pub score: u8,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SaidFound {
    pub hits: Vec<SaidHit>,
    /// A Mac is still reading sessions for the first time, so more may match soon.
    pub building: bool,
}

/// A PR on one of the Macs: from its PR list (Macs from 2026-10-10 send one), else the PR of one
/// of its worktrees.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrRow {
    /// `owner/name#number` (`name#number` for a worktree's PR whose repo has no GitHub name).
    pub key: String,
    /// The Mac to ask about it: one that's online, where several list it.
    pub device: String,
    pub device_name: String,
    /// `owner/name`, which the requests about it name it by; empty for a worktree's PR whose repo
    /// has no GitHub name.
    pub slug: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `draft`, `open`, `approved`, `changes`, `merged` or `closed`.
    pub state: String,
    /// Open (not merged or closed), as `PrState::is_open` reads it: what the Merge button names
    /// itself by ("Merge…" vs "Branch…").
    pub open: bool,
    pub failing: u32,
    /// Checks still running.
    pub pending: u32,
    pub passed: u32,
    /// `clean`, `conflicts`, `behind`, `blocked`, `unstable` or `unknown`.
    pub merge: String,
    /// Whether the Merge button is prominent: open and mergeable now (`Merge::Clean` or
    /// `Merge::Unstable`).
    pub merge_prominent: bool,
    /// Whether an open PR can merge, in words, shown under its state and checks (`pr_merge_words`).
    /// Resting only on approvals of an earlier commit (`stale`), it isn't called ready (lists.rs
    /// `pr_ready`): its stale line says why GitHub would merge it all the same.
    pub merge_words: Option<String>,
    /// Its repo's name.
    pub repo: String,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub project: String,
    pub updated_at: i64,
    pub author: Option<String>,
    /// An account of yours opened it (`github::You`).
    pub mine: bool,
    /// Its Mac (`device`) is signed in to GitHub as the account that opened it, so an approval of
    /// it can't go from there.
    pub opened_by_its_mac: bool,
    /// It waits on your review: asked for, open, not snoozed, not held by Codealong's own review.
    pub waits: bool,
    /// What it waits on you as in Queue: your review, or yours to merge. None where it doesn't, or
    /// its Mac's queue leaves that kind out (`Waits::waits_on`).
    pub queued: Option<Waits>,
    /// Since when it waits on you as that: when your review was last asked for, else, and for one
    /// to merge, when it last changed.
    pub queued_since: i64,
    /// Its repo puts its reviews ahead of everything else that waits on you.
    pub review_first: bool,
    /// Your review is asked for, whether it waits on you now or is snoozed.
    pub review_requested: bool,
    pub requested_by: Option<String>,
    pub requested_at: Option<i64>,
    pub snoozed_until: Option<i64>,
    /// What ends your review's snooze sooner (`PrCard::snoozed_wake`): its checks finishing or
    /// activity on it, `snoozed_until` the latest. None from Macs before 0.38.
    pub snoozed_wake: Option<SnoozeWake>,
    pub pinned: bool,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    /// The sessions on it, by their keys here (`@<device>:<key>`), its primary one first: the ones
    /// that worked on it, then while it's open the conversation or bot whose helper did
    /// (`PrCard::helper_parents`), as the Mac's panel lists them. Where a Mac sends no PR list, its
    /// worktree's sessions count.
    pub sessions: Vec<String>,
    /// The sessions a Mac's PR card says worked on it (`PrCard::sessions`), by their keys here,
    /// without the helpers' conversations and the worktree's that `sessions` adds (`pr_owners`).
    pub worked_on: Vec<String>,
    /// The session a Mac tells of what happens on it; none from Macs before 2026-10-29.
    pub primary: Option<PrPrimary>,
    /// Its labels on GitHub, in the order of their names; none from Macs before 2026-10-17.
    pub labels: Vec<PrLabelRow>,
    /// It's approved, but only by approvals of an earlier commit than the one it's at, which
    /// GitHub still counts: who approved which, in a sentence (prStatus.ts `staleWords`).
    pub stale: Option<String>,
    /// Where Codealong's own review of it stands on its Mac, once it's had one.
    pub agent_review: Option<AgentReviewLine>,
    /// Whose move it is, where its review state doesn't say; none from Macs before 2026-10-23.
    pub turn: Option<PrTurn>,
    /// The same, and while Codealong's agent holds it from you too, for why one you've reviewed is
    /// back (review.rs `asked_again`).
    pub back: Option<PrTurn>,
    /// Where Codealong's agent stands on it, which says more than whose move it is and goes in its
    /// place; none from Macs before 2026-11-09.
    pub agent: Option<PrAgent>,
    /// Where it stands, in a few words, as its row says it under its title and a session on it
    /// beside its number (`pr_standing`).
    pub standing: PrStanding,
    /// Its icon beside its number (`pr_mark`).
    pub mark: PrMark,
    /// Every key its Macs name it by, in lower case, `key`'s among them: one from before its repo
    /// was renamed, say, or its own in another case, any of which a session's worktree PR
    /// (`WorktreePr::key`) can have, so it's found by those whatever their case.
    pub known_as: Vec<String>,
    /// What an agent of yours is doing on it while it's open and one of its sessions, on any Mac,
    /// is working (`pr_agent_work`): what it would ask of you waits on that.
    pub agent_work: Option<PrAgentWork>,
    /// The bot it's with on one of its Macs; none for a PR that's no bot's, and from Macs before 0.66.
    pub bot: Option<PrBotRow>,
    /// What it asks you in its description or its discussion, over its box (asked.rs); none where it
    /// asks nothing, once you've answered, and from Macs that don't say.
    pub asked: Option<PrAsked>,
}

/// The bot a PR is with (the main repo's bots/owner.rs, PrBot.tsx): the one it was handed to, or whose
/// helper works on it, which alone asks you about it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrBotRow {
    /// Its key here, which its page goes by (`BotRow::key`).
    pub key: String,
    /// Its Mac, which keeps its picture.
    pub device: String,
    pub name: String,
    pub face: Option<crate::Emblem>,
    /// How it came to have the PR and what that comes to, in a sentence (PrBot.tsx `prBotWords`,
    /// without the name it leads with, which its face beside it says).
    pub says: String,
    /// Its Mac lists it, so there's a page to open.
    pub listed: bool,
}

/// The bot `p` is with on `d`, whose bots are `cards`. One whose own work it is has it only while it's
/// open (`open`, on whichever Mac knows best: one that's away has it as it was before it merged); one
/// it was handed to, until it's back.
fn pr_bot(p: &codealong_peer::pr::PrCard, open: bool, d: &codealong_peer::client::Device, cards: &[codealong_peer::bots::BotCard]) -> Option<PrBotRow> {
    let b = p.bot.as_ref().filter(|b| open || b.hand_over.is_some())?;
    let name = if b.name.trim().is_empty() { b.slug.clone() } else { b.name.clone() };
    let how = match (&b.hand_over, &b.from) {
        (Some(_), Some(from)) => format!("{from} handed it to {name}"),
        (Some(_), None) => format!("You handed it to {name}"),
        (None, _) => format!("{name} or one of its helpers works on it"),
    };
    Some(PrBotRow {
        key: remote_key(&d.short, &b.id),
        device: d.key.clone(),
        says: format!("{how}, so it\u{2019}s the bot that asks you about it"),
        face: b.face.as_ref().map(crate::Emblem::from),
        listed: cards.iter().any(|c| c.id == b.id),
        name,
    })
}

/// What an agent of yours is doing on an open PR (PrsView.tsx `prAgentWork`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrAgentWork {
    /// It's out for review, and the agent answers what came of that: changes asked for, comments,
    /// failing checks, a conflict or a branch behind its base.
    Fixing,
    /// A draft, not ready for review, that the agent works on.
    Working,
}

/// Whether a session that worked on a PR lends it that an agent of yours is at work on it, as the
/// Mac's PRs view counts one (PrsView.tsx `prSessionsNow`, `prAgentWork`): listed in the PR's own
/// worktree rather than visiting it from another (one agent that made many worktrees would
/// otherwise put all of their PRs at work), not archived, and working, or set aside until its side
/// conversation answers, its reply waiting a moment to be read, or its turn over while its
/// reporting helpers work, which are listed with what's working (lanes.ts `listedStatus`); one that
/// paged you mid-turn, or whose bot asked you something, is listed with what needs you. Not a session of Codealong's own
/// review of it while it works for that review: Agent reviewing is that one's. One you're talking
/// to works for you.
fn works_on_pr(s: &codealong_peer::model::Session) -> bool {
    use codealong_peer::model::Status as S;
    let working = s.status == S::Working || (s.aside.is_some() && s.status == S::Needs) || (s.reading.is_some() && s.status == S::Unread) || s.waiting_on_helpers();
    let reviewing = s.helper.as_ref().is_some_and(|h| h.pr.is_some()) && s.helps_an_agent();
    s.visitor.is_none() && !s.archived && working && s.midturn_wait().is_none() && !reviewing
}

/// Whether a Mac's PR card has a session at work on it there (`works_on_pr`): each of its sessions
/// looked up in the worktree it's listed under, or, from Macs before 2026-10-29, which don't say
/// which, where it's listed as its own.
fn card_at_work(p: &codealong_peer::pr::PrCard, lanes: &[codealong_peer::model::Lane]) -> bool {
    p.sessions.iter().enumerate().any(|(i, key)| {
        let under = p.session_lanes.get(i);
        lanes.iter().filter(|l| under.is_none_or(|id| *id == l.id)).flat_map(|l| l.sessions.iter()).filter(|s| s.key == *key && (under.is_some() || s.visitor.is_none())).any(works_on_pr)
    })
}

/// What an agent of yours is doing on a PR, once every Mac has said whether a session of it is at
/// work (`at_work`): Working on a draft, Fixing one out for review; none when it isn't open.
fn pr_agent_work(pr: &PrRow, at_work: bool) -> Option<PrAgentWork> {
    match pr.state.as_str() {
        _ if !at_work => None,
        "merged" | "closed" => None,
        "draft" => Some(PrAgentWork::Working),
        _ => Some(PrAgentWork::Fixing),
    }
}

/// Where a PR stands, as GitHub's merge box would lead with it and the Mac's pill puts it
/// (prStatus.ts): what's wrong first, then where Codealong's agent stands, whose move it is, and
/// what its review and checks come to.
#[derive(uniffi::Record, Clone, Debug, Default, PartialEq)]
pub struct PrStanding {
    pub kind: PrStandingKind,
    /// "2 checks failing", "Author replied", "Approved \u{b7} ready to merge".
    pub words: String,
}

/// Which of a PR's standings it is, which says how it's drawn.
#[derive(uniffi::Enum, Clone, Debug, Default, PartialEq, Eq)]
pub enum PrStandingKind {
    Merged,
    Closed,
    /// It asks you something its review doesn't answer (`PrRow::asked`): yours to answer now, or a
    /// bot's to put to you first.
    Asked { yours: bool },
    Failing,
    /// Codealong's agent approves it.
    AgentApproves,
    /// Codealong's agent reviews it, or reviews it again, before it's your move.
    AgentReviewing,
    Draft,
    /// Whose move it is (`PrTurn`): its kind (`reply-needed`, `rereview-asked`, `assigned`, ...),
    /// and that the move is yours.
    Turn { turn: String, yours: bool },
    /// Changes were asked for.
    Changes,
    Conflicts,
    ChecksRunning,
    /// Approved only before its latest commits, which GitHub still counts.
    StaleApproval,
    Approved,
    ChecksPassed,
    #[default]
    Open,
}

/// A PR's icon beside its number, as the Mac's row draws it: merged, closed, a draft, waiting on
/// your review, failing its checks, else open.
#[derive(uniffi::Enum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrMark {
    #[default]
    Open,
    Draft,
    Waits,
    Failing,
    Merged,
    Closed,
}

/// Where a PR stands (`PrStanding`).
pub(crate) fn pr_standing(pr: &PrRow) -> PrStanding {
    use PrStandingKind as K;
    let said = |kind: K, words: &str| PrStanding { kind, words: words.to_string() };
    match pr.state.as_str() {
        "merged" => return said(K::Merged, "Merged"),
        "closed" => return said(K::Closed, "Closed"),
        _ => {}
    }
    // Something waits for your words, which nothing else on its row says (rowEnds.ts `prEndWord`).
    let asked = |a: &PrAsked| said(K::Asked { yours: a.yours }, &a.words);
    if let Some(a) = pr.asked.as_ref().filter(|a| a.yours) {
        return asked(a);
    }
    if pr.failing > 0 {
        return said(K::Failing, &if pr.failing == 1 { "1 check failing".to_string() } else { format!("{} checks failing", pr.failing) });
    }
    if let Some(a) = &pr.asked {
        return asked(a);
    }
    // Where the agent stands says more still, a draft's too, as the Mac's pill leads with it.
    if let Some(a) = &pr.agent {
        return said(if a.kind == PrAgentKind::Approves { K::AgentApproves } else { K::AgentReviewing }, &a.words);
    }
    if pr.state == "draft" {
        return said(K::Draft, "Draft");
    }
    // Whose move it is says more than GitHub's state, as the Mac's pill has it in its place.
    if let Some(t) = &pr.turn {
        return said(K::Turn { turn: t.kind.clone(), yours: t.yours }, &t.words);
    }
    let ready = pr.merge == "clean";
    match () {
        _ if pr.state == "changes" => said(K::Changes, "Changes asked for"),
        _ if pr.merge == "conflicts" => said(K::Conflicts, "Conflicts"),
        _ if pr.pending > 0 => said(K::ChecksRunning, "Checks running"),
        // Approvals of an earlier commit alone don't make it ready to merge (`stale_words`).
        _ if pr.state == "approved" && pr.stale.is_some() => said(K::StaleApproval, "Stale approval"),
        _ if pr.state == "approved" => said(K::Approved, &format!("Approved{}", if ready { READY_TOO } else { "" })),
        _ if pr.passed > 0 => said(K::ChecksPassed, "Checks passed"),
        _ => said(K::Open, "Open"),
    }
}

/// What an approval's standing adds when its PR is ready to merge.
const READY_TOO: &str = " \u{b7} ready to merge";

/// A standing as a row under the Ready to merge heading says it: without "ready to merge", which
/// the heading says (the Mac's PrsView.tsx leaves the row's Ready to merge pill out there).
pub(crate) fn under_ready_heading(s: &mut PrStanding) {
    if let Some(words) = s.words.strip_suffix(READY_TOO) {
        s.words = words.to_string();
    }
}

/// A PR's icon (`PrMark`).
pub(crate) fn pr_mark(pr: &PrRow) -> PrMark {
    match pr.state.as_str() {
        "merged" => PrMark::Merged,
        "closed" => PrMark::Closed,
        "draft" => PrMark::Draft,
        _ if pr.waits => PrMark::Waits,
        _ if pr.failing > 0 => PrMark::Failing,
        _ => PrMark::Open,
    }
}

/// Whether a PR's Merge button is prominent: open and mergeable now (`Merge::Clean` or
/// `Merge::Unstable`).
fn pr_merge_prominent(state: PrState, merge: Merge) -> bool {
    state.is_open() && matches!(merge, Merge::Clean | Merge::Unstable)
}

/// Whether an open PR can merge, as the board reads it, in words for its page header. Resting only
/// on approvals of an earlier commit (`stale`), it isn't called ready (lists.rs `pr_ready`): its
/// stale line says why GitHub would merge it all the same.
fn pr_merge_words(state: PrState, merge: Merge, base: Option<&str>, stale: bool) -> Option<String> {
    if !state.is_open() {
        return None;
    }
    if stale && matches!(merge, Merge::Clean | Merge::Unstable) {
        return None;
    }
    let base = base.unwrap_or("its base");
    match merge {
        Merge::Clean => Some("Ready to merge".into()),
        Merge::Conflicts => Some(format!("Conflicts with {base}")),
        Merge::Behind => Some(format!("Behind {base}")),
        Merge::Blocked => Some("Merging is blocked".into()),
        Merge::Unstable => Some("Ready to merge, with checks the repo doesn\u{2019}t require not passing".into()),
        Merge::Unknown => None,
    }
}

/// A label on a PR, as its repo on GitHub defines it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrLabelRow {
    pub name: String,
    /// Its color, as GitHub keeps it; none when GitHub gave none that reads as one.
    pub color: Option<LabelColor>,
    pub description: Option<String>,
}

/// A label's color, each part from 0 to 1.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq)]
pub struct LabelColor {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl PrLabelRow {
    fn of(l: &codealong_peer::model::PrLabel) -> PrLabelRow {
        // Six hex digits, as the Mac sends them.
        let part = |i: usize| l.color.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).map(|v| f32::from(v) / 255.0);
        let color = match (l.color.len(), part(0), part(2), part(4)) {
            (6, Some(red), Some(green), Some(blue)) => Some(LabelColor { red, green, blue }),
            _ => None,
        };
        PrLabelRow { name: l.name.clone(), color, description: l.description.clone() }
    }
}

/// The latest round of Codealong's automatic review of a PR, as the line over the Mac's review box
/// says it (review.ts `autoReviewWords`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct AgentReviewLine {
    /// `queued`, `reviewing`, `posted`, `drafted`, `kept`, `skipped`, `failed`, or `submitted`
    /// once it went as your review, for its icon.
    pub stage: String,
    /// "Agent reviewed 1a2b3c4 and commented".
    pub says: String,
    /// What its agent would do with the PR, while its review hasn't gone as yours: "Suggests
    /// approving".
    pub suggests: Option<String>,
    /// The verdict `suggests` puts in words, for its color.
    pub verdict: Option<crate::prs::PrVerdict>,
    /// Commits came after the one it's of, so what it suggests was of an earlier one
    /// (`of_earlier_commits`).
    pub behind: bool,
}

/// The round a card has of a PR, as its page says it.
fn agent_round(p: &codealong_peer::pr::PrCard) -> Option<AgentReviewLine> {
    let r = p.auto_review.as_ref()?;
    Some(AgentReviewLine { behind: of_earlier_commits(p, r), ..agent_review_line(r) })
}

/// The round on a PR's card is of an earlier commit than the PR is at, which the card names nowhere:
/// but it has its Mac's own round of that commit, and when that Mac last finished one (the engine's
/// autoreview.rs `shared_review`). So it's behind where the round of the PR's commit is another, or
/// there's none and this is the one its Mac last finished. Another machine's round shown there is
/// of the PR's commit always, and a Mac that sends neither doesn't say. Nor does one that keeps
/// another's review of a PR of yours (own.rs `import`), which is in neither: that reads as of the
/// PR's commit, as it mostly is, and names its own.
fn of_earlier_commits(p: &codealong_peer::pr::PrCard, r: &codealong_peer::pr::AutoReview) -> bool {
    p.shared_review.as_ref().is_some_and(|s| match &s.round {
        Some(now) => now.head != r.head,
        None => s.last_done == Some(r.at),
    })
}

/// What a PR's card says of Codealong's own review of it, from the round a Mac sends.
fn agent_review_line(r: &codealong_peer::pr::AutoReview) -> AgentReviewLine {
    use crate::prs::PrVerdict;
    use codealong_peer::pr::{ReviewStage, Verdict};
    let at = r.head.get(..7).unwrap_or(&r.head);
    if let Some(v) = r.submitted {
        let says = match v {
            Verdict::Approve => format!("Agent approved {at} for you"),
            Verdict::RequestChanges => format!("Agent requested changes on {at} for you"),
            Verdict::Comment => format!("Agent commented on {at} for you"),
        };
        return AgentReviewLine { stage: "submitted".into(), says, suggests: None, verdict: None, behind: false };
    }
    let (stage, says) = match r.stage {
        ReviewStage::Queued => ("queued", format!("Agent review of {at} to come")),
        ReviewStage::Reviewing => ("reviewing", format!("Agent reviewing {at}")),
        ReviewStage::Posted => ("posted", format!("Agent reviewed {at} and commented")),
        ReviewStage::Drafted => ("drafted", format!("Agent drafted a review of {at}")),
        ReviewStage::Kept => ("kept", format!("Agent reviewed {at}")),
        ReviewStage::Skipped => ("skipped", format!("Agent passed on {at}")),
        ReviewStage::Failed | ReviewStage::Other => ("failed", format!("Agent\u{2019}s review of {at} didn\u{2019}t get done")),
    };
    let (suggests, verdict) = r
        .suggests
        .filter(|_| matches!(r.stage, ReviewStage::Posted | ReviewStage::Drafted | ReviewStage::Kept))
        .map(|v| match v {
            Verdict::Approve => ("Suggests approving", PrVerdict::Approve),
            Verdict::RequestChanges => ("Suggests changes", PrVerdict::RequestChanges),
            Verdict::Comment => ("Suggests a comment", PrVerdict::Comment),
        })
        .map(|(words, verdict)| (words.to_string(), verdict))
        .unzip();
    AgentReviewLine { stage: stage.into(), says, suggests, verdict, behind: false }
}

/// A PR's primary session, on the Mac that says so: each Mac works out its own from its own
/// sessions' records (the engine's board.rs `pr_primary`), so the first of the Macs listed that
/// names one speaks for the PR here.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrPrimary {
    /// Its key here (`@<device>:<key>`).
    pub key: String,
    /// What being its primary session means, and why this one is (prStatus.ts `primaryWords`).
    pub says: String,
}

/// Another session that owns PRs a session is on (the PRs' primary, `PrRow::primary`), as the
/// Mac's session header names it on a chip that goes to it (PeerTalkBits.tsx `OtherOwnerChips`),
/// so which session has the PR is plain. One for each owner, saying all it owns (41d89970).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrOwner {
    /// The owner's key here (`@<device>:<key>`).
    pub key: String,
    /// The PRs' numbers, as they came.
    pub numbers: Vec<u64>,
    /// Them in words, as the Mac's chip says what it owns: "#12", "#12 and #13", "#12, #13 and
    /// #14"; a number two of them share is said as each one's key ("northwind/app#12 and
    /// kestrel/app#12").
    pub what: String,
    /// The owner's title, as its Mac has it.
    pub title: String,
}

/// The other sessions that own the open PRs `session` is on, two at most, each once with every
/// PR of those it owns, as the Mac's header names them: the PRs whose cards list it among the
/// sessions that worked on them
/// (`PrRow::worked_on`, as the Mac's board.rs `pr_items`), else its worktree's PR where it's on
/// the worktree's branch (lanes.ts `sessionPrs`); none for a PR it owns itself, or that has no
/// primary. The worktree's PR is found by any key its Macs name it by (`PrRow::known_as`), as
/// `Store.pr` finds it. Only owners `title` names count, before the two are taken, as the Mac's
/// header names only the ones its window can (PeerTalkBits.tsx, since 4ff42c38): a PR keeps as
/// its primary a session you marked done this week, which may be in an archive not read here.
fn pr_owners_named(session: crate::SessionRow, prs: Vec<PrRow>, mut title: impl FnMut(&str) -> Option<String>) -> Vec<PrOwner> {
    let worked: Vec<&PrRow> = prs.iter().filter(|p| p.worked_on.contains(&session.key)).collect();
    let on: Vec<&PrRow> = if worked.is_empty() {
        let its = |p: &PrRow| session.worktree_pr.as_ref().is_some_and(|w| w.its && (p.key == w.key || p.known_as.contains(&w.key.to_lowercase())));
        prs.iter().filter(|p| its(p)).take(1).collect()
    } else {
        worked
    };
    let mut owners: Vec<(String, String, Vec<&PrRow>)> = Vec::new();
    let mut unnamed: Vec<String> = Vec::new();
    for p in on.into_iter().filter(|p| !matches!(p.state.as_str(), "merged" | "closed")) {
        let Some(key) = p.primary.as_ref().map(|o| o.key.clone()).filter(|k| *k != session.key) else { continue };
        match owners.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, _, owned)) if !owned.iter().any(|q| q.key == p.key) => owned.push(p),
            Some(_) => {}
            None if unnamed.contains(&key) => {}
            None => match title(&key) {
                Some(t) => owners.push((key, t, vec![p])),
                None => unnamed.push(key),
            },
        }
    }
    owners.truncate(2);
    // A number two of the PRs named share (in two repos, or two forks of one), the same owner's or
    // not, is said as each one's whole key, so neither is lost and each entry says which it means.
    let named: Vec<&PrRow> = owners.iter().flat_map(|(_, _, owned)| owned.iter().copied()).collect();
    let shared = |n: u64| named.iter().filter(|q| q.number == n).count() > 1;
    owners
        .into_iter()
        .map(|(key, title, owned)| {
            let names: Vec<String> = owned.iter().map(|q| if shared(q.number) { q.key.clone() } else { format!("#{}", q.number) }).collect();
            PrOwner { key, numbers: owned.iter().map(|q| q.number).collect(), what: listed_in_words(&names), title }
        })
        .collect()
}

/// Things in a list as words: "a", "a and b", "a, b and c" (the Mac's `OtherOwnerChips`).
fn listed_in_words(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A PR's primary session as a Mac's card names it, in the words the Mac's tag has for another
/// machine's: it's that Mac's to nudge and to pick.
fn primary_of(p: &codealong_peer::pr::PrCard, d: &codealong_peer::client::Device) -> Option<PrPrimary> {
    use codealong_peer::pr::PrimaryBy;
    let key = p.primary.as_deref()?;
    let why = match p.primary_by {
        Some(PrimaryBy::Picked) => "It was picked as the primary one. ",
        Some(PrimaryBy::Pushed) => "It pushed to the PR\u{2019}s branch most. ",
        Some(PrimaryBy::Opened) => "It opened the PR, and no other session pushed to it more. ",
        Some(PrimaryBy::Started) => "No session\u{2019}s records show it opened the PR or pushed to it, so it\u{2019}s the one that started first. ",
        Some(PrimaryBy::Helper) => "It started the helper that made the PR, which is done, so it took the PR over. ",
        Some(PrimaryBy::Other) | None => "",
    };
    let says = format!("The PR\u{2019}s primary session on {}: when that Mac nudges the PR, only this one is told what happens on it. {why}The PR\u{2019}s menu there picks another.", d.name);
    Some(PrPrimary { key: remote_key(&d.short, key), says })
}

/// Whose move an open PR is, where its review state doesn't say, as the Mac's pill says it in place
/// of that state (prStatus.ts `turnPill`): GitHub keeps a request for changes until its reviewer
/// approves, so a PR whose fixes are in, or whose author answered your review, would still read as
/// Changes requested.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrTurn {
    /// `reply-needed`, `rereview-asked`, `reviewer-replied`, `author-replied` or `assigned`, for its
    /// icon.
    pub kind: String,
    /// The pill's words: "Author replied".
    pub words: String,
    /// It's your move, which the Mac draws in amber, not theirs.
    pub yours: bool,
    /// What it means, in a sentence, its time as `{ago:<ms>}`.
    pub says: String,
    /// Whose doing it is, the first of them, and since when, where its Mac says.
    pub who: String,
    pub since: Option<i64>,
}

/// What a PR's card says of whose move it is, from the `turn` its Mac sends: none for a kind a later
/// Mac names, where its state says what it can.
fn turn_line(t: &codealong_peer::pr::Turn) -> Option<PrTurn> {
    use codealong_peer::pr::TurnKind;
    let who = listed(&[std::slice::from_ref(&t.who), t.also.as_slice()].concat());
    // " 4m ago", where the Mac says since when.
    let ago = t.since.map(|at| format!(" {{ago:{at}}}")).unwrap_or_default();
    let stands = "GitHub keeps a request for changes until its reviewer approves.";
    let (kind, words, yours, says) = match t.kind {
        TurnKind::ReplyNeeded => ("reply-needed", "Reply needed", true, format!("Commits came{ago} after {who} asked for changes, and nobody has said so on it. GitHub tells a reviewer of a comment or a review request, not of a push: say what changed, or ask for a review again.")),
        TurnKind::RereviewAsked => ("rereview-asked", "Re-review asked", false, format!("Waiting on {who}, who asked for changes: asked to review it again or written to{ago}. {stands}")),
        TurnKind::ReviewerReplied => ("reviewer-replied", "Reviewer replied", true, format!("{who} asked for changes, then wrote again{ago}: your move. {stands}")),
        TurnKind::AuthorReplied => ("author-replied", "Author replied", true, format!("{who} wrote{ago} after your last review or comment: your move.")),
        TurnKind::Assigned => ("assigned", "Assigned", true, format!("{who} assigned you{ago} after your last review: your move. It waits on your review until you give one, as a request for it would.")),
        TurnKind::Other => return None,
    };
    Some(PrTurn { kind: kind.into(), words: words.into(), yours, says, who: t.who.clone(), since: t.since })
}

/// Where Codealong's agent stands on a PR that waits on your review (`PrAgent::kind`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrAgentKind {
    /// Approves the commit the PR's at, waiting on your sign-off.
    Approves,
    /// Approved an earlier commit and reviews the commits pushed since.
    Rereviewing,
    /// Reviewing it before it waits on your review.
    Reviewing,
}

/// Where Codealong's agent stands on a PR that waits on your review, as the Mac's pill says it ahead
/// of whose move it is (prStatus.ts `agentPill`): approving the commit it's at, so it's yours to
/// sign off; re-reviewing the commits pushed after one it approved; or reviewing it. It says more
/// than GitHub's state, which keeps a request for changes the agent submitted for you before until
/// you approve.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrAgent {
    /// For its icon and color: the Mac draws `Approves` green, as an approval, and the others grey.
    pub kind: PrAgentKind,
    /// The pill's words: "Agent approves".
    pub words: String,
    /// What it means, in a sentence: what the Mac's pill says when you hover it.
    pub says: String,
    /// The commit it approved, short: the PR's, or the earlier one it re-reviews from.
    pub approves: Option<String>,
}

/// Where Codealong's agent stands on a PR, from the card its Mac sends (prStatus.ts `agentApproves`,
/// `approvedBefore`, `heldForAgent`): none while it holds nothing and approves nothing that's asked
/// of you, and from Macs before 2026-11-09, which send neither.
fn agent_pill(p: &codealong_peer::pr::PrCard) -> Option<PrAgent> {
    let a = p.auto_review.as_ref()?;
    if matches!(p.state, PrState::Merged | PrState::Closed) {
        return None;
    }
    // The card names no commit for the PR, but its round of the commit the PR is at does, from the
    // same rounds the agent's approval is read from: when the agent approves the PR's commit,
    // that's the round that approved it.
    let of_the_pr = |commit: &str| p.shared_review.as_ref().and_then(|s| s.round.as_ref()).is_some_and(|r| r.head == commit);
    let short = |commit: &str| commit.get(..7).unwrap_or(commit).to_string();
    let pill = |kind: PrAgentKind, words: &str, says: String, approves: Option<String>| Some(PrAgent { kind, words: words.into(), says, approves });
    match a.approves.as_deref() {
        Some(c) if !a.holds && p.review_requested && of_the_pr(c) => pill(PrAgentKind::Approves, "Agent approves", format!("Codealong\u{2019}s agent approves {}: it waits on your sign-off", short(c)), Some(short(c))),
        Some(c) if a.holds && p.review_requested && !of_the_pr(c) => pill(PrAgentKind::Rereviewing, "Agent re-reviewing", format!("Codealong\u{2019}s agent approved {} and reviews the commits since: it waits on your sign-off once the agent approves them", short(c)), Some(short(c))),
        _ if a.holds => pill(PrAgentKind::Reviewing, "Agent reviewing", "Codealong\u{2019}s agent is reviewing it: it waits on your review once that\u{2019}s done".into(), None),
        _ => None,
    }
}

/// Names as a sentence lists them: `ana`, `ana and ken`, `ana, ken and sam`.
fn listed(names: &[String]) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.join(""),
    }
}

/// A PR approved only before its latest commits, in a sentence (prStatus.ts `staleWords`): who
/// approved which commit, and that GitHub still counts it, though Codealong holds it out of Ready
/// to merge (lists.rs `pr_ready`). None for one that isn't approved, or is approved as it is.
fn stale_words(state: PrState, stale: Option<&codealong_peer::model::StaleApproval>) -> Option<String> {
    let s = stale.filter(|_| state == PrState::Approved)?;
    let at = s.commit.get(..7).unwrap_or(&s.commit);
    let who = if s.by.is_empty() { "A reviewer".to_string() } else { listed(&s.by) };
    Some(if s.by.len() > 1 {
        format!("Approved before its latest commits: {who} approved earlier ones, the latest {at}. GitHub still counts the approvals, as the repo doesn\u{2019}t dismiss them when commits come.")
    } else {
        format!("Approved before its latest commits: {who} approved {at}. GitHub still counts the approval, as the repo doesn\u{2019}t dismiss it when commits come.")
    })
}

#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum QuickRow {
    Session { row: SessionRow, said: Option<SaidHit> },
    Pr { pr: PrRow },
    Todo { todo: DueRow },
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QuickSection {
    pub group: QuickGroup,
    /// How many there are in all, for the heading; the rows can be fewer.
    pub count: u32,
    pub rows: Vec<QuickRow>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QuickList {
    pub sections: Vec<QuickSection>,
    /// Nothing typed and nothing waits on you.
    pub nothing_waits: bool,
    pub working: u32,
    /// How many archived sessions the typed words find, listed or not: what turning archived
    /// sessions on in a search would bring.
    pub archived_found: u32,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestKind {
    /// Send what's typed to a session.
    Send,
    /// Open a session: it's the one named, or it waits on you for something typing wouldn't answer.
    Open,
    /// Start a session with what's typed.
    Start,
    /// Hand it to a bot, which does it or starts a helper on it.
    Bot,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sureness {
    Sure,
    Likely,
    Unsure,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub kind: SuggestKind,
    pub key: String,
    pub p: f64,
    pub sureness: Sureness,
    /// The session to send to or open.
    pub session: Option<SessionRow>,
    /// The worktree to start in.
    pub worktree: Option<Worktree>,
    /// Claude Code makes a worktree of its own from the worktree's repo.
    pub new_worktree: bool,
    /// The bot to hand it to.
    pub bot: Option<BotRow>,
    /// What handing it to the bot does, or what it's on (`bot_why`).
    pub bot_why: String,
    /// What the bot answers on, which the box's own account and model have no say in: its session's,
    /// "claude · Opus 5.5" (quickBots.ts `botRunsOn`). Empty for one with no session, whose Mac keeps
    /// what it would start on to itself, and for any other suggestion.
    pub runs_on: String,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct RouteAnswer {
    pub suggestions: Vec<Suggestion>,
    /// Session keys Jev scored, most likely first, to rank the search by.
    pub ranked: Vec<String>,
    /// A session that may already be doing what's typed.
    pub duplicate: Option<SessionRow>,
    /// The versioned model that answered.
    pub model: String,
    pub ms: u64,
}

/// The words to look for, lowercased.
fn words_of(query: &str) -> Vec<String> {
    query.to_lowercase().split_whitespace().map(String::from).collect()
}

/// Whether `word` is in `text` (lowercased). Among other words, a word of one or two letters
/// counts only whole: "class c" shouldn't find every session with a c in it. Alone it's a search
/// as you type and matches anywhere. The Mac's quick.ts `wordAt` and its text search have the
/// same rule.
fn has_word(text: &str, word: &str, of: usize) -> bool {
    if of < 2 || word.chars().count() > 2 {
        return text.contains(word);
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(word).any(|(i, w)| edge(text[..i].chars().next_back()) && edge(text[i + w.len()..].chars().next()))
}

fn has_words(text: &str, words: &[String]) -> bool {
    words.iter().all(|w| has_word(text, w, words.len()))
}

/// Whether what's typed is worth asking a Mac where it goes: a few words, not a word or two of a search.
#[uniffi::export]
pub fn worth_routing(text: String) -> bool {
    let t = text.trim();
    t.chars().count() >= MIN_ROUTE_CHARS && t.split_whitespace().count() >= 2
}

/// The most words a search is: nothing this short started a session in two months of what the Mac's
/// panel was typed and did with it (its quick.ts `SEARCH_WORDS`, 2026-12-30).
const SEARCH_WORDS: usize = 3;

/// Whether what's typed reads as a prompt, to start, rather than a search: more words than a search
/// has, or pictures with it (`attached`). As the Mac's panel has it (`readsAsPrompt`), it goes by
/// what you wrote alone, never by what a Mac suggests.
#[uniffi::export]
pub fn reads_as_prompt(text: String, attached: bool) -> bool {
    attached || text.split_whitespace().count() > SEARCH_WORDS
}

/// Whether what's typed is long enough to look for in what sessions said.
#[uniffi::export]
pub fn worth_searching_said(query: String) -> bool {
    query.trim().chars().count() >= TEXT_SEARCH_MIN
}

/// What the last text search found that is still found by its own line: hits whose line has every
/// word typed now. They stay while the search for the new words runs, so a session found by what
/// was said doesn't drop out of the list with each key and come back when the search answers.
#[uniffi::export]
pub fn still_said(hits: Vec<SaidHit>, query: String) -> Vec<SaidHit> {
    let words = words_of(&query);
    hits.into_iter().filter(|h| has_words(&h.snippet.to_lowercase(), &words)).collect()
}

fn status_rank(s: Status) -> u8 {
    match s {
        Status::Needs | Status::Error => 0,
        Status::Unread => 1,
        Status::Working => 2,
        Status::Idle => 3,
        Status::Stopped => 4,
    }
}

fn status_time(s: &SessionRow) -> i64 {
    crate::helpers::visible(s).map(|r| r.status_since.unwrap_or(r.last_activity)).max().unwrap_or(s.last_activity)
}

fn session(row: &SessionRow) -> QuickRow {
    QuickRow::Session { row: row.clone(), said: None }
}

/// The list for what's typed (`query`) in `project` (empty for all). `said` has the Macs' text
/// search hits for it and `ranked` the sessions Jev scored, which lead the sessions found. Archived
/// sessions in `rows` are found only by words, and listed only when `archived` asks for them, after
/// the others that match as closely, as the Mac's quick panel lists them with its Archived box
/// checked: you mostly look for what you still work on.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn quick_list(rows: &[SessionRow], prs: &[PrRow], project: &str, query: &str, said: &[SaidHit], ranked: &[String], archived: bool, now: i64) -> QuickList {
    quick_list_served(rows, prs, project, query, said, ranked, archived, now, None, &Working::default())
}

/// Queue needs only the count when clear. Count families just as Sessions does without
/// sending the entire list across to Swift.
pub(crate) fn working_in(feeds: &Feeds, projects: &[String]) -> u32 {
    working_count(&crate::unarchived_rows(feeds), projects, now_ms())
}

/// In `projects`, or every one with none: a family across two of them counts once.
fn working_count(rows: &[SessionRow], projects: &[String], now: i64) -> u32 {
    let rows: Vec<_> = rows.iter().filter(|r| !r.archived && (projects.is_empty() || projects.contains(&r.project))).collect();
    crate::helpers::families(&rows, |r| crate::in_inbox(r, now)).iter()
        .filter(|r| crate::helpers::lead(r).section == InboxSection::Working).count() as u32
}

/// `quick_list`, the archived sessions found counted with what the Macs that serve them answered
/// (`served`), as the Mac's quick panel counts its own and theirs (Quick.tsx `archivedFound`), and
/// those they found found here too: a Mac's search reads what an archived session is about
/// (`Session::excerpt`), which the rows don't carry. The rows under Working go by when each came
/// there (`held`), so one keeps its place while it stays.
#[allow(clippy::too_many_arguments)]
pub(crate) fn quick_list_served(rows: &[SessionRow], prs: &[PrRow], project: &str, query: &str, said: &[SaidHit], ranked: &[String], archived: bool, now: i64, served: Option<crate::archive::Served>, held: &Working) -> QuickList {
    let inp = |p: &str| project.is_empty() || p == project;
    let words = words_of(query);
    let rows: Vec<&SessionRow> = rows.iter().filter(|r| inp(&r.project) && (!r.archived || !words.is_empty())).collect();
    let mut sections = Vec::new();

    if words.is_empty() {
        let families = crate::helpers::families(&rows, |r| crate::in_inbox(r, now));
        let rows: Vec<&SessionRow> = families.iter().map(|r| r.as_ref()).collect();
        // What's hearing a meeting leads, then what's pinned, whatever its state, helpers too: a
        // pin is yours to make.
        let listening = crate::lists::listening_of(&rows);
        let pinned = crate::lists::pinned_of(&rows);
        // Rank the whole family before putting Working away. The row that needs you might
        // be several levels down, even under an old session or a snoozed pin.
        let mut attention: Vec<_> = rows.iter().copied().map(|r| (r, crate::helpers::lead_by(r, held.queue.newest_first)))
            .filter(|(_, lead)| crate::helpers::active(lead)).collect();
        attention.sort_by(|a, b| held.order(*a, *b));
        let working = attention.iter().filter(|(_, lead)| lead.section == InboxSection::Working).count() as u32;
        let waiting = attention.iter().any(|(_, lead)| lead.section != InboxSection::Working);
        let mut shown = std::collections::HashSet::new();
        // The ones hearing and the pinned ones aren't listed again below.
        if !listening.is_empty() {
            shown.extend(listening.iter().map(|r| r.key.clone()));
            sections.push(QuickSection { group: QuickGroup::Listening, count: listening.len() as u32, rows: listening.into_iter().map(session).collect() });
        }
        if !pinned.is_empty() {
            shown.extend(pinned.iter().map(|r| r.key.clone()));
            sections.push(QuickSection { group: QuickGroup::Pinned, count: pinned.len() as u32, rows: pinned.into_iter().map(session).collect() });
        }
        // What's moved to the top, paged you or is on urgent work, in the order the queue takes it
        // (`raised_order`), ahead of the rest whatever it waits as: under their statuses' headings,
        // one waiting as Your turn went first while those under Needs you were listed before it.
        let mut top: Vec<_> = attention.iter().copied().filter(|(r, lead)| lead.raised.is_some() && lead.section != InboxSection::Working && !shown.contains(&r.key)).collect();
        if !top.is_empty() {
            // Its family goes where the first of it does in your Mac's order, which can have the turns
            // that ended ahead of what needs you.
            let place = |r: &SessionRow| {
                let of = |s: &SessionRow| crate::queue::QueuePlace {
                    key: r.key.clone(),
                    waits: if s.section == InboxSection::NeedsYou { Waits::Needs } else { Waits::Unread },
                    since: crate::status_at(s),
                    raised: s.raised.clone(),
                    finished: s.waits_finished,
                    first: false,
                };
                crate::helpers::visible(r).filter(|s| s.raised.is_some() && crate::helpers::active(s) && s.section != InboxSection::Working).map(of).min_by(|a, b| crate::queue::by_place(&held.queue, a, b))
            };
            let mut placed: Vec<_> = top.into_iter().map(|(r, lead)| (place(r).expect("its lead is ahead of the rest"), (r, lead))).collect();
            placed.sort_by(|(a, _), (b, _)| crate::queue::by_place(&held.queue, a, b));
            top = placed.into_iter().map(|(_, row)| row).collect();
            shown.extend(top.iter().map(|(r, _)| r.key.clone()));
            sections.push(QuickSection { group: QuickGroup::Top, count: top.len() as u32, rows: top.into_iter().map(|(r, _)| session(r)).collect() });
        }
        for (group, section) in [(QuickGroup::NeedsYou, InboxSection::NeedsYou), (QuickGroup::YourTurn, InboxSection::YourTurn), (QuickGroup::Working, InboxSection::Working)] {
            // With something waiting on you, what's working stays out of the way, as on the Mac.
            if waiting && section == InboxSection::Working {
                continue;
            }
            let these: Vec<_> = attention.iter().filter(|(r, lead)| lead.section == section && !shown.contains(&r.key)).map(|(r, _)| *r).collect();
            if !these.is_empty() {
                shown.extend(these.iter().map(|r| r.key.clone()));
                sections.push(QuickSection { group, count: these.len() as u32, rows: these.into_iter().map(session).collect() });
            }
        }
        // Sessions has no age or row limit. A working session keeps its place here too.
        let mut recent: Vec<&SessionRow> = rows.iter().copied().filter(|r| !shown.contains(&r.key)).collect();
        let at = |r: &SessionRow| match crate::helpers::lead(r) {
            lead if lead.section == InboxSection::Working => held.at(r, lead),
            _ => status_time(r),
        };
        recent.sort_by(|a, b| at(b).cmp(&at(a)).then_with(|| a.key.cmp(&b.key)));
        if !recent.is_empty() {
            sections.push(QuickSection { group: QuickGroup::Recent, count: recent.len() as u32, rows: recent.into_iter().map(session).collect() });
        }
        return QuickList { sections, nothing_waits: !waiting, working, archived_found: 0 };
    }

    let has_all = |hay: &str| has_words(hay, &words);
    let said: HashMap<&str, &SaidHit> = said.iter().map(|h| (h.key.as_str(), h)).collect();
    // Found by the title, by what else describes it, or by what was said, how well the line said
    // matched breaking ties among those, as on the Mac.
    let mut found: Vec<(u8, u8, QuickRow, &SessionRow)> = rows
        .iter()
        .filter_map(|r| {
            let title = r.title.to_lowercase();
            if has_all(&title) {
                Some((0, 0, session(r), *r))
            } else if has_all(&about(r)) {
                Some((1, 0, session(r), *r))
            } else if let Some(h) = said.get(r.key.as_str()) {
                Some((2, h.score, QuickRow::Session { row: (*r).clone(), said: Some((*h).clone()) }, *r))
            } else {
                served.as_ref().filter(|s| s.keys.contains(&r.key)).map(|_| (1, 0, session(r), *r))
            }
        })
        .collect();
    let archived_found = found.iter().filter(|f| f.3.archived && served.as_ref().is_none_or(|s| !s.devices.contains(&f.3.device))).count() as u32 + served.as_ref().map_or(0, |s| s.total);
    // Left out, the Done ones are still found, as the Mac's Sessions view lists them under its Done
    // & Archived heading while it's shut (boardLists.ts `archivedListed`); listed, the Done come
    // before the Archived, as there.
    if !archived {
        found.retain(|f| !f.3.archived || f.3.done);
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.3.archived.cmp(&b.3.archived)).then(b.3.done.cmp(&a.3.done)).then(status_rank(a.3.listed_status()).cmp(&status_rank(b.3.listed_status()))).then(b.3.last_activity.cmp(&a.3.last_activity)).then_with(|| a.3.key.cmp(&b.3.key)));
    let count = found.len() as u32;
    // The ones Jev scored lead, in its order; the rest keep theirs. Before the list is cut: a bot
    // found by its name comes after every session found by its title.
    let rank = |r: &SessionRow| ranked.iter().position(|k| *k == r.key).unwrap_or(usize::MAX);
    found.sort_by_key(|f| rank(f.3));
    found.truncate(FOUND_SESSIONS);
    if !found.is_empty() {
        sections.push(QuickSection { group: QuickGroup::Sessions, count, rows: found.into_iter().map(|f| f.2).collect() });
    }

    let state_rank = |p: &PrRow| match p.state.as_str() {
        "merged" => 1,
        "closed" => 2,
        _ => 0,
    };
    let mut prs: Vec<(bool, &PrRow)> = prs
        .iter()
        .filter(|p| inp(&p.project))
        // By its labels too, as the Mac's search finds a PR.
        .filter(|p| has_all(&[format!("#{}", p.number).as_str(), &p.title, &p.repo, p.branch.as_deref().unwrap_or(""), &p.project, &p.labels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("\n")].join("\n").to_lowercase()))
        .map(|p| (has_all(&p.title.to_lowercase()), p))
        .collect();
    prs.sort_by(|a, b| b.0.cmp(&a.0).then(state_rank(a.1).cmp(&state_rank(b.1))).then(b.1.updated_at.cmp(&a.1.updated_at)).then_with(|| a.1.key.cmp(&b.1.key)));
    if !prs.is_empty() {
        sections.push(QuickSection { group: QuickGroup::Prs, count: prs.len() as u32, rows: prs.into_iter().take(FOUND_PRS).map(|(_, p)| QuickRow::Pr { pr: p.clone() }).collect() });
    }
    QuickList { sections, nothing_waits: false, working: 0, archived_found }
}

/// What a search reads of a session's row, lowercased: its title and what else describes it.
fn about(r: &SessionRow) -> String {
    // An orchestrator by the project it keeps watch over, and a bot's session by the bot's
    // name, as the Mac's search finds them (quick.ts `watches`).
    let watches = match (&r.orchestrator, &r.bot) {
        (Some(o), _) => format!("{} orchestrator", o.project.as_deref().unwrap_or(crate::ALL_PROJECTS)),
        (None, Some(b)) => format!("{} {}", b.name, b.handle),
        (None, None) => String::new(),
    };
    let labels = r.labels.iter().map(|l| l.name.as_str());
    [r.title.as_str(), &r.account, &r.worktree, &r.repo, r.branch.as_deref().unwrap_or(""), &r.project, r.pr.as_deref().unwrap_or(""), &r.device_name, &watches].into_iter().chain(labels).collect::<Vec<_>>().join("\n").to_lowercase()
}

/// A PR's key, `owner/name#number`, as GitHub names it now (its URL), so a PR is one PR however
/// its Macs name its repo: a Mac whose checkout still names a renamed or moved repo by its old
/// name lists its PRs under that one. `theirs`, its Mac's key, when its URL isn't a PR's.
pub(crate) fn pr_key(url: &str, theirs: &str) -> String {
    let named = || {
        let mut parts = url.split_once("://")?.1.split('/').skip(1);
        let (owner, name) = (parts.next()?, parts.next()?);
        let number: u64 = parts.next().filter(|p| *p == "pull").and(parts.next())?.split(['#', '?']).next()?.parse().ok()?;
        Some(format!("{owner}/{name}#{number}"))
    };
    named().unwrap_or_else(|| theirs.to_string())
}

/// The PR a link goes to, by its key (`pr_key`), for a conversation to open it here where the
/// phone lists it, as the Mac does (PrLink.tsx); none for a link that isn't to a PR itself: one to
/// its files or a comment on it goes to GitHub, which shows that, as does anything else. Its host
/// is for the caller to match with the PR's own address.
#[uniffi::export]
pub fn pr_key_of(url: String) -> Option<String> {
    let after = url.split_once("/pull/")?.1;
    after.trim_end_matches('/').bytes().all(|b| b.is_ascii_digit()).then(|| pr_key(&url, "")).filter(|k| !k.is_empty())
}

/// Whether a PR, by its `key` and its Mac's own for it (`theirs`), is new to `seen`, which keeps
/// both from now on: a Mac whose feed is from before its repo was renamed has the old URL, where
/// another Mac may still name the repo the old way.
pub(crate) fn first_seen(seen: &mut std::collections::HashSet<String>, key: &str, theirs: &str) -> bool {
    let (key, theirs) = (key.to_lowercase(), theirs.to_lowercase());
    let new_theirs = theirs == key || seen.insert(theirs);
    seen.insert(key) && new_theirs
}

/// Every worktree's PR on the linked Macs, once each, those `you` opened as yours, with the
/// sessions that worked on it on any of them.
pub(crate) fn all_prs(feeds: &Feeds, you: &crate::github::You) -> Vec<PrRow> {
    let worktrees = all_worktrees(feeds);
    let projects = crate::Projects::of_feeds(feeds);
    let open_now = crate::session_prs::OpenPrs::of(feeds.iter().map(|(_, r)| *r));
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<PrRow> = Vec::new();
    // Each PR's place in `out`, by its key and its Macs' own for it, in lower case.
    let mut at: HashMap<String, usize> = HashMap::new();
    // Each Mac's PR list, the ones online first, of those the ones that take remote control, then
    // the ones signed in to GitHub as you: a PR two Macs list is asked about where it can be read,
    // and reviewed and merged as you.
    let mut macs: Vec<&(codealong_peer::client::Device, &codealong_peer::feed::Replica)> = feeds.iter().collect();
    macs.sort_by_key(|(d, _)| (!d.online, !d.remote_control, !you.signs_in(&d.key)));
    // The PRs, by their place in `out`, that a Mac of your account has said whose move they are,
    // or that it's no one's: a Mac after it, which can be behind, has no say.
    let mut told = std::collections::HashSet::new();
    // The PRs, by their place in `out`, that a Mac of your account has sent Codealong's review of:
    // of your Macs, only the one that reviews a PR sends its round, the others leaving it to that
    // one (the main repo's peerfeed.rs), so the first that has one says where the agent stands,
    // wherever it sorts.
    let mut reviewed = std::collections::HashSet::new();
    // The PRs, by their place in `out`, whose row is from a Mac of your account, so that whether
    // it asks for your review is yours.
    let mut rows_yours = std::collections::HashSet::new();
    // The PRs, by their place in `out`, that a session on any Mac is at work on (`pr_agent_work`).
    let mut at_work = std::collections::HashSet::new();
    // What each Mac of your account has of the PRs, by their place in `out`, for what they ask you.
    let mut lists: HashMap<usize, Vec<crate::asked::Listed>> = HashMap::new();
    // The PRs, by their place in `out`, that another Mac's queue can have though the row's own
    // leaves them out: that Mac says they wait and keeps the kind out of its queue, or, for one to
    // merge, is from before 0.63 or signed in as an account that didn't open it, and doesn't say.
    // Where it says they don't wait (snoozed there, say), they don't.
    let (mut left_out, mut unsaid) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    for (d, replica) in macs {
        // Whose move a PR is, as this Mac works it out for the account it's signed in as (a Mac
        // signed in as another, a bot your agents open PRs as, has no say): none while Codealong's
        // agent reviews it, which holds it out of what waits on you though your review is asked
        // for, where the Mac's pill says Agent reviewing ahead of it (prStatus.ts `agentPill`): it
        // isn't your move until that's done. A review you snoozed doesn't wait either way, so then
        // the Mac's own round under way says it.
        let ours = !you.signs_in_as_another(&d.key);
        // Only a Mac of your account says what's yours to merge: one signed in as another, a bot
        // your agents open PRs as, says what's that one's.
        let merges = |p: &codealong_peer::pr::PrCard| ours && p.waits_to_merge;
        let queued = |p: &codealong_peer::pr::PrCard| {
            let as_ = if p.waits { Waits::Reviews } else { Waits::Merges };
            ((p.waits || merges(p)) && as_.waits_on(replica.device.queue.as_ref())).then_some(as_)
        };
        let since = |p: &codealong_peer::pr::PrCard| p.requested_at.filter(|_| p.waits).unwrap_or(p.updated_at);
        let turn = |p: &codealong_peer::pr::PrCard| {
            use codealong_peer::pr::ReviewStage;
            let held = p.review_requested
                && match p.snoozed_until {
                    None => !p.waits,
                    Some(_) => p.auto_review.as_ref().is_some_and(|a| matches!(a.stage, ReviewStage::Queued | ReviewStage::Reviewing)),
                };
            p.turn.as_ref().filter(|_| !held).and_then(turn_line)
        };
        for p in &replica.prs {
            let key = pr_key(&p.url, &p.key);
            let sessions: Vec<String> = p.sessions.iter().map(|k| remote_key(&d.short, k)).collect();
            // Listed with it, not at work on it (`card_at_work`): what they do isn't the PR's. While
            // it's open, as their own pages have it (`SessionPrs`), whichever Mac is behind.
            let parents: Vec<String> = p.helper_parents.iter().filter(|_| open_now.has(p)).map(|k| remote_key(&d.short, k)).collect();
            if !first_seen(&mut seen, &key, &p.key) {
                // Another Mac lists it too: the sessions there worked on it as well, and where no Mac
                // of your account has said whose move it is, it can, while the Mac it's asked of
                // has it open.
                if let Some(i) = place(&mut at, &key, &p.key, None) {
                    if ours {
                        lists.entry(i).or_default().push(crate::asked::Listed { mac: d, replica, card: p });
                    }
                    add_sessions(&mut out[i].worked_on, sessions.clone());
                    add_sessions(&mut out[i].sessions, sessions);
                    add_sessions(&mut out[i].sessions, parents);
                    if card_at_work(p, &replica.lanes) {
                        at_work.insert(i);
                    }
                    if out[i].primary.is_none() {
                        out[i].primary = primary_of(p, d);
                    }
                    if out[i].bot.is_none() {
                        out[i].bot = pr_bot(p, open_now.has(p), d, &replica.bots);
                    }
                    // One that's away may have it as it was before it merged, or was snoozed.
                    let as_new = p.updated_at >= out[i].updated_at && out[i].open && out[i].snoozed_until.is_none();
                    if ours && out[i].queued.is_none() {
                        if let Some(q) = queued(p).filter(|q| left_out.contains(&i) || (*q == Waits::Merges && as_new && unsaid.contains(&i))) {
                            (out[i].queued, out[i].queued_since) = (Some(q), since(p));
                            // Merged from the Mac whose account it's yours to merge as.
                            if q == Waits::Merges && !out[i].opened_by_its_mac {
                                (out[i].device, out[i].device_name, out[i].opened_by_its_mac) = (d.key.clone(), d.name.clone(), p.mine);
                            }
                        }
                    }
                    let open = !matches!(out[i].state.as_str(), "draft" | "merged" | "closed");
                    if ours && open && told.insert(i) {
                        out[i].turn = turn(p);
                        out[i].back = p.turn.as_ref().and_then(turn_line);
                    }
                    // A draft asked of you is reviewed too; the line over the review box goes with
                    // the pill, where the Mac it's asked of sent none. Macs read GitHub each on
                    // their own, so one that hasn't seen the PR change as the Mac it's asked of has
                    // can have an approval of a commit pushed over since, or ask a sign-off of a
                    // review you've given: only one as up to date says. A row from a Mac signed
                    // in as another account asks that account's review, not yours.
                    let done = matches!(out[i].state.as_str(), "merged" | "closed");
                    let asked = out[i].review_requested || !rows_yours.contains(&i);
                    let current = p.updated_at >= out[i].updated_at && asked;
                    if ours && !done && current && p.auto_review.is_some() && reviewed.insert(i) {
                        out[i].agent = agent_pill(p);
                        if out[i].agent_review.is_none() {
                            out[i].agent_review = agent_round(p);
                        }
                    }
                }
                continue;
            }
            place(&mut at, &key, &p.key, Some(out.len()));
            if card_at_work(p, &replica.lanes) {
                at_work.insert(out.len());
            }
            if p.waits || merges(p) {
                left_out.insert(out.len());
            }
            if !ours || !p.mine || replica.device.queue.is_none() {
                unsaid.insert(out.len());
            }
            if ours {
                lists.entry(out.len()).or_default().push(crate::asked::Listed { mac: d, replica, card: p });
                told.insert(out.len());
                rows_yours.insert(out.len());
                if p.auto_review.is_some() {
                    reviewed.insert(out.len());
                }
            }
            // A PR card doesn't carry it: its worktree's PR on the same Mac does.
            let stale = stale_words(p.state, replica.lanes.iter().filter_map(|l| l.pr.as_ref()).find(|w| !w.url.is_empty() && w.url == p.url).and_then(|w| w.stale_approval.as_ref()));
            out.push(PrRow {
                key,
                device: d.key.clone(),
                device_name: d.name.clone(),
                slug: p.repo.clone(),
                number: p.number,
                title: p.title.clone(),
                url: p.url.clone(),
                state: state_word(p.state).into(),
                open: p.state.is_open(),
                failing: p.checks.failed,
                pending: p.checks.pending,
                passed: p.checks.passed,
                merge: merge_word(p.merge).into(),
                merge_prominent: pr_merge_prominent(p.state, p.merge),
                merge_words: pr_merge_words(p.state, p.merge, p.base.as_deref(), stale.is_some()),
                repo: p.repo.rsplit('/').next().unwrap_or(&p.repo).to_string(),
                branch: Some(p.head.clone()),
                base: p.base.clone(),
                // In the project the Macs line its repo up in, as a session's is.
                project: projects.of(&p.project, &[p.repo.to_lowercase()]).unwrap_or_else(|| p.project.clone()),
                updated_at: p.updated_at,
                author: p.author.clone(),
                mine: you.opened(p.author.as_deref()),
                opened_by_its_mac: p.mine,
                waits: p.waits,
                queued: queued(p),
                queued_since: since(p),
                review_first: p.review_first,
                review_requested: p.review_requested,
                requested_by: p.requested_by.clone(),
                requested_at: p.requested_at,
                snoozed_until: p.snoozed_until,
                snoozed_wake: p.snoozed_until.and(p.snoozed_wake.map(SnoozeWake::from)),
                pinned: p.pinned,
                additions: p.additions,
                deletions: p.deletions,
                changed_files: p.changed_files,
                worked_on: sessions.clone(),
                sessions: {
                    let mut all = sessions;
                    add_sessions(&mut all, parents);
                    all
                },
                primary: primary_of(p, d),
                labels: p.labels.iter().map(PrLabelRow::of).collect(),
                stale,
                agent_review: agent_round(p),
                turn: if ours { turn(p) } else { None },
                back: p.turn.as_ref().filter(|_| ours).and_then(turn_line),
                // Your sign-off, as whose move it is, is asked of the account a Mac is signed in as.
                agent: if ours { agent_pill(p) } else { None },
                // Once the other Macs have had their say, below.
                standing: PrStanding::default(),
                mark: PrMark::default(),
                known_as: Vec::new(),
                agent_work: None,
                bot: pr_bot(p, open_now.has(p), d, &replica.bots),
                asked: None,
            });
        }
    }
    // Worktrees' PRs, from Macs that send no PR list.
    for (d, replica) in feeds {
        for l in &replica.lanes {
            let Some(pr) = &l.pr else { continue };
            // Two worktrees of one repo can be on the same PR's branch.
            let theirs = format!("{}#{}", l.repo_slug.as_deref().unwrap_or(&l.repo), pr.number);
            let key = pr_key(&pr.url, &theirs);
            let sessions: Vec<String> = l.sessions.iter().map(|s| remote_key(&d.short, &s.key)).collect();
            if !first_seen(&mut seen, &key, &theirs) {
                // Its sessions worked on it too, unless this Mac's PR list has it and says there
                // which did. A Mac leaves a PR merged or closed a day ago out of its list, though
                // its worktree still has it.
                let listed = replica.prs.iter().any(|p| pr_key(&p.url, &p.key).eq_ignore_ascii_case(&key) || p.key.eq_ignore_ascii_case(&theirs));
                if let (false, Some(i)) = (listed, place(&mut at, &key, &theirs, None)) {
                    add_sessions(&mut out[i].sessions, sessions);
                    if l.sessions.iter().any(works_on_pr) {
                        at_work.insert(i);
                    }
                }
                continue;
            }
            let Some(w) = worktrees.iter().find(|w| w.device == d.key && w.id == l.id) else { continue };
            place(&mut at, &key, &theirs, Some(out.len()));
            if l.sessions.iter().any(works_on_pr) {
                at_work.insert(out.len());
            }
            let stale = stale_words(pr.state, pr.stale_approval.as_ref());
            out.push(PrRow {
                key,
                device: d.key.clone(),
                device_name: d.name.clone(),
                slug: l.repo_slug.clone().unwrap_or_default(),
                number: pr.number,
                title: pr.title.clone(),
                url: pr.url.clone(),
                state: state_word(pr.state).into(),
                open: pr.state.is_open(),
                failing: pr.checks.failed,
                pending: pr.checks.pending,
                passed: pr.checks.passed,
                merge: merge_word(pr.merge).into(),
                merge_prominent: pr_merge_prominent(pr.state, pr.merge),
                merge_words: pr_merge_words(pr.state, pr.merge, None, stale.is_some()),
                repo: l.repo.clone(),
                branch: l.branch.clone(),
                base: None,
                project: w.project.clone(),
                updated_at: pr.updated_at,
                author: None,
                mine: false,
                opened_by_its_mac: false,
                waits: false,
                queued: None,
                queued_since: pr.updated_at,
                review_first: false,
                review_requested: false,
                requested_by: None,
                requested_at: None,
                snoozed_until: None,
                snoozed_wake: None,
                pinned: false,
                additions: 0,
                deletions: 0,
                changed_files: 0,
                worked_on: Vec::new(),
                sessions,
                primary: None,
                labels: Vec::new(),
                stale,
                agent_review: None,
                turn: None,
                back: None,
                agent: None,
                standing: PrStanding::default(),
                mark: PrMark::default(),
                known_as: Vec::new(),
                agent_work: None,
                bot: None,
                asked: None,
            });
        }
    }
    // Every key it was placed under, its own among them, each in lower case: a worktree's URL can
    // spell the repo in another case than the PR list's, either way round.
    for (name, &i) in &at {
        out[i].known_as.push(name.clone());
    }
    // Its primary session leads its sessions, as the Mac's row names it first.
    for (i, pr) in out.iter_mut().enumerate() {
        pr.agent_work = pr_agent_work(pr, at_work.contains(&i));
        pr.known_as.sort();
        pr.asked = lists.get(&i).filter(|_| pr.open).and_then(|on| crate::asked::asked_of(pr.number, &pr.known_as, &pr.device, on));
        let first = pr.primary.as_ref().and_then(|p| pr.sessions.iter().position(|s| *s == p.key));
        if let Some(i) = first {
            pr.sessions[..=i].rotate_right(1);
        }
        // What every Mac that lists it said, whose move it is and where the agent stands among it.
        pr.standing = pr_standing(pr);
        pr.mark = pr_mark(pr);
    }
    out
}

/// Where a PR is in `all_prs`'s list, by its key or its Mac's own for it, `to` putting it there;
/// both are kept for it, so a Mac that names it either way finds it.
fn place(at: &mut HashMap<String, usize>, key: &str, theirs: &str, to: Option<usize>) -> Option<usize> {
    let (key, theirs) = (key.to_lowercase(), theirs.to_lowercase());
    let found = to.or_else(|| at.get(&key).or_else(|| at.get(&theirs)).copied())?;
    at.entry(key).or_insert(found);
    at.entry(theirs).or_insert(found);
    Some(found)
}

/// Adds the sessions a PR's list doesn't have yet, after the ones it has.
fn add_sessions(to: &mut Vec<String>, sessions: Vec<String>) {
    for s in sessions {
        if !to.contains(&s) {
            to.push(s);
        }
    }
}

fn state_word(s: PrState) -> &'static str {
    match s {
        PrState::Draft => "draft",
        PrState::Open => "open",
        PrState::Approved => "approved",
        PrState::Changes => "changes",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
}

fn merge_word(m: codealong_peer::model::Merge) -> &'static str {
    use codealong_peer::model::Merge;
    match m {
        Merge::Clean => "clean",
        Merge::Conflicts => "conflicts",
        Merge::Behind => "behind",
        Merge::Blocked => "blocked",
        Merge::Unstable => "unstable",
        Merge::Unknown => "unknown",
    }
}

fn sureness(p: f64) -> Sureness {
    if p >= 0.75 {
        Sureness::Sure
    } else if p >= 0.45 {
        Sureness::Likely
    } else {
        Sureness::Unsure
    }
}

/// A key or lane id from `short`'s Mac as this phone has it: its own are made remote; those it
/// has from another Mac already are.
fn here(short: &str, id: &str) -> String {
    if split_remote(id).is_some() {
        id.to_string()
    } else {
        remote_key(short, id)
    }
}

/// A bot's id alone, however a Mac writes it (`b-1`, `bot:b-1`, `@mini:b-1`, `@mini:bot:b-1`), which
/// stays the same as the bot moves between Macs (quickBots.ts `bareBotId`).
fn bare_bot(id: &str) -> &str {
    let own = split_remote(id).map_or(id, |(_, own)| own);
    own.strip_prefix("bot:").unwrap_or(own)
}

/// Whether a session a Mac weighed is a bot without one (route.ts `isBotSessionId`), named so by a
/// Mac of 0.64 or later.
fn is_bot(id: &str) -> bool {
    split_remote(id).map_or(id, |(_, own)| own).starts_with("bot:")
}

/// What handing a bot what's typed does, or what the bot is on, as the Mac's row for it says
/// (quickBots.ts `botRowWhy`). `session` is its session's row.
pub(crate) fn bot_why(bot: &BotRow, session: Option<&SessionRow>) -> String {
    let live = session.filter(|r| r.live);
    let ahead = if bot.holds { 0 } else { bot.waiting } + u32::from(live.is_some_and(|r| r.status == Status::Working));
    let held = live.is_some_and(|r| r.at_a_prompt);
    let first = match (held, ahead) {
        (true, 0) => Some("Queues until its prompt is answered".to_string()),
        (true, n) => Some(format!("Queues until its prompt is answered \u{b7} {n} ahead of this")),
        (false, 0) => None,
        (false, n) => Some(format!("{n} ahead of this")),
    };
    let detail = bot.status.as_deref().or(bot.takes.as_deref()).map(str::to_string).or_else(|| match session {
        None => Some("Starts a session out of sight".into()),
        Some(r) if !r.live => Some("Resumes out of sight".into()),
        Some(_) if first.is_none() => Some("Coordinates this or hands off to a helper".into()),
        Some(_) => None,
    });
    first.into_iter().chain(detail).collect::<Vec<_>>().join(" \u{b7} ")
}

/// The bots a Mac weighed for what's typed, as the Mac's panel scores them (route.ts `scoreBots`).
#[derive(Default)]
struct WeighedBots<'a> {
    /// The likeliest first, each with how likely it is.
    bots: Vec<(&'a BotRow, f64)>,
    /// How likely new work is to belong in a session of its own rather than with one of them.
    standalone: f64,
    /// Their sessions, by key here: each is handed to as the bot, and not sent to apart.
    covered: std::collections::HashSet<&'a str>,
}

/// Scores each of `bots` by what would send to its session and what would give it new work. With
/// `top` (the likeliest repo's project, asked in no project), only a bot of that project
/// (`Around::bot_projects`) takes new work there; what's weighed for a bot that isn't here to hand it to goes to a session of its own.
/// A project's default bot (its Mac's `default_bot`) isn't in the feed, so one that's in no other
/// way of the project isn't taken for its own here.
fn weigh_bots<'a>(route: &api::Route, short: &str, bots: &[&'a BotRow], bot_projects: &dyn Fn(&BotRow) -> Option<Vec<String>>, top: Option<&str>) -> WeighedBots<'a> {
    // A Mac from before 0.64 weighs no bots, whose sessions are then sent to as any are.
    let weighed = !route.bots.is_empty();
    if route.action == api::Action::Find || bots.is_empty() || !(weighed || route.sessions.iter().any(|s| is_bot(&s.id))) {
        return WeighedBots { standalone: 1.0, ..WeighedBots::default() };
    }
    let prob = |a: api::Action| route.actions.iter().find(|(x, _)| *x == a).map_or(0.0, |x| x.1);
    let mut out = WeighedBots::default();
    let mut kept = std::collections::HashSet::new();
    for &bot in bots {
        let session = bot.session.as_deref();
        let sent: f64 = route.sessions.iter().filter(|s| session == Some(here(short, &s.id).as_str()) || (is_bot(&s.id) && bare_bot(&s.id) == bot.id)).map(|s| s.p).sum();
        let scoped = top.is_none_or(|project| bot_projects(bot).is_none_or(|of| of.iter().any(|p| p.eq_ignore_ascii_case(project))));
        let given = route.bots.iter().find(|b| bare_bot(&b.id) == bot.id).map_or(0.0, |b| b.p);
        if scoped && given > 0.0 {
            kept.insert(bot.id.as_str());
        }
        let p = (prob(api::Action::Send) * sent + if scoped { prob(api::Action::Start) * given } else { 0.0 }).min(1.0);
        if p >= MORE_AT {
            out.bots.push((bot, p));
            out.covered.extend(session);
        }
    }
    let dropped: f64 = route.bots.iter().filter(|b| !kept.contains(bare_bot(&b.id))).map(|b| b.p).sum();
    out.standalone = if weighed { (route.standalone + dropped).min(1.0) } else { 1.0 };
    out.bots.sort_by(|(a, x), (b, y)| y.total_cmp(x).then_with(|| a.id.cmp(&b.id)));
    out
}

/// The bot whose helper `row` is, at any depth: work a helper is on already is its bot's to hear
/// more of (route.ts `helperParentBot`). One you made your own is nobody's helper.
fn bot_helped<'a>(row: &SessionRow, bots: &[&'a BotRow], rows: &HashMap<String, SessionRow>) -> Option<&'a BotRow> {
    let mut at = row.helper_of.clone().filter(|_| row.helps_an_agent)?;
    for _ in 0..8 {
        if let Some(bot) = bots.iter().find(|b| b.key == at || b.session.as_deref() == Some(&at) || b.kept.as_deref() == Some(&at) || b.past.iter().any(|p| p.key == at)) {
            return Some(*bot);
        }
        // A copy of a bot's session that was moved says whose it is, though its bot's card may not.
        let parent = rows.get(&at)?;
        if let Some(bot) = parent.bot.as_ref().and_then(|of| bots.iter().find(|b| b.id == of.id)) {
            return Some(*bot);
        }
        at = parent.helper_of.clone()?;
    }
    None
}

/// What a Mac's answer is read against.
pub(crate) struct Around<'a> {
    pub rows: &'a HashMap<String, SessionRow>,
    /// This phone's worktrees, keyed `@<short>:<id>`.
    pub worktrees: &'a HashMap<String, Worktree>,
    /// A worktree's repo as its Mac calls it (`Northwind/atlas`), which `Route::repos` goes by: the
    /// phone lines projects up across Macs by names of its own.
    pub repo_id: &'a dyn Fn(&Worktree) -> String,
    /// The worktrees a session at the place picked moves out of (`start_worktree_in`).
    pub isolates_in: &'a [String],
    /// The bots that can be written to from here.
    pub bots: &'a [BotRow],
    /// The projects a bot is of, as the answering Mac calls them; none for every one
    /// (`crate::bot_projects`).
    pub bot_projects: &'a dyn Fn(&BotRow) -> Option<Vec<String>>,
    /// It was asked in no project.
    pub any_project: bool,
    /// Whether a session's Mac is here and takes what's sent from here.
    pub sends: &'a dyn Fn(&SessionRow) -> bool,
}

/// Handing it to `bot`, whose session's row is `session`.
fn bot_row(bot: &BotRow, session: Option<&SessionRow>, p: f64) -> Suggestion {
    let runs_on = session.map(|s| std::iter::once(s.account.clone()).chain(s.model.clone().map(|m| crate::model_name(m, Vec::new()))).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" \u{b7} ")).unwrap_or_default();
    Suggestion { kind: SuggestKind::Bot, key: format!("bot:{}", bot.id), p, sureness: sureness(p), session: None, worktree: None, new_worktree: false, bot: Some(bot.clone()), bot_why: bot_why(bot, session), runs_on }
}

/// Sending it to `row`'s session, or opening that (`open`).
fn session_row(row: &SessionRow, open: bool, p: f64) -> Suggestion {
    let kind = if open { SuggestKind::Open } else { SuggestKind::Send };
    Suggestion { kind, key: format!("{}:{}", if open { "open" } else { "send" }, row.key), p, sureness: sureness(p), session: Some(row.clone()), worktree: None, new_worktree: false, bot: None, bot_why: String::new(), runs_on: String::new() }
}

/// Whether what's typed can be sent to a session: not where it would answer a prompt the session
/// waits on you for, nor one another app runs, nor one that goes on as its copy, nor one whose Mac
/// takes nothing from here (`sends`).
fn takes_words(row: &SessionRow, sends: &dyn Fn(&SessionRow) -> bool) -> bool {
    row.host_app.is_none() && row.goes_on_as.is_none() && sends(row) && !row.at_a_prompt
}

/// Every bot and session what's typed can go to, for picking one yourself where a Mac suggests
/// another or none, as the Mac's Send to lists them: the bots, then the sessions, `project`'s
/// before the rest and the ones you wrote to last first, which an agent at work doesn't move from
/// under your finger; with `query`, those it finds. One that waits on you
/// at a prompt, or can't be sent to, is opened (`takes_words`). Helpers at work for another session
/// are found by a search alone, as in every list. `rows` is every session's, for the bots' own, and
/// `p` is 0: nobody weighed them.
fn send_to(rows: &[SessionRow], bots: &[BotRow], project: &str, query: &str, sends: &dyn Fn(&SessionRow) -> bool) -> Vec<Suggestion> {
    let words = words_of(query);
    let elsewhere = |of: &str| !project.is_empty() && of != project;
    let mut seen = std::collections::HashSet::new();
    // One on its way from a Mac to another is on both, and one bot.
    let mut bots: Vec<&BotRow> = bots.iter().filter(|b| seen.insert(b.id.as_str())).collect();
    // A bot's session is the bot's, found or not: what's sent there goes to the bot.
    let theirs: std::collections::HashSet<&str> = bots.iter().filter_map(|b| b.session.as_deref()).collect();
    let row_of = |b: &BotRow| rows.iter().find(|r| b.session.as_ref() == Some(&r.key));
    bots.retain(|b| {
        let said = [b.name.as_str(), &format!("bot:{}", b.slug), b.takes.as_deref().unwrap_or(""), b.status.as_deref().unwrap_or(""), &b.project, &b.device_name].join("\n").to_lowercase();
        has_words(&(said + "\n" + &row_of(b).map(about).unwrap_or_default()), &words)
    });
    bots.sort_by_key(|b| elsewhere(&b.project));
    let mut sessions: Vec<&SessionRow> = rows.iter().filter(|r| !r.archived && !theirs.contains(r.key.as_str()) && (!words.is_empty() || !r.unattended) && has_words(&about(r), &words)).collect();
    sessions.sort_by(|a, b| elsewhere(&a.project).cmp(&elsewhere(&b.project)).then(b.last_prompt_at.cmp(&a.last_prompt_at)).then_with(|| a.key.cmp(&b.key)));
    bots.into_iter().map(|b| bot_row(b, row_of(b), 0.0)).chain(sessions.into_iter().map(|r| session_row(r, !takes_words(r, sends), 0.0))).collect()
}

/// The bots a prompt is offered to at once, before a Mac says who could take it and whatever it says:
/// those of `project` (empty for all) you've written to most in the last month, as the Mac's panel
/// offers them (quickBots.ts `offeredBots`). Its project's default bot, which leads there, isn't in the
/// feed. Macs before 0.69 don't say how often you write to one, so none of theirs are.
fn offered(feeds: &crate::Feeds, rows: &[SessionRow], bots: &[BotRow], project: &str, now: i64) -> Vec<Suggestion> {
    let mut used: Vec<_> = bots
        .iter()
        .filter_map(|b| {
            let (d, replica) = feeds.iter().find(|(d, _)| d.key == b.device)?;
            let wrote = replica.bots.iter().find(|c| c.id == b.id)?.wrote.filter(|w| now - w.at < LATELY_MS)?;
            let named = |of: Vec<String>| crate::project_names(feeds, &d.short, project).iter().any(|n| of.iter().any(|p| p.eq_ignore_ascii_case(n)));
            let of_it = project.is_empty() || b.project.eq_ignore_ascii_case(project) || crate::bot_projects(feeds, &d.short, b).is_none_or(named);
            of_it.then_some((wrote, b))
        })
        .collect();
    used.sort_by(|(x, a), (y, b)| y.times.cmp(&x.times).then(y.at.cmp(&x.at)).then_with(|| a.key.cmp(&b.key)));
    // One on its way from a Mac to another is on both, and one bot.
    let mut seen = std::collections::HashSet::new();
    used.retain(|(_, b)| seen.insert(b.id.as_str()));
    used.into_iter().take(OFFERED).map(|(_, b)| bot_row(b, rows.iter().find(|r| b.session.as_ref() == Some(&r.key)), 0.0)).collect()
}

/// Who else could take a prompt: the bots offered at once (`Core::offered_bots`), first and in an order
/// of their own, so they hold still as a Mac's answer comes, then whom it suggests (`suggested`), each
/// once however it suggests them (quickBots.ts `composePromptRows`). `stale`: it answered for what was
/// typed before, so how likely it thought a bot isn't said.
#[uniffi::export]
pub fn who_could_take(offered: Vec<Suggestion>, suggested: Vec<Suggestion>, stale: bool) -> Vec<Suggestion> {
    let bot_of = |s: &Suggestion| match s.kind {
        SuggestKind::Bot => s.bot.as_ref().map(|b| b.id.clone()),
        SuggestKind::Send => s.session.as_ref().and_then(|r| r.bot.as_ref()).filter(|b| b.current).map(|b| b.id.clone()),
        SuggestKind::Open | SuggestKind::Start => None,
    };
    let ids: std::collections::HashSet<String> = offered.iter().filter_map(bot_of).collect();
    let weighed = |o: Suggestion| match suggested.iter().find(|s| bot_of(s) == bot_of(&o)).filter(|_| !stale) {
        Some(s) => Suggestion { p: s.p, sureness: s.sureness, ..o },
        None => o,
    };
    let bots: Vec<Suggestion> = offered.into_iter().map(weighed).collect();
    bots.into_iter().chain(suggested.iter().filter(|s| bot_of(s).is_none_or(|id| !ids.contains(&id))).cloned()).collect()
}

/// Whether `mac` (its key) is here and takes what's sent from this phone.
fn acts_on(feeds: &crate::Feeds, mac: &str) -> bool {
    feeds.iter().any(|(d, _)| d.key == mac && d.online && d.linked_back && d.remote_control)
}

/// The rows for a Mac's answer, as the Mac's panel makes them (route.ts `suggestions`). The
/// likeliest action on its likeliest target leads; runners-up follow, so a wrong guess is one
/// row away from the right one. A session that waits on you for a prompt is opened, never sent
/// to: what's typed would answer the prompt; so is one another app runs, which its Mac sends
/// nothing, and one whose Mac takes nothing from here. One whose reply asks you something is sent to.
/// New work starts in a repo: the likeliest, where a start in it goes (`start_worktree_in`), as
/// likely as the repo. It starts in one worktree only where the Mac is sure it belongs with the work
/// under way there (`JOIN_AT`, `Worktree::joins_work`). Work that belongs in none of the repos, a
/// question about nothing in them, goes to a chat in no project. Something looked for that's none of
/// the sessions weighed is what the search finds, so nothing is suggested.
/// A bot the Mac weighed for it is handed it, whichever way that comes out likelier (`weigh_bots`).
/// `short` is the answering Mac's short id.
pub(crate) fn suggestions(route: &api::Route, short: &str, around: &Around) -> Vec<Suggestion> {
    use api::Action;
    let Around { rows, worktrees, repo_id, isolates_in, bots, bot_projects, any_project, sends } = *around;
    // One on its way from a Mac to another is on both: it's one bot, and the answering Mac weighed its
    // own.
    let own = |b: &&BotRow| split_remote(&b.key).is_some_and(|(d, _)| d == short);
    let mut seen = std::collections::HashSet::new();
    let bots: Vec<&BotRow> = bots.iter().filter(own).chain(bots.iter().filter(|b| !own(b))).filter(|b| seen.insert(b.id.as_str())).collect();
    let prob = |a: Action| route.actions.iter().find(|(x, _)| *x == a).map_or(0.0, |x| x.1);
    let pp = |p: Option<&api::Pick>| p.map_or(0.0, |p| p.p);
    let mut out: Vec<Suggestion> = Vec::new();
    let mut add = |s: Option<Suggestion>| {
        if let Some(s) = s {
            if out.len() < SUGGESTIONS && !out.iter().any(|o| o.key == s.key) {
                out.push(s);
            }
        }
    };
    // The answering Mac's worktrees, for where new work goes in a repo; ids as it has them.
    // The latest active first, as a Mac's worktrees are.
    let mut theirs: Vec<Worktree> = worktrees.iter().filter(|(k, _)| split_remote(k).is_some_and(|(d, _)| d == short)).map(|(_, w)| w.clone()).collect();
    theirs.sort_by(|a, b| b.last_activity.cmp(&a.last_activity).then_with(|| a.id.cmp(&b.id)));
    let of_repo = |id: &str| theirs.iter().filter(|w| !w.chat && repo_id(w) == id).collect::<Vec<_>>();
    let weighed_in = |l: &api::Pick| theirs.iter().find(|w| here(short, &w.id) == here(short, &l.id));
    // Each repo by all its worktrees. A Mac that doesn't say has its worktrees' picks summed here.
    let mut repos = route.repos.clone();
    if repos.is_empty() {
        for (l, w) in route.lanes.iter().filter_map(|l| Some((l, weighed_in(l).filter(|w| !w.chat)?))) {
            let id = repo_id(w);
            match repos.iter_mut().find(|r| r.id == id) {
                Some(r) => r.p += l.p,
                None => repos.push(api::Pick { id, p: l.p }),
            }
        }
        repos.sort_by(|a, b| b.p.total_cmp(&a.p));
    }
    let top = repos.first().filter(|_| any_project).and_then(|r| r.id.split_once('/')).map(|(project, _)| project);
    let WeighedBots { bots: weighed, standalone, covered } = weigh_bots(route, short, &bots, bot_projects, top);
    let row_of = |b: &BotRow| b.session.as_ref().and_then(|k| rows.get(k));
    let to_bot = |b: &BotRow, p: f64| bot_row(b, row_of(b), p);
    let bot = |i: usize, least: f64| weighed.get(i).filter(|(_, p)| *p >= least).map(|(b, p)| to_bot(b, *p));
    let to_session = |pick: Option<&api::Pick>, p: f64, find: bool| -> Option<Suggestion> {
        let row = rows.get(&here(short, &pick?.id))?;
        // A bot whose session waits at a prompt takes it once that's answered: what's handed to it
        // waits with its Mac, and answers nothing.
        if let Some(b) = bots.iter().find(|b| !find && row.at_a_prompt && b.session.as_ref() == Some(&row.key)) {
            return Some(to_bot(b, p));
        }
        Some(session_row(row, find || !takes_words(row, sends), p))
    };
    let (r1, r2, l1) = (repos.first(), repos.get(1), route.lanes.first());
    // Work of its own is asked of the likeliest repo alone.
    let own_worktree = |r: Option<&api::Pick>| r.is_some() && r == r1 && route.own_worktree >= OWN_WORKTREE;
    let start_at = |w: &Worktree, new_worktree: bool, p: f64| {
        // A new worktree is made from the repo's main checkout, so two of its worktrees make the
        // same row.
        let key = if new_worktree { format!("start:new:{}:{}", w.device, repo_id(w)) } else { format!("start:{}:{}", w.device, w.id) };
        Suggestion { kind: SuggestKind::Start, key, p, sureness: sureness(p), session: None, worktree: Some(w.clone()), new_worktree, bot: None, bot_why: String::new(), runs_on: String::new() }
    };
    let start_in_repo = |r: Option<&api::Pick>, p: f64| -> Option<Suggestion> {
        // Its own worktrees alone: another of its Mac's repos can go by the same names here.
        let all: Vec<Worktree> = of_repo(&r?.id).into_iter().cloned().collect();
        let of: Vec<&Worktree> = all.iter().collect();
        let new_worktree = made_from(&of).is_some() && (own_worktree(r) || new_work_in(of.first()?, &all).is_none());
        Some(start_at(start_worktree_in(&of, &all, new_worktree, isolates_in)?, new_worktree, p))
    };
    let joined = l1.filter(|l| !own_worktree(r1) && l.p >= JOIN_AT).and_then(weighed_in).filter(|w| w.joins_work);
    let start_work = |action_p: f64| match joined {
        Some(w) => Some(start_at(w, false, action_p * pp(l1))),
        None => start_in_repo(r1, action_p * pp(r1)),
    };
    // New work that needs none of the repos goes to a chat of its own, in no project, when the Mac
    // thinks so more than it thinks of any one repo.
    let chats = theirs.iter().find(|w| w.chat);
    let start_chat = |action_p: f64| -> Option<Suggestion> {
        let w = chats.filter(|_| route.no_repo > 0.0)?;
        let p = action_p * route.no_repo;
        Some(Suggestion { kind: SuggestKind::Start, key: format!("start:chat:{}", w.device), p, sureness: sureness(p), session: None, worktree: Some(w.clone()), new_worktree: false, bot: None, bot_why: String::new(), runs_on: String::new() })
    };
    // A bot's session is the bot's, unless you look for it.
    let mut picks = route.sessions.iter().filter(|s| route.action == Action::Find || !(is_bot(&s.id) || covered.contains(here(short, &s.id).as_str())));
    let (s1, s2) = (picks.next(), picks.next());
    let in_chat = chats.is_some() && route.no_repo > pp(r1);
    let start_new = |action_p: f64| if in_chat { start_chat(action_p) } else { start_work(action_p) };
    if route.action == Action::Find && route.no_session > pp(s1) {
        return out;
    }
    match route.action {
        Action::Send | Action::Find => {
            let find = route.action == Action::Find;
            let p = prob(route.action);
            let first = to_session(s1, p * pp(s1), find);
            let bot_first = weighed.first().is_some_and(|(_, b)| first.as_ref().is_none_or(|s| *b >= s.p));
            if bot_first {
                add(bot(0, 0.0));
            }
            add(first);
            if !bot_first {
                add(bot(0, RUNNER_UP));
            }
            if pp(s2) >= RUNNER_UP {
                add(to_session(s2, p * pp(s2), find));
            }
            // For a search, that it's for none of them doesn't make it new work.
            let start_p = standalone * if find { prob(Action::Start) } else { prob(Action::Start).max(route.no_session) };
            if start_p >= RUNNER_UP {
                add(start_new(start_p));
            }
        }
        Action::Start => {
            let p = prob(Action::Start) * standalone;
            let own = start_new(p);
            let bot_first = weighed.first().is_some_and(|(_, b)| own.as_ref().is_none_or(|o| *b > o.p));
            if bot_first {
                add(bot(0, 0.0));
            }
            if !bot_first || p >= RUNNER_UP {
                add(own);
            }
            if !bot_first {
                add(bot(0, RUNNER_UP));
            }
            add(bot(1, RUNNER_UP));
            // The session that may already be doing it comes next: sending there may be what's meant.
            // A bot's helper is on it for its bot, which is told instead.
            if let Some(d) = &route.duplicate {
                let p = prob(Action::Send) * d.p;
                let parent = rows.get(&here(short, &d.id)).and_then(|r| bot_helped(r, &bots, rows));
                add(parent.map(|b| to_bot(b, p)).or_else(|| to_session(Some(d), p, false).filter(|s| s.session.as_ref().is_none_or(|r| !covered.contains(r.key.as_str())))));
            }
            // The repo the Mac liked best after a chat, or a chat after it, when either is likely; and
            // after the work it joins, the rest of its repo.
            if in_chat && pp(r1) >= RUNNER_UP {
                add(start_work(p));
            }
            if !in_chat && route.no_repo >= RUNNER_UP {
                add(start_chat(p));
            }
            let rest = pp(r1) - pp(l1);
            if joined.is_some() && rest >= RUNNER_UP {
                add(start_in_repo(r1, p * rest));
            }
            if pp(r2) >= RUNNER_UP {
                add(start_in_repo(r2, p * pp(r2)));
            }
            if prob(Action::Send) >= RUNNER_UP && pp(s1) >= RUNNER_UP {
                add(to_session(s1, prob(Action::Send) * pp(s1), false));
            }
        }
        // The prompt bar starts sessions. A todo is added explicitly on the Todos page.
        Action::Todo => add(start_new(standalone * prob(Action::Start).max(prob(Action::Todo)))),
    }
    // Their sessions aren't suggested apart, so what room is left is the other bots'.
    for i in 0..weighed.len() {
        add(bot(i, MORE_AT));
    }
    out
}

#[uniffi::export]
impl Core {
    /// The other sessions that own the open PRs `session` is on (`pr_owners_named`), named as
    /// their Macs have them, archived ones read from a Mac too: one nothing here names yet is left
    /// out. Every owner looked at is asked for, as `sessions` asks for what it reads: a Mac that
    /// keeps archived sessions off its feed is asked again for one read a while ago (renamed
    /// since, say), and Swift is told when it answers; one its feed lists isn't asked.
    pub fn pr_owners(&self, session: crate::SessionRow, prs: Vec<PrRow>) -> Vec<PrOwner> {
        let mut looked_at: Vec<String> = Vec::new();
        let owners = self.client.with_feeds(|feeds| {
            let archive = self.kept_archive();
            pr_owners_named(session, prs, |key| {
                looked_at.push(key.to_string());
                crate::split_remote(key).and_then(|(device, own)| crate::mac_sessions(feeds, &archive, device).into_iter().find(|s| s.key == own).map(|s| s.title.clone()))
            })
        });
        if !looked_at.is_empty() {
            self.ask_archived(&looked_at);
        }
        owners
    }

    /// How many sessions are working in Queue's projects (none for all), counting each family once.
    pub fn working_count(&self, projects: Vec<String>) -> u32 {
        self.client.with_feeds(|feeds| working_in(feeds, &projects))
    }

    /// What the quick search lists for `query` in `project` (empty for all), with the Macs' text
    /// search hits for it (`said`) and the sessions a Mac's suggestion ranked first (`ranked`);
    /// archived sessions too when `archived` asks for them.
    ///
    /// A Mac that keeps its archived sessions off its feed is asked what the words (and what its
    /// text search found) find there, and Swift is told when it answers, so this is asked again
    /// (`archive`). Without `archived`, the Done ones are listed (`SessionRow::done`) and the rest
    /// counted.
    pub fn quick(&self, project: String, query: String, said: Vec<SaidHit>, ranked: Vec<String>, archived: bool) -> QuickList {
        // Only a search needs archived sessions, to count them even if they aren't shown.
        let words = words_of(&query);
        let searching = !words.is_empty();
        let search = searching.then(|| {
            let mut said: Vec<(String, u8)> = said.iter().map(|h| (h.key.clone(), h.score)).collect();
            said.sort();
            said.dedup_by(|a, b| a.0 == b.0);
            let macs = self.client.with_feeds(|feeds| crate::archive::search_macs(feeds, &project));
            // Listed either way: a search lists the Done ones with the rest left out
            // (`SessionRow::done`), as the Mac's Sessions view reads its Done & Archived to search.
            crate::archive::Search { words: words.join(" "), said, listed: true, macs }
        });
        if let Some(search) = &search {
            self.search_archived(search.clone());
        }
        self.client.with_feeds(|feeds| {
            let kept = self.kept_archive();
            let served = search.as_ref().and_then(|s| kept.served(s));
            let scope = if searching { crate::RowScope::Every } else { crate::RowScope::Sessions };
            let rows = crate::session_rows_for(feeds, scope, &kept, search.as_ref());
            let prs = if searching { all_prs(feeds, &self.you(feeds)) } else { Vec::new() };
            let now = now_ms();
            let mut held = self.working.lock().unwrap_or_else(|e| e.into_inner());
            // A search lists none under Working: what's kept stands till the list is back.
            if !searching {
                held.listed(&rows, &project, now);
                held.queue = crate::queue::queue_order(feeds);
            }
            quick_list_served(&rows, &prs, &project, &query, &said, &ranked, archived, now, served, &held)
        })
    }

    /// Looks for the words in what was said in sessions on every connected Mac, at once.
    pub fn search_said(&self, query: String) -> SaidFound {
        let words = words_of(&query);
        let targets: Vec<String> = self.client.devices().into_iter().filter(|d| d.online).map(|d| d.short).collect();
        let handles: Vec<_> = targets
            .into_iter()
            .map(|short| {
                let client = self.client.clone();
                let words = words.clone();
                std::thread::spawn(move || client.search(&short, &words).map(|f| (short, f)))
            })
            .collect();
        let mut out = SaidFound { hits: Vec::new(), building: false };
        for h in handles {
            if let Ok(Ok((short, found))) = h.join() {
                out.building |= found.building;
                out.hits.extend(found.hits.into_iter().map(|h| SaidHit { key: remote_key(&short, &h.key), snippet: h.snippet, you: h.you, at: h.at, score: h.score }));
            }
        }
        out
    }

    /// Whether the session `key` takes what's typed now, as it did when it was offered: it can have come
    /// to ask you something since, moved on or been taken by another app. None once it's gone.
    pub fn sends_to(&self, key: String) -> Option<bool> {
        let row = self.sessions(vec![key]).pop()?;
        Some(self.client.with_feeds(|feeds| takes_words(&row, &|r| acts_on(feeds, &r.device))))
    }

    /// The bots and sessions what's typed can be sent to, `project`'s first (empty for all), with
    /// `query` those it finds.
    pub fn send_targets(&self, project: String, query: String) -> Vec<Suggestion> {
        self.client.with_feeds(|feeds| {
            // A bot's session can be in a worktree the list leaves out, or archived since it moved.
            let rows = crate::session_rows(feeds, true);
            let mut bots = crate::bots::bot_rows(feeds, &rows);
            bots.retain(|b| acts_on(feeds, &b.device));
            send_to(&rows, &bots, &project, &query, &|r| acts_on(feeds, &r.device))
        })
    }

    /// The bots a prompt is offered to at once (`offered`), in `project` (empty for all).
    pub fn offered_bots(&self, project: String) -> Vec<Suggestion> {
        self.client.with_feeds(|feeds| {
            if !feeds.iter().any(|(_, r)| r.bots.iter().any(|b| b.wrote.is_some())) {
                return Vec::new();
            }
            let rows = crate::session_rows(feeds, true);
            let mut bots = crate::bots::bot_rows(feeds, &rows);
            bots.retain(|b| acts_on(feeds, &b.device));
            offered(feeds, &rows, &bots, &project, now_ms())
        })
    }

    /// Asks `device` where `text` goes (Jev, through that Mac), in `project` (empty for all).
    /// `isolates_in` has the worktrees a session at the place picked moves out of, as `start_worktree`
    /// takes them.
    pub fn route(&self, device: String, project: String, text: String, isolates_in: Vec<String>) -> Result<RouteAnswer, CoreError> {
        let short = device.get(..10).unwrap_or(&device).to_string();
        // By the Mac's own name for the project.
        let theirs = if project.is_empty() { String::new() } else { self.client.with_feeds(|feeds| crate::project_names(feeds, &short, &project)).remove(0) };
        let route = self.client.route(&device, &theirs, &text)?;
        Ok(self.client.with_feeds(|feeds| {
            let mut rows: HashMap<String, SessionRow> = all_rows(feeds).into_iter().map(|r| (r.key.clone(), r)).collect();
            let shorts: HashMap<&str, &str> = feeds.iter().map(|(d, _)| (d.key.as_str(), d.short.as_str())).collect();
            let worktrees: HashMap<String, Worktree> = all_worktrees(feeds).into_iter().filter_map(|w| Some((remote_key(shorts.get(w.device.as_str())?, &w.id), w))).collect();
            let acts = |mac: &str| acts_on(feeds, mac);
            let mut bots = Vec::new();
            if feeds.iter().any(|(_, r)| !r.bots.is_empty()) {
                // A bot's session can be in a worktree the list leaves out, or archived since it moved.
                let every = crate::session_rows(feeds, true);
                bots = crate::bots::bot_rows(feeds, &every);
                // The ones that can be written to from here, on a Mac that's here and takes remote control.
                bots.retain(|b| acts(&b.device));
                rows.extend(every.into_iter().filter(|r| r.bot.is_some() || bots.iter().any(|b| b.session.as_ref() == Some(&r.key))).map(|r| (r.key.clone(), r)));
            }
            let repos: HashMap<String, String> = feeds.iter().flat_map(|(d, r)| r.lanes.iter().map(move |l| (remote_key(&d.short, &l.id), format!("{}/{}", l.project, l.repo)))).collect();
            let repo_id = |w: &Worktree| shorts.get(w.device.as_str()).and_then(|s| repos.get(&remote_key(s, &w.id))).cloned().unwrap_or_default();
            RouteAnswer {
                suggestions: suggestions(&route, &short, &Around { rows: &rows, worktrees: &worktrees, repo_id: &repo_id, isolates_in: &isolates_in, bots: &bots, bot_projects: &|b| crate::bot_projects(feeds, &short, b), any_project: project.is_empty(), sends: &|r| acts(&r.device) }),
                ranked: route.sessions.iter().map(|s| here(&short, &s.id)).collect(),
                duplicate: route.duplicate.as_ref().and_then(|d| rows.get(&here(&short, &d.id)).cloned()),
                model: route.model.clone(),
                ms: route.ms,
            }
        }))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;

    pub(crate) fn row(key: &str, title: &str, status: Status, at: i64) -> SessionRow {
        SessionRow {
            key: key.into(),
            device: "d".into(),
            device_name: "Mac".into(),
            device_online: true,
            title: title.into(),
            headline: String::new(),
            detail: None,
            list_detail: None,
            status,
            stalled: false,
            harness: "Claude Code".into(),
            account: "claude".into(),
            project: "App".into(),
            repo: "app".into(),
            worktree: "app".into(),
            place: "app".into(),
            place_across: "App".into(),
            worktree_id: "/src/app".into(),
            pinned: None,
            branch: Some("main".into()),
            last_prompt_at: at,
            last_activity: at,
            status_since: Some(at),
            since: at,
            at_work: false,
            waits_on_helpers: false,
            hosted: false,
            section: crate::section(status, None, false),
            snoozed_until: None,
            snoozed_for_room: false,
            snoozed: false,
            snoozed_wake: None,
            started_at: Some(at),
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
            fork: crate::SessionFork::InBackground,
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
            aside: false,
            reading: false,
            finished: None,
            waits_finished: false,
            listening: false,
            at_a_prompt: false,
            schedule_asks: false,
            mark: crate::Mark::Quiet,
            suggested_snooze: None,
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
        }
    }

    fn keys(l: &QuickList) -> Vec<(QuickGroup, Vec<String>)> {
        l.sections
            .iter()
            .map(|s| {
                (
                    s.group,
                    s.rows
                        .iter()
                        .map(|r| match r {
                            QuickRow::Session { row, .. } => row.key.clone(),
                            QuickRow::Pr { pr } => pr.key.clone(),
                            QuickRow::Todo { todo } => todo.key.clone(),
                        })
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn needs_first_lists_all_sessions_even_when_something_waits() {
        let hour = 3600 * 1000;
        let rows = vec![
            row("needs", "a", Status::Needs, NOW - hour),
            row("turn", "b", Status::Unread, NOW - 2 * hour),
            row("working", "c", Status::Working, NOW - 3 * hour),
            row("idle", "d", Status::Idle, NOW - 4 * hour),
            row("old", "e", Status::Idle, NOW - 30 * hour),
        ];
        let l = quick_list(&rows, &[], "", "", &[], &[], false, NOW);
        // What's working stays with the other sessions while something waits.
        assert_eq!(keys(&l), [(QuickGroup::NeedsYou, vec!["needs".to_string()]), (QuickGroup::YourTurn, vec!["turn".into()]), (QuickGroup::Recent, vec!["working".into(), "idle".into(), "old".into()])]);
        assert!(!l.nothing_waits);
        // With nothing waiting, what's working shows.
        let l = quick_list(&rows[2..], &[], "", "", &[], &[], false, NOW);
        assert_eq!(keys(&l)[0], (QuickGroup::Working, vec!["working".to_string()]));
        assert!(l.nothing_waits);
        assert_eq!(l.working, 1);
    }

    /// Each the longest wait first, a finished turn that's only yours to read after the rest of
    /// Your turn, so a turn that just ended joins the end: as the queue goes through them.
    #[test]
    fn what_waits_on_you_is_listed_as_the_queue_goes_through_it() {
        let hour = 3600 * 1000;
        let rows = vec![
            row("just-ended", "a", Status::Unread, NOW - hour),
            SessionRow { waits_finished: true, ..row("finished", "b", Status::Unread, NOW - 9 * hour) },
            row("ended", "c", Status::Unread, NOW - 5 * hour),
            row("asks", "d", Status::Needs, NOW - 2 * hour),
            row("asked", "e", Status::Needs, NOW - 3 * hour),
        ];
        let listed = keys(&quick_list(&rows, &[], "", "", &[], &[], false, NOW));
        assert_eq!(listed, [(QuickGroup::NeedsYou, vec!["asked".to_string(), "asks".into()]), (QuickGroup::YourTurn, vec!["ended".into(), "just-ended".into(), "finished".into()])]);
        let places: Vec<_> = rows
            .iter()
            .map(|r| crate::queue::QueuePlace {
                first: false,
                key: r.key.clone(),
                waits: if r.status == Status::Needs { crate::queue::Waits::Needs } else { crate::queue::Waits::Unread },
                since: crate::status_at(r),
                raised: None,
                finished: r.waits_finished,
            })
            .collect();
        assert_eq!(listed.into_iter().flat_map(|(_, keys)| keys).collect::<Vec<_>>(), crate::queue::left_after(places.clone(), String::new(), HashMap::new(), None, None, Default::default(), vec![]));
        // The latest first where the Mac's queue goes that way, and still as the queue goes.
        let mut held = Working::default();
        held.queue.newest_first = true;
        let listed = keys(&quick_list_served(&rows, &[], "", "", &[], &[], false, NOW, None, &held));
        assert_eq!(listed, [(QuickGroup::NeedsYou, vec!["asks".to_string(), "asked".into()]), (QuickGroup::YourTurn, vec!["just-ended".into(), "ended".into(), "finished".into()])]);
        let order = crate::queue::QueueOrder { newest_first: true, ..Default::default() };
        assert_eq!(listed.into_iter().flat_map(|(_, keys)| keys).collect::<Vec<_>>(), crate::queue::left_after(places, String::new(), HashMap::new(), None, None, order, vec![]));
    }

    #[test]
    fn a_family_goes_by_its_latest_question_the_latest_first_and_what_works_stays_the_longest_first() {
        let hour = 3600 * 1000;
        let asks = |key: &str, hours: i64| SessionRow { helper_of: Some("boss".into()), unattended: true, ..row(key, key, Status::Needs, NOW - hours * hour) };
        let rows = vec![row("boss", "boss", Status::Idle, NOW - 9 * hour), asks("first", 5), asks("last", 1), row("asked", "asked", Status::Needs, NOW - 3 * hour)];
        let by = |rows: &[SessionRow], newest_first: bool| {
            let mut held = Working::default();
            held.queue.newest_first = newest_first;
            keys(&quick_list_served(rows, &[], "", "", &[], &[], false, NOW, None, &held))
        };
        assert_eq!(by(&rows, false), [(QuickGroup::NeedsYou, vec!["boss".to_string(), "asked".into()])]);
        assert_eq!(by(&rows, true), [(QuickGroup::NeedsYou, vec!["boss".to_string(), "asked".into()])]);
        let working = [row("long", "long", Status::Working, NOW - 3 * hour), row("short", "short", Status::Working, NOW - hour)];
        assert_eq!(by(&working, true), [(QuickGroup::Working, vec!["long".to_string(), "short".into()])]);
    }

    #[test]
    fn whats_moved_to_the_top_is_listed_apart_in_the_order_the_queue_takes_it() {
        let hour = 3600 * 1000;
        let up = |mut r: SessionRow, at: i64, agent: bool| {
            r.raised = Some(crate::Raised::moved(at, agent));
            r
        };
        let rows = vec![
            row("needs", "a", Status::Needs, NOW - hour),
            up(row("agents", "b", Status::Needs, NOW - 5 * hour), 900, true),
            up(row("turn", "c", Status::Unread, NOW - 2 * hour), 500, false),
            row("other", "d", Status::Unread, NOW - 3 * hour),
            // Still running: it's first once its turn ends, and till then it's working.
            up(row("running", "e", Status::Working, NOW - hour), 950, false),
        ];
        let l = quick_list(&rows, &[], "", "", &[], &[], false, NOW);
        // Yours before an agent's, whatever each waits as.
        assert_eq!(
            keys(&l)[..3],
            [(QuickGroup::Top, vec!["turn".to_string(), "agents".into()]), (QuickGroup::NeedsYou, vec!["needs".into()]), (QuickGroup::YourTurn, vec!["other".into()])]
        );
        assert_eq!(l.sections[0].count, 2);
        // With nothing else waiting, the one still running is under Working, not Ahead of the rest.
        let l = quick_list(&rows[4..], &[], "", "", &[], &[], false, NOW);
        assert_eq!(keys(&l)[0], (QuickGroup::Working, vec!["running".to_string()]));
        // One that paged you mid-turn is there, and urgent ones, which are equal, go by their wait the
        // way the queue does.
        let urgent = |mut r: SessionRow| {
            r.raised = Some(crate::Raised::moved(1, true).as_a(crate::RaisedAs::Urgent));
            r
        };
        let mut paged = SessionRow { paged_midturn: true, section: InboxSection::NeedsYou, ..row("paged", "p", Status::Working, NOW - hour) };
        paged.raised = Some(crate::Raised::moved(2, true).as_a(crate::RaisedAs::Paged));
        let rows = vec![urgent(row("late", "a", Status::Needs, NOW - hour)), urgent(row("early", "b", Status::Needs, NOW - 2 * hour)), paged];
        let top = |newest_first: bool| {
            let mut held = Working::default();
            held.queue.newest_first = newest_first;
            keys(&quick_list_served(&rows, &[], "", "", &[], &[], false, NOW, None, &held)).remove(0)
        };
        assert_eq!(top(false), (QuickGroup::Top, vec!["paged".to_string(), "early".into(), "late".into()]));
        assert_eq!(top(true), (QuickGroup::Top, vec!["paged".to_string(), "late".into(), "early".into()]));
        // Of two kinds, by the order your Mac's queue has them in.
        let rows = vec![urgent(row("needs", "a", Status::Needs, NOW - hour)), urgent(row("turn", "b", Status::Unread, NOW - hour))];
        let by = |kinds: Vec<Waits>| {
            let mut held = Working::default();
            held.queue.kinds = kinds;
            keys(&quick_list_served(&rows, &[], "", "", &[], &[], false, NOW, None, &held)).remove(0).1
        };
        assert_eq!((by(vec![Waits::Needs, Waits::Unread]), by(vec![Waits::Unread, Waits::Needs])), (vec!["needs".to_string(), "turn".into()], vec!["turn".to_string(), "needs".into()]));
        // A family goes where the first of it does: its own turn, though its helper needs you.
        let helper = SessionRow { helper_of: Some("early".into()), helps_an_agent: true, ..urgent(row("helper", "h", Status::Needs, NOW)) };
        let rows = vec![urgent(row("late", "a", Status::Unread, NOW - hour)), urgent(row("early", "b", Status::Unread, NOW - 2 * hour)), helper];
        let mut held = Working::default();
        held.queue.kinds = vec![Waits::Unread, Waits::Needs];
        assert_eq!(keys(&quick_list_served(&rows, &[], "", "", &[], &[], false, NOW, None, &held)).remove(0).1, ["early", "late"]);
    }

    /// A search finds a bot's session by the bot's name, and an orchestrator's by the project it
    /// keeps watch over, each among the rest as closely as it matches, as the Mac's quick panel does.
    #[test]
    fn a_search_finds_a_bot_by_its_name_among_the_rest() {
        let bot = |mut r: SessionRow, n: u32, current: bool| {
            r.bot = Some(crate::BotOf::from(&codealong_peer::model::SessionBot { id: "b1".into(), slug: "security".into(), name: "Security sweep".into(), emoji: None, n, current, paused: false, asks_first: false, ..Default::default() }));
            r
        };
        let now = bot(row("now", "Nightly look", Status::Idle, NOW - 3_600_000), 4, true);
        let before = bot(row("before", "Nightly look", Status::Idle, NOW - 7_200_000), 3, false);
        let titled = row("titled", "Security review of the parser", Status::Idle, NOW - 60_000);
        let mut watching = row("watching", "Looks", Status::Idle, NOW - 60_000);
        watching.orchestrator = Some(crate::OrchestratorOf { project: Some("Northwind".into()), words: String::new(), header: String::new() });
        let rows = [titled, before, now, watching];
        let l = quick_list(&rows, &[], "", "security", &[], &[], false, NOW);
        assert_eq!(keys(&l), [(QuickGroup::Sessions, vec!["titled".to_string(), "now".into(), "before".into()])]);
        assert_eq!(l.sections[0].count, 3);
        // Jev's pick leads, a bot's or not.
        assert_eq!(keys(&quick_list(&rows, &[], "", "security", &[], &["now".into()], false, NOW)), [(QuickGroup::Sessions, vec!["now".to_string(), "titled".into(), "before".into()])]);
        let mut many = rows.to_vec();
        many.extend((0..FOUND_SESSIONS).map(|i| row(&format!("t{i}"), "Security notes", Status::Idle, 5)));
        let found = |ranked: &[String]| keys(&quick_list(&many, &[], "", "security", &[], ranked, false, NOW)).remove(0).1;
        assert!(!found(&[]).contains(&"now".to_string()));
        assert_eq!((found(&["now".into()])[0].as_str(), found(&["now".into()]).len()), ("now", FOUND_SESSIONS));
        assert_eq!(keys(&quick_list(&rows, &[], "", "bot:security", &[], &[], false, NOW)), [(QuickGroup::Sessions, vec!["now".to_string(), "before".into()])]);
        assert_eq!(keys(&quick_list(&rows, &[], "", "northwind orchestrator", &[], &[], false, NOW)), [(QuickGroup::Sessions, vec!["watching".to_string()])]);
    }

    #[test]
    fn sessions_hearing_a_meeting_lead_above_the_pinned_and_arent_listed_again() {
        let mut hearing = row("hearing", "Standup", Status::Working, 50);
        hearing.listening = true;
        // A pinned one is listed with the ones hearing while it hears, not among the pinned.
        let mut pinned_hearing = row("pinned-hearing", "Planning", Status::Needs, 60);
        (pinned_hearing.listening, pinned_hearing.pinned) = (true, Some(0));
        let mut pinned = row("pinned", "P", Status::Idle, 70);
        pinned.pinned = Some(1);
        let turn = row("turn", "T", Status::Unread, 80);
        let l = quick_list(&[hearing, pinned_hearing, pinned, turn], &[], "", "", &[], &[], false, NOW);
        assert_eq!(
            keys(&l),
            [(QuickGroup::Listening, vec!["pinned-hearing".to_string(), "hearing".into()]), (QuickGroup::Pinned, vec!["pinned".into()]), (QuickGroup::YourTurn, vec!["turn".into()])]
        );
    }

    #[test]
    fn pinned_sessions_lead_and_arent_listed_again() {
        let hour = 3600 * 1000;
        let mut needs = row("needs", "a", Status::Needs, NOW - hour);
        needs.pinned = Some(1);
        let mut idle = row("idle", "b", Status::Idle, NOW - 30 * hour);
        idle.pinned = Some(0);
        let rows = vec![needs, idle, row("turn", "c", Status::Unread, NOW - 2 * hour)];
        let l = quick_list(&rows, &[], "", "", &[], &[], false, NOW);
        assert_eq!(keys(&l), [(QuickGroup::Pinned, vec!["idle".to_string(), "needs".into()]), (QuickGroup::YourTurn, vec!["turn".into()])]);
        assert!(!l.nothing_waits);
        // A pinned one that needs you counts as waiting when it's the only one; a pinned helper
        // leads with the rest; a pinned one working counts as working.
        let mut helper = row("helper", "d", Status::Idle, NOW - hour);
        helper.unattended = true;
        helper.pinned = Some(2);
        let mut working = row("working", "e", Status::Working, NOW - hour);
        working.pinned = Some(3);
        let rows = vec![rows[0].clone(), helper, working];
        let l = quick_list(&rows, &[], "", "", &[], &[], false, NOW);
        assert_eq!(keys(&l), [(QuickGroup::Pinned, vec!["needs".to_string(), "helper".into(), "working".into()])]);
        assert!(!l.nothing_waits);
        assert_eq!(l.working, 1);
    }

    pub(crate) fn pr_row(key: &str, title: &str, waits: bool) -> PrRow {
        PrRow {
            key: key.into(),
            device: "d".into(),
            device_name: "Mac".into(),
            slug: String::new(),
            number: 3,
            title: title.into(),
            url: String::new(),
            state: "open".into(),
            open: true,
            failing: 0,
            pending: 0,
            passed: 0,
            merge: "clean".into(),
            merge_prominent: true,
            merge_words: Some("Ready to merge".into()),
            repo: "app".into(),
            branch: None,
            base: None,
            project: "App".into(),
            updated_at: NOW,
            author: None,
            mine: false,
            opened_by_its_mac: false,
            waits,
            queued: waits.then_some(Waits::Reviews),
            queued_since: NOW,
            review_first: false,
            review_requested: waits,
            requested_by: None,
            requested_at: None,
            snoozed_until: None,
            snoozed_wake: None,
            pinned: false,
            additions: 0,
            deletions: 0,
            changed_files: 0,
            sessions: Vec::new(),
            worked_on: Vec::new(),
            primary: None,
            labels: Vec::new(),
            stale: None,
            agent_review: None,
            turn: None,
            back: None,
            agent: None,
            standing: PrStanding::default(),
            mark: PrMark::default(),
            known_as: Vec::new(),
            agent_work: None,
            bot: None,
            asked: None,
        }
    }

    #[test]
    fn a_prs_standing_leads_with_what_its_merge_box_would() {
        use PrStandingKind as K;
        let base = pr_row("o/r#3", "T", false);
        let with = |f: &dyn Fn(&mut PrRow)| {
            let mut p = base.clone();
            f(&mut p);
            let s = pr_standing(&p);
            (s.kind, s.words, pr_mark(&p))
        };
        assert_eq!(with(&|_| {}), (K::Open, "Open".into(), PrMark::Open));
        assert_eq!(with(&|p| p.state = "merged".into()), (K::Merged, "Merged".into(), PrMark::Merged));
        assert_eq!(with(&|p| p.state = "closed".into()), (K::Closed, "Closed".into(), PrMark::Closed));
        // A failing check comes before anything else that's open.
        assert_eq!(with(&|p| { p.failing = 2; p.state = "approved".into() }), (K::Failing, "2 checks failing".into(), PrMark::Failing));
        assert_eq!(with(&|p| p.failing = 1).1, "1 check failing");
        let agent = PrAgent { kind: PrAgentKind::Approves, words: "Agent approves".into(), says: String::new(), approves: None };
        assert_eq!(with(&|p| { p.agent = Some(agent.clone()); p.state = "draft".into() }), (K::AgentApproves, "Agent approves".into(), PrMark::Draft));
        assert_eq!(with(&|p| p.agent = Some(PrAgent { kind: PrAgentKind::Rereviewing, words: "Agent re-reviewing".into(), ..agent.clone() })).0, K::AgentReviewing);
        assert_eq!(with(&|p| p.agent = Some(PrAgent { kind: PrAgentKind::Reviewing, words: "Agent reviewing".into(), ..agent.clone() })).0, K::AgentReviewing);
        assert_eq!(with(&|p| p.state = "draft".into()), (K::Draft, "Draft".into(), PrMark::Draft));
        let turn = PrTurn { kind: "reply-needed".into(), words: "Reply needed".into(), yours: true, says: String::new(), who: String::new(), since: None };
        assert_eq!(with(&|p| { p.turn = Some(turn.clone()); p.state = "changes".into() }).0, K::Turn { turn: "reply-needed".into(), yours: true });
        assert_eq!(with(&|p| p.state = "changes".into()).1, "Changes asked for");
        assert_eq!(with(&|p| { p.merge = "conflicts".into(); p.pending = 1 }).0, K::Conflicts);
        assert_eq!(with(&|p| { p.pending = 1; p.passed = 3 }).0, K::ChecksRunning);
        assert_eq!(with(&|p| { p.state = "approved".into(); p.stale = Some("x".into()) }).1, "Stale approval");
        assert_eq!(with(&|p| p.state = "approved".into()).1, "Approved \u{b7} ready to merge");
        assert_eq!(with(&|p| { p.state = "approved".into(); p.merge = "blocked".into() }).1, "Approved");
        assert_eq!(with(&|p| p.passed = 3).0, K::ChecksPassed);
        // Your review asked of you marks it, over its checks.
        assert_eq!(with(&|p| { p.waits = true; p.failing = 1 }).2, PrMark::Waits);
    }

    #[test]
    fn a_prs_merge_rules_follow_its_state_and_merge_status() {
        // Open states, vs merged/closed.
        for state in [PrState::Open, PrState::Draft, PrState::Approved, PrState::Changes] {
            assert!(state.is_open(), "{state:?}");
            assert!(pr_merge_prominent(state, Merge::Clean), "{state:?}");
            assert!(pr_merge_prominent(state, Merge::Unstable), "{state:?}");
            assert!(!pr_merge_prominent(state, Merge::Blocked), "{state:?}");
            assert!(!pr_merge_prominent(state, Merge::Conflicts), "{state:?}");
            assert!(!pr_merge_prominent(state, Merge::Behind), "{state:?}");
            assert!(!pr_merge_prominent(state, Merge::Unknown), "{state:?}");
        }
        for state in [PrState::Merged, PrState::Closed] {
            assert!(!state.is_open(), "{state:?}");
            assert!(!pr_merge_prominent(state, Merge::Clean), "{state:?}");
            assert!(!pr_merge_prominent(state, Merge::Unstable), "{state:?}");
            assert_eq!(pr_merge_words(state, Merge::Clean, Some("main"), false), None);
            assert_eq!(pr_merge_words(state, Merge::Conflicts, Some("main"), false), None);
        }
        // Merge words for every Merge variant on an open PR.
        assert_eq!(pr_merge_words(PrState::Open, Merge::Clean, Some("main"), false).as_deref(), Some("Ready to merge"));
        assert_eq!(pr_merge_words(PrState::Open, Merge::Conflicts, Some("main"), false).as_deref(), Some("Conflicts with main"));
        assert_eq!(pr_merge_words(PrState::Open, Merge::Conflicts, None, false).as_deref(), Some("Conflicts with its base"));
        assert_eq!(pr_merge_words(PrState::Open, Merge::Behind, Some("main"), false).as_deref(), Some("Behind main"));
        assert_eq!(pr_merge_words(PrState::Open, Merge::Behind, None, false).as_deref(), Some("Behind its base"));
        assert_eq!(pr_merge_words(PrState::Open, Merge::Blocked, Some("main"), false).as_deref(), Some("Merging is blocked"));
        assert_eq!(
            pr_merge_words(PrState::Open, Merge::Unstable, Some("main"), false).as_deref(),
            Some("Ready to merge, with checks the repo doesn\u{2019}t require not passing")
        );
        assert_eq!(pr_merge_words(PrState::Open, Merge::Unknown, Some("main"), false), None);
        // Resting only on approvals of an earlier commit suppresses Ready to merge words, while
        // keeping conflicts/behind/blocked and a prominent Merge button.
        assert_eq!(pr_merge_words(PrState::Approved, Merge::Clean, Some("main"), true), None);
        assert_eq!(pr_merge_words(PrState::Approved, Merge::Unstable, Some("main"), true), None);
        assert!(pr_merge_prominent(PrState::Approved, Merge::Clean));
        assert!(pr_merge_prominent(PrState::Approved, Merge::Unstable));
        assert_eq!(pr_merge_words(PrState::Approved, Merge::Conflicts, Some("main"), true).as_deref(), Some("Conflicts with main"));
        assert_eq!(pr_merge_words(PrState::Approved, Merge::Behind, Some("main"), true).as_deref(), Some("Behind main"));
        assert_eq!(pr_merge_words(PrState::Approved, Merge::Blocked, Some("main"), true).as_deref(), Some("Merging is blocked"));
        // Through all_prs, both PR cards and worktree PRs carry the computed fields.
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Lane, Pr, StaleApproval};
        let mac = Device { key: "m".into(), short: "m".into(), name: "Mac".into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let mut stale_lane = Lane::new("/r/a", "App", "app");
        stale_lane.repo_slug = Some("o/app".into());
        stale_lane.pr = Some(Pr {
            number: 7,
            title: "Stale".into(),
            url: "https://github.com/o/app/pull/7".into(),
            state: PrState::Approved,
            merge: Merge::Clean,
            stale_approval: Some(StaleApproval { by: vec!["ana".into()], commit: "1a2b3c4d".into() }),
            checks: Default::default(),
            updated_at: 1,
            merged_at: None,
            closed_at: None,
        });
        let mut wt_lane = Lane::new("/r/b", "App", "app");
        wt_lane.repo_slug = Some("o/app".into());
        wt_lane.pr = Some(Pr {
            number: 8,
            title: "Behind".into(),
            url: "https://github.com/o/app/pull/8".into(),
            state: PrState::Open,
            merge: Merge::Behind,
            stale_approval: None,
            checks: Default::default(),
            updated_at: 2,
            merged_at: None,
            closed_at: None,
        });
        let replica = Replica {
            lanes: vec![stale_lane, wt_lane],
            prs: vec![
                card_with(serde_json::json!({"key": "o/app#7", "number": 7, "url": "https://github.com/o/app/pull/7", "state": "approved", "merge": "clean", "base": "main"})),
                card_with(serde_json::json!({"key": "o/app#9", "number": 9, "url": "https://github.com/o/app/pull/9", "state": "merged", "merge": "clean", "base": "main"})),
            ],
            ..Replica::default()
        };
        let prs = all_prs(&[(mac, &replica)], &crate::github::You::default());
        let by = |n: u64| prs.iter().find(|p| p.number == n).unwrap();
        assert_eq!((by(7).open, by(7).merge_prominent, by(7).merge_words.as_deref()), (true, true, None));
        assert_eq!((by(8).open, by(8).merge_prominent, by(8).merge_words.as_deref()), (true, false, Some("Behind its base")));
        assert_eq!((by(9).open, by(9).merge_prominent, by(9).merge_words.as_deref()), (false, false, None));
    }

    #[test]
    fn a_labels_color_is_read_from_githubs_hex() {
        use codealong_peer::model::PrLabel;
        let label = |color: &str| PrLabelRow::of(&PrLabel { name: "bug".into(), color: color.into(), description: None }).color;
        assert_eq!(label("ff8000"), Some(LabelColor { red: 1.0, green: 128.0 / 255.0, blue: 0.0 }));
        assert_eq!(label(""), None);
        assert_eq!(label("zz0000"), None);
    }

    #[test]
    fn a_pr_approved_before_its_latest_commits_says_who_approved_which() {
        use codealong_peer::model::StaleApproval;
        let one = StaleApproval { by: vec!["ana".into()], commit: "1a2b3c4d5e".into() };
        assert_eq!(stale_words(PrState::Approved, Some(&one)).as_deref(), Some("Approved before its latest commits: ana approved 1a2b3c4. GitHub still counts the approval, as the repo doesn\u{2019}t dismiss it when commits come."));
        let three = StaleApproval { by: vec!["ana".into(), "ken".into(), "sam".into()], commit: "1a2b3c4d5e".into() };
        assert!(stale_words(PrState::Approved, Some(&three)).unwrap().starts_with("Approved before its latest commits: ana, ken and sam approved earlier ones, the latest 1a2b3c4."));
        // Only an approved PR is approved stale.
        assert_eq!(stale_words(PrState::Changes, Some(&one)), None);
        assert_eq!(stale_words(PrState::Approved, None), None);
    }

    #[test]
    fn whose_move_a_pr_is_says_what_its_macs_pill_does() {
        use codealong_peer::pr::{Turn, TurnKind};
        let turn = |kind: TurnKind, also: &[&str], since: Option<i64>| turn_line(&Turn { kind, who: "ana".into(), also: also.iter().map(|s| s.to_string()).collect(), since });
        let replied = turn(TurnKind::AuthorReplied, &[], Some(9)).unwrap();
        assert_eq!((replied.kind.as_str(), replied.words.as_str(), replied.yours), ("author-replied", "Author replied", true));
        assert_eq!(replied.says, "ana wrote {ago:9} after your last review or comment: your move.");
        // Theirs to do, each reviewer it holds for named.
        let asked = turn(TurnKind::RereviewAsked, &["ken", "sam"], None).unwrap();
        assert_eq!((asked.words.as_str(), asked.yours), ("Re-review asked", false));
        assert!(asked.says.starts_with("Waiting on ana, ken and sam, who asked for changes: asked to review it again or written to. "), "{}", asked.says);
        assert!(turn(TurnKind::ReplyNeeded, &[], Some(9)).unwrap().says.starts_with("Commits came {ago:9} after ana asked for changes,"));
        assert_eq!(turn(TurnKind::ReviewerReplied, &["ken"], None).unwrap().words, "Reviewer replied");
        // Assigned after your last review: yours, as a request for it would be, naming who assigned you.
        let assigned = turn(TurnKind::Assigned, &[], Some(9)).unwrap();
        assert_eq!((assigned.kind.as_str(), assigned.words.as_str(), assigned.yours), ("assigned", "Assigned", true));
        assert!(assigned.says.starts_with("ana assigned you {ago:9} after your last review: your move."), "{}", assigned.says);
        // A kind a later Mac names leaves the PR's state to say it.
        assert_eq!(turn(TurnKind::Other, &[], None), None);
    }

    #[test]
    fn an_agent_review_says_where_its_round_stands_and_what_went_as_yours() {
        use codealong_peer::pr::{AutoReview, ReviewStage, Verdict};
        let round = |stage: ReviewStage| AutoReview { stage, head: "9f8e7d6c5b".into(), suggests: Some(Verdict::Approve), submitted: None, at: 0, approves: None, holds: false };
        let posted = agent_review_line(&round(ReviewStage::Posted));
        assert_eq!((posted.stage.as_str(), posted.says.as_str(), posted.suggests.as_deref()), ("posted", "Agent reviewed 9f8e7d6 and commented", Some("Suggests approving")));
        // Under way, it suggests nothing yet.
        assert_eq!(agent_review_line(&round(ReviewStage::Reviewing)).suggests, None);
        // One submitted as yours says so, and suggests nothing more.
        let submitted = agent_review_line(&AutoReview { submitted: Some(Verdict::RequestChanges), ..round(ReviewStage::Posted) });
        assert_eq!((submitted.stage.as_str(), submitted.says.as_str(), submitted.suggests), ("submitted", "Agent requested changes on 9f8e7d6 for you", None));
    }

    /// A card as a Mac sends it, with `extra` over its fields.
    pub(crate) fn card_with(extra: serde_json::Value) -> codealong_peer::pr::PrCard {
        let mut v = serde_json::json!({"key": "o/app#7", "repo": "o/app", "project": "App", "number": 7, "title": "T", "url": "https://github.com/o/app/pull/7", "state": "changes", "author": "ken", "head": "b"});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_pr_says_which_bot_its_with_on_whichever_mac_has_it() {
        use codealong_peer::feed::Replica;
        let you = crate::github::You::default();
        let (mini, studio) = (crate::bots::tests::device("mini", "Mac mini"), crate::bots::tests::device("studio", "Studio"));
        let with = |bot: serde_json::Value, state: &str, bots: &[&str]| Replica {
            prs: vec![card_with(serde_json::json!({ "state": state, "bot": bot, "updatedAt": if state == "merged" { 9 } else { 5 } }))],
            bots: bots.iter().map(|id| codealong_peer::bots::BotCard { id: id.to_string(), ..Default::default() }).collect(),
            ..Replica::default()
        };
        let on = |a: &Replica, b: &Replica| all_prs(&[(mini.clone(), a), (studio.clone(), b)], &you).remove(0).bot;
        let ops = serde_json::json!({ "id": "b-2", "slug": "ops", "name": "Ops", "face": { "emoji": "\u{1f6e0}\u{fe0f}", "name": "Ops" }, "handOver": "ho-1", "from": "Lead" });
        let none = with(serde_json::Value::Null, "open", &[]);
        // Its page is on the Mac that says so, not on the one the PR is asked of.
        let bot = on(&none, &with(ops.clone(), "open", &["b-2"])).unwrap();
        assert_eq!((bot.key.as_str(), bot.device.as_str(), bot.listed), ("@studio:b-2", "key-studio", true));
        assert_eq!(bot.says, "Lead handed it to Ops, so it\u{2019}s the bot that asks you about it");
        assert_eq!(bot.face.and_then(|f| f.emoji).as_deref(), Some("\u{1f6e0}\u{fe0f}"));
        let own = on(&with(serde_json::json!({ "id": "b-1", "slug": "ops", "name": " " }), "open", &[]), &with(ops.clone(), "open", &["b-2"])).unwrap();
        assert_eq!((own.key.as_str(), own.listed, own.says.as_str()), ("@mini:b-1", false, "ops or one of its helpers works on it, so it\u{2019}s the bot that asks you about it"));
        let yours = on(&with(serde_json::json!({ "id": "b-2", "name": "Ops", "handOver": "ho-1" }), "open", &[]), &none).unwrap();
        assert!(yours.says.starts_with("You handed it to Ops, so"), "{}", yours.says);
        // Merged as one Mac has it: another that has it open yet knows less, whichever comes first, so
        // it's no longer a bot's work. One it was handed to has it until it's back.
        let merged = with(serde_json::Value::Null, "merged", &[]);
        let work = with(serde_json::json!({ "id": "b-1", "name": "Lead" }), "open", &["b-1"]);
        assert!(on(&none, &work).is_some());
        assert_eq!((on(&merged, &work), on(&work, &merged)), (None, None));
        let handed = with(ops, "open", &["b-2"]);
        assert!(on(&merged, &handed).is_some() && on(&handed, &merged).is_some());
        assert_eq!(on(&none, &none), None);
    }

    #[test]
    fn where_the_agent_stands_says_what_its_macs_pill_does() {
        const HEAD: &str = "309811a5e0c4";
        const EARLIER: &str = "1a2b3c4d5e6f";
        // Its round of the commit the PR is at, as the Mac shares it, names that commit.
        let card = |approves: Option<&str>, holds: bool, round_of: Option<&str>, extra: serde_json::Value| {
            let mut v = serde_json::json!({
                "reviewRequested": true,
                "autoReview": {"stage": "posted", "head": round_of.unwrap_or(EARLIER), "at": 5, "approves": approves, "holds": holds},
                "sharedReview": {"would": true, "round": round_of.map(|h| serde_json::json!({"head": h, "state": if holds { "under-way" } else { "done" }, "at": 5}))},
            });
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            card_with(v)
        };
        let words = |p: Option<PrAgent>| p.map(|a| (a.kind, a.words, a.says, a.approves));
        // It approves the commit the PR's at: yours to sign off, though GitHub still has the
        // changes it asked for in your name before.
        assert_eq!(
            words(agent_pill(&card(Some(HEAD), false, Some(HEAD), serde_json::json!({})))),
            Some((PrAgentKind::Approves, "Agent approves".into(), "Codealong\u{2019}s agent approves 309811a: it waits on your sign-off".into(), Some("309811a".into())))
        );
        // Its author pushed since: it reviews the new commits, under way or not begun.
        for round_of in [Some(HEAD), None] {
            assert_eq!(
                words(agent_pill(&card(Some(EARLIER), true, round_of, serde_json::json!({})))),
                Some((PrAgentKind::Rereviewing, "Agent re-reviewing".into(), "Codealong\u{2019}s agent approved 1a2b3c4 and reviews the commits since: it waits on your sign-off once the agent approves them".into(), Some("1a2b3c4".into()))),
                "{round_of:?}"
            );
        }
        // Reviewing it, with nothing approved, or with the approval of its commit still to go as
        // yours.
        let reviewing = Some((PrAgentKind::Reviewing, "Agent reviewing".into(), "Codealong\u{2019}s agent is reviewing it: it waits on your review once that\u{2019}s done".into(), None));
        assert_eq!(words(agent_pill(&card(None, true, Some(HEAD), serde_json::json!({})))), reviewing);
        assert_eq!(words(agent_pill(&card(Some(HEAD), true, Some(HEAD), serde_json::json!({})))), reviewing);
        // An approval of an earlier commit whose hold ran out says nothing: it's yours to review.
        assert_eq!(agent_pill(&card(Some(EARLIER), false, None, serde_json::json!({}))), None);
        assert_eq!(agent_pill(&card(Some(EARLIER), false, Some(HEAD), serde_json::json!({}))), None);
        // Nor does one no longer asked of you, or a PR that's done.
        assert_eq!(agent_pill(&card(Some(HEAD), false, Some(HEAD), serde_json::json!({"reviewRequested": false}))), None);
        for state in ["merged", "closed"] {
            assert_eq!(agent_pill(&card(Some(HEAD), false, Some(HEAD), serde_json::json!({"state": state}))), None, "{state}");
            assert_eq!(agent_pill(&card(None, true, Some(HEAD), serde_json::json!({"state": state}))), None, "{state}");
        }
        // A draft asked of you is reviewed too, as the Mac's pill has it ahead of Draft.
        assert_eq!(agent_pill(&card(Some(HEAD), false, Some(HEAD), serde_json::json!({"state": "draft"}))).map(|a| a.words), Some("Agent approves".into()));
        // A Mac from before sends neither, and its card reads as it did.
        let before = card_with(serde_json::json!({"reviewRequested": true, "autoReview": {"stage": "posted", "head": HEAD, "at": 5, "suggests": "approve"}, "sharedReview": {"would": true, "round": {"head": HEAD, "state": "done", "at": 5}}}));
        assert_eq!(agent_pill(&before), None);
        assert_eq!(agent_pill(&card_with(serde_json::json!({"reviewRequested": true}))), None);
    }

    #[test]
    fn a_round_of_an_earlier_commit_is_told_from_one_of_the_prs() {
        let behind = |shared: serde_json::Value| {
            agent_round(&card_with(serde_json::json!({"autoReview": {"stage": "posted", "head": "1a2b3c4", "at": 5, "suggests": "approve"}, "sharedReview": shared}))).unwrap().behind
        };
        // Its Mac's round of the PR's commit is this one, or another, under way or not.
        assert!(!behind(serde_json::json!({"round": {"head": "1a2b3c4", "state": "done", "at": 5}, "lastDone": 5})));
        assert!(behind(serde_json::json!({"round": {"head": "309811a", "state": "under-way", "at": 9}, "lastDone": 5})));
        // None of the PR's commit yet: this is the last that Mac finished, whether or not it still
        // holds the PR for the next.
        assert!(behind(serde_json::json!({"lastDone": 5})));
        // Another machine's round, of the PR's commit, with one of this Mac's before it or none.
        assert!(!behind(serde_json::json!({"lastDone": 3})));
        assert!(!behind(serde_json::json!({"would": true})));
        assert!(!behind(serde_json::Value::Null));
    }

    #[test]
    fn where_the_agent_stands_is_your_accounts_and_goes_with_the_pr() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str, remote_control: bool| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control, app: String::new(), loading: false, linked_back: true };
        let listed = |number: u64, extra: serde_json::Value| {
            let mut v = serde_json::json!({
                "key": format!("o/app#{number}"), "number": number, "url": format!("https://github.com/o/app/pull/{number}"),
                "reviewRequested": true, "waits": true,
                "turn": {"kind": "authorReplied", "who": "ken", "since": 9},
                "sharedReview": {"would": true, "round": {"head": "309811a5e0c4", "state": "done", "at": 5}},
            });
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            card_with(v)
        };
        // The Mac that reviewed it, whose first round asked for changes in your name.
        let approving = |number: u64, extra: serde_json::Value| {
            let mut v = serde_json::json!({"autoReview": {"stage": "posted", "head": "309811a5e0c4", "at": 5, "submitted": "request-changes", "approves": "309811a5e0c4"}});
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            listed(number, v)
        };
        // The studio, asked first, is signed in as you but leaves each review to the laptop, which
        // sends it; the mini is signed in as the bot its agents open PRs as.
        let studio = Replica {
            prs: vec![
                listed(7, serde_json::json!({})),
                listed(8, serde_json::json!({"state": "draft"})),
                listed(9, serde_json::json!({"state": "merged"})),
                // Seen pushed to since, or reviewed by you, where the laptop hasn't caught up.
                listed(11, serde_json::json!({"updatedAt": 20})),
                listed(12, serde_json::json!({"reviewRequested": false, "waits": false})),
            ],
            ..Replica::default()
        };
        let mini = Replica { prs: vec![approving(3, serde_json::json!({})), approving(10, serde_json::json!({"reviewRequested": false, "waits": false, "autoReview": {"stage": "posted", "head": "309811a5e0c4", "at": 5}}))], ..Replica::default() };
        let laptop = Replica {
            prs: vec![
                approving(5, serde_json::json!({})),
                approving(7, serde_json::json!({"updatedAt": 10})),
                approving(8, serde_json::json!({"state": "draft"})),
                approving(9, serde_json::json!({})),
                approving(10, serde_json::json!({})),
                approving(11, serde_json::json!({"updatedAt": 10})),
                approving(12, serde_json::json!({})),
            ],
            ..Replica::default()
        };
        let feeds = vec![(mac("studio", true), &studio), (mac("mini", true), &mini), (mac("laptop", false), &laptop)];
        let signed_in: HashMap<String, String> = [("studio".to_string(), "ann".to_string()), ("mini".into(), "ann-bot".into()), ("laptop".into(), "ann".into())].into();
        let you = crate::github::You::of(&feeds, &signed_in, &["ann".to_string()]);
        let prs = all_prs(&feeds, &you);
        let pr = |n: u64| prs.iter().find(|p| p.number == n).unwrap();
        let agent = |n: u64| pr(n).agent.as_ref().map(|a| a.words.clone());
        // Whose move it is stays for what it says, and the pill goes ahead of it.
        assert_eq!(agent(5).as_deref(), Some("Agent approves"));
        assert_eq!(pr(5).turn.as_ref().map(|t| t.words.as_str()), Some("Author replied"));
        // Asked of the studio, which sent no review: the laptop's says where the agent stands, a
        // draft's too, with the line over the review box.
        assert_eq!((pr(7).device.as_str(), agent(7).as_deref()), ("studio", Some("Agent approves")));
        assert_eq!(pr(7).agent_review.as_ref().map(|r| r.says.as_str()), Some("Agent requested changes on 309811a for you"));
        assert_eq!(agent(8).as_deref(), Some("Agent approves"));
        // Merged, pushed to or reviewed as the studio has it: a Mac behind it doesn't bring the
        // pill back.
        assert_eq!((agent(9), agent(11), agent(12)), (None, None, None));
        // The bot's Mac has no say, ahead or alone.
        assert_eq!((agent(10).as_deref(), agent(3)), (Some("Agent approves"), None));
    }

    #[test]
    fn a_pr_two_macs_list_is_asked_of_one_that_takes_remote_control_in_the_project_they_line_up() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str, remote_control: bool| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control, app: String::new(), loading: false, linked_back: true };
        let card = |project: &str| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": "O/App#5", "repo": "O/App", "project": project, "number": 5, "title": "T", "url": "u", "state": "open", "author": null, "head": "b"})).unwrap();
        // The first Mac lists its worktree of the repo in its project "Apps"; the second calls
        // its own project "app".
        let mut lane = codealong_peer::model::Lane::new("l1", "Apps", "App");
        lane.repo_slug = Some("O/App".into());
        let first = Replica { lanes: vec![lane], prs: vec![card("Apps")], ..Replica::default() };
        let second = Replica { prs: vec![card("app")], ..Replica::default() };
        let feeds = vec![(mac("watching", false), &first), (mac("driving", true), &second)];
        let prs = all_prs(&feeds, &crate::github::You::default());
        assert_eq!(prs.len(), 1);
        assert_eq!((prs[0].device.as_str(), prs[0].project.as_str()), ("driving", "Apps"));
    }

    #[test]
    fn a_pr_is_in_queue_where_a_mac_that_lists_it_has_its_kind_there() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::{DeviceInfo, QueueSettings, Replica};
        let mac = |key: &str| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let says = |order: Option<&[&str]>, extra: serde_json::Value| Replica {
            device: DeviceInfo { queue: order.map(|o| QueueSettings { order: o.iter().map(|k| k.to_string()).collect(), ..Default::default() }), ..Default::default() },
            prs: vec![card_with(extra)],
            ..Replica::default()
        };
        let queued = |macs: &[Replica]| {
            let feeds: Vec<_> = macs.iter().enumerate().map(|(i, r)| (mac(&format!("mac{i}")), r)).collect();
            all_prs(&feeds, &crate::github::You::default())[0].queued
        };
        let (review, merge, neither) = (serde_json::json!({"waits": true, "reviewRequested": true}), serde_json::json!({"mine": true, "waitsToMerge": true}), serde_json::json!({}));
        let all: Option<&[&str]> = Some(&["needs", "reviews", "unread", "merges"]);
        let none: Option<&[&str]> = Some(&["needs", "unread"]);
        assert_eq!(queued(&[says(all, review.clone())]), Some(Waits::Reviews));
        assert_eq!(queued(&[says(all, merge.clone())]), Some(Waits::Merges));
        assert_eq!((queued(&[says(none, review.clone())]), queued(&[says(none, merge.clone())]), queued(&[says(all, neither.clone())])), (None, None, None));
        // One from before it said has the reviews it tells of.
        assert_eq!(queued(&[says(None, review.clone())]), Some(Waits::Reviews));
        // Left out of one Mac's queue, it's in where the other's has it, and where the first is too
        // old to say; not where the first says it doesn't wait.
        assert_eq!(queued(&[says(none, merge.clone()), says(all, merge.clone())]), Some(Waits::Merges));
        assert_eq!(queued(&[says(None, neither.clone()), says(all, merge.clone())]), Some(Waits::Merges));
        assert_eq!(queued(&[says(all, serde_json::json!({"mine": true})), says(all, merge)]), None);
        assert_eq!(queued(&[says(None, neither), says(all, review)]), None);
        // One merged or snoozed there since isn't brought back by a Mac that has it as it was.
        for gone in [serde_json::json!({"state": "merged"}), serde_json::json!({"snoozedUntil": 99}), serde_json::json!({"updatedAt": 50})] {
            assert_eq!(queued(&[says(None, gone.clone()), says(all, serde_json::json!({"mine": true, "waitsToMerge": true, "updatedAt": 40}))]), None, "{gone}");
        }
    }

    #[test]
    fn only_a_mac_of_your_account_says_whats_yours_to_merge() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        // Both Macs list each PR; the first is signed in as a bot your agents open PRs as, and is
        // the one that takes remote control, so the row is its.
        let mac = |key: &str| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: key == "bot", app: String::new(), loading: false, linked_back: true };
        let says = |extra: serde_json::Value| Replica { prs: vec![card_with(extra)], ..Replica::default() };
        let signed_in: HashMap<String, String> = [("bot".to_string(), "ann-bot".to_string()), ("yours".to_string(), "ann".to_string())].into();
        let queued = |bot: &Replica, yours: &Replica| {
            let feeds = [(mac("bot"), bot), (mac("yours"), yours)];
            let pr = all_prs(&feeds, &crate::github::You::of(&feeds, &signed_in, &["ann".to_string()])).remove(0);
            (pr.queued, pr.device)
        };
        let (merge, neither) = (serde_json::json!({"mine": true, "waitsToMerge": true}), serde_json::json!({}));
        assert_eq!(queued(&says(merge.clone()), &says(neither.clone())), (None, "bot".into()));
        // Merging it goes to the Mac whose account it's yours to merge as.
        assert_eq!(queued(&says(neither), &says(merge)), (Some(Waits::Merges), "yours".into()));
    }

    #[test]
    fn whose_move_a_pr_is_is_your_accounts_and_waits_for_the_agent() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str, remote_control: bool| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control, app: String::new(), loading: false, linked_back: true };
        let card = |number: u64, author: &str, mine: bool, extra: serde_json::Value| {
            let mut v = serde_json::json!({"key": format!("o/app#{number}"), "repo": "o/app", "project": "App", "number": number, "title": "T", "url": format!("https://github.com/o/app/pull/{number}"), "state": "changes", "author": author, "mine": mine, "head": "b"});
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            serde_json::from_value::<codealong_peer::pr::PrCard>(v).unwrap()
        };
        let replied = |kind: &str| serde_json::json!({"turn": {"kind": kind, "who": "ken", "since": 9}});
        // The mini, asked first as it takes remote control, is signed in as the bot its agents open
        // PRs as, and works out whose move #7 is for the bot; the laptop is signed in as you.
        let held = serde_json::json!({"turn": {"kind": "authorReplied", "who": "ken"}, "reviewRequested": true, "waits": false});
        let mini = Replica {
            prs: vec![
                card(1, "ann-bot", true, serde_json::json!({})),
                card(7, "ken", false, replied("reviewerReplied")),
                card(8, "ken", false, replied("authorReplied")),
                card(12, "ken", false, serde_json::json!({"state": "merged"})),
                card(13, "ken", false, serde_json::json!({})),
                card(16, "ken", false, serde_json::json!({})),
            ],
            ..Replica::default()
        };
        let laptop = Replica {
            prs: vec![
                card(2, "ann", true, serde_json::json!({})),
                card(7, "ken", false, replied("authorReplied")),
                // Held out of what waits on you while the agent reviews it.
                card(9, "ken", false, held.clone()),
                // A round under way that holds nothing (a PR of yours, or a hold that ran out).
                card(10, "ken", false, serde_json::json!({"turn": {"kind": "authorReplied", "who": "ken"}, "reviewRequested": true, "waits": true, "autoReview": {"stage": "reviewing", "head": "abc1234"}})),
                // Merged on the mini since the laptop last said.
                card(12, "ken", false, replied("authorReplied")),
                card(13, "ken", false, held),
                // Snoozed: held only while its round is under way.
                card(14, "ken", false, serde_json::json!({"turn": {"kind": "authorReplied", "who": "ken"}, "reviewRequested": true, "snoozedUntil": 99, "autoReview": {"stage": "queued", "head": "abc1234"}})),
                card(15, "ken", false, serde_json::json!({"turn": {"kind": "authorReplied", "who": "ken"}, "reviewRequested": true, "snoozedUntil": 99})),
                // Said to be no one's move here, which a Mac behind it doesn't undo.
                card(16, "ken", false, serde_json::json!({})),
            ],
            ..Replica::default()
        };
        let studio = Replica { prs: vec![card(16, "ken", false, replied("authorReplied"))], ..Replica::default() };
        let mut asleep = mac("studio", false);
        asleep.online = false;
        let feeds = vec![(mac("mini", true), &mini), (mac("laptop", false), &laptop), (asleep, &studio)];
        let signed_in: HashMap<String, String> = [("mini".to_string(), "ann-bot".to_string()), ("laptop".to_string(), "ann".to_string()), ("studio".to_string(), "ann".to_string())].into_iter().collect();
        let you = crate::github::You::of(&feeds, &signed_in, &["ann".to_string()]);
        let prs = all_prs(&feeds, &you);
        let turn = |n: u64| prs.iter().find(|p| p.number == n).and_then(|p| p.turn.as_ref()).map(|t| t.words.clone());
        // Asked of the mini, whose move it is as the laptop has it.
        assert_eq!(prs.iter().find(|p| p.number == 7).map(|p| p.device.as_str()), Some("mini"));
        assert_eq!(turn(7).as_deref(), Some("Author replied"));
        // Only the bot's Mac lists it: its state says what it can.
        assert_eq!(turn(8), None);
        // Not your move while the agent's review holds it, by the Mac that says so; a round that
        // holds nothing doesn't stand in its way.
        assert_eq!((turn(9), turn(13), turn(10).as_deref()), (None, None, Some("Author replied")));
        // Why it's back is still said, by who did it.
        let back = |n: u64| prs.iter().find(|p| p.number == n).and_then(|p| p.back.as_ref()).map(|t| t.who.clone());
        assert_eq!((back(13).as_deref(), back(10).as_deref(), back(8)), (Some("ken"), Some("ken"), None));
        assert_eq!((turn(14), turn(15).as_deref()), (None, Some("Author replied")));
        // Nor does an older word from another Mac outlast the PR, or what a Mac ahead of it said.
        assert_eq!((turn(12), turn(16)), (None, None));
    }

    #[test]
    fn prs_are_yours_by_your_account_whichever_mac_lists_them() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let card = |repo: &str, number: u64, author: &str, mine: bool| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": format!("{repo}#{number}"), "repo": repo, "project": "App", "number": number, "title": "T", "url": format!("https://github.com/o/app/pull/{number}"), "state": "open", "author": author, "mine": mine, "head": "b"})).unwrap();
        // The mini, listed first, is signed in as the bot its agents open PRs as, and its checkout
        // still names the repo by its old name; the laptop is signed in as ann, who opened more of
        // what they list.
        let mini = Replica { prs: vec![card("old/app", 1, "ann", false), card("old/app", 3, "ann-bot", true)], ..Replica::default() };
        let laptop = Replica { prs: vec![card("o/app", 1, "ann", true), card("o/app", 2, "ann", true)], ..Replica::default() };
        let feeds = vec![(mac("mini"), &mini), (mac("laptop"), &laptop)];
        let signed_in: HashMap<String, String> = [("mini".to_string(), "ann-bot".to_string()), ("laptop".into(), "ann".into())].into();
        let seen = |picked: &[String]| -> Vec<(String, bool, bool, String, String)> {
            let mut prs: Vec<(String, bool, bool, String, String)> = all_prs(&feeds, &crate::github::You::of(&feeds, &signed_in, picked)).into_iter().map(|p| (p.key, p.mine, p.opened_by_its_mac, p.device, p.slug)).collect();
            prs.sort();
            prs
        };
        // Ann's are hers whichever Mac lists them, once each by their name on GitHub, and asked
        // of the Mac signed in as her; the bot's aren't, and its Mac can't approve them.
        let row = |n: u64, mine: bool, its: bool, mac: &str, slug: &str| (format!("o/app#{n}"), mine, its, mac.to_string(), slug.to_string());
        assert_eq!(seen(&[]), [row(1, true, true, "laptop", "o/app"), row(2, true, true, "laptop", "o/app"), row(3, false, true, "mini", "old/app")]);
        // Picked as yours too, the one both list is asked of the mini, under its own name for
        // the repo, and keeps its key.
        assert_eq!(seen(&["ann-bot".into()])[0], row(1, false, false, "mini", "old/app"));
        assert_eq!(seen(&["ann-bot".into(), "ann".into()])[2], row(3, true, true, "mini", "old/app"));
    }

    #[test]
    fn a_pr_from_before_its_repo_was_renamed_is_listed_once() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str, online: bool| Device { key: key.into(), short: key.into(), name: key.into(), online, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let card = |url: &str| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": "old/app#1", "repo": "old/app", "project": "App", "number": 1, "title": "T", "url": url, "state": "open", "author": "ann", "head": "b"})).unwrap();
        // Both Macs' checkouts name the repo the old way; the one asleep was last heard before
        // the rename, with the old URL.
        let awake = Replica { prs: vec![card("https://github.com/new/app/pull/1")], ..Replica::default() };
        let asleep = Replica { prs: vec![card("https://github.com/old/app/pull/1")], ..Replica::default() };
        let feeds = vec![(mac("asleep", false), &asleep), (mac("awake", true), &awake)];
        let prs = all_prs(&feeds, &crate::github::You::default());
        assert_eq!(prs.iter().map(|p| (p.key.as_str(), p.device.as_str())).collect::<Vec<_>>(), [("new/app#1", "awake")]);
        // A session's worktree on the Mac asleep names it the old way, which finds it too; and its
        // key, in lower case already, is there for one that spells it otherwise (`New/App#1`).
        assert_eq!(prs[0].known_as, ["new/app#1", "old/app#1"]);
    }

    #[test]
    fn a_pr_has_the_sessions_that_worked_on_it_on_every_mac() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Harness, Lane, Session};
        let mac = |key: &str, remote_control: bool| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control, app: String::new(), loading: false, linked_back: true };
        let card = |url: &str, sessions: &[&str]| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": "O/App#5", "repo": "O/App", "project": "Apps", "number": 5, "title": "T", "url": url, "state": "open", "author": null, "head": "b", "sessions": sessions})).unwrap();
        // Both Macs list it, each with the session there that worked on it, the second under the
        // repo's new name; the one asked about it is the one that takes remote control, and the
        // other's session is still its own.
        let watching = Replica { prs: vec![card("https://github.com/O/App/pull/5", &["claude:a:1"])], ..Replica::default() };
        let driving = Replica { prs: vec![card("https://github.com/N/App/pull/5", &["claude:b:2", "claude:b:3"])], ..Replica::default() };
        let feeds = vec![(mac("watching", false), &watching), (mac("driving", true), &driving)];
        let prs = all_prs(&feeds, &crate::github::You::default());
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].device, "driving");
        assert_eq!(prs[0].sessions, vec!["@driving:claude:b:2", "@driving:claude:b:3", "@watching:claude:a:1"]);
        // A session's worktree names it by either Mac's URL, in either case.
        assert_eq!((prs[0].key.as_str(), prs[0].known_as.clone()), ("N/App#5", vec!["n/app#5".to_string(), "o/app#5".to_string()]));

        // A Mac whose PR list doesn't have it (an older build sends none; a PR merged a day ago
        // is left out) has only its worktrees to go by: two of one repo on the PR's branch each
        // add theirs.
        let pr = codealong_peer::model::Pr { number: 5, title: "T".into(), url: String::new(), state: PrState::Open, checks: Default::default(), merge: Default::default(), updated_at: 0, merged_at: None, closed_at: None, stale_approval: None };
        let lane = |id: &str, session: &str| {
            let mut l = Lane::new(id, "Apps", "App");
            l.repo_slug = Some("O/App".into());
            l.pr = Some(pr.clone());
            l.sessions = vec![Session::new(Harness::Claude, "c", session)];
            l
        };
        let other = serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": "O/App#9", "repo": "O/App", "project": "Apps", "number": 9, "title": "U", "url": "", "state": "open", "author": null, "head": "c", "sessions": ["claude:c:9"]})).unwrap();
        let old = Replica { lanes: vec![lane("l1", "4"), lane("l2", "5")], prs: vec![other], ..Replica::default() };
        let feeds = vec![(mac("driving", true), &driving), (mac("old", false), &old)];
        let prs = all_prs(&feeds, &crate::github::You::default());
        assert_eq!(prs.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), vec!["N/App#5", "O/App#9"]);
        assert_eq!(prs[0].sessions, vec!["@driving:claude:b:2", "@driving:claude:b:3", "@old:claude:c:4", "@old:claude:c:5"]);
        // Only the cards say which worked on it: a worktree's sessions are its PR's by inference.
        assert_eq!(prs[0].worked_on, vec!["@driving:claude:b:2", "@driving:claude:b:3"]);
    }

    #[test]
    fn a_pr_an_agent_of_yours_is_at_work_on_says_what_it_does() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Harness, Helper, Lane, Session, Status as S};
        let mac = |key: &str| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let card = |number: u64, state: &str, sessions: &[&str], lanes: &[&str]| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": format!("O/App#{number}"), "repo": "O/App", "project": "Apps", "number": number, "title": "T", "url": format!("https://github.com/O/App/pull/{number}"), "state": state, "author": null, "head": "b", "sessions": sessions, "sessionLanes": lanes})).unwrap();
        let session = |id: &str, status: S| Session { status, ..Session::new(Harness::Claude, "c", id) };
        let mut own = Lane::new("own", "Apps", "App");
        own.sessions = vec![
            session("fixing", S::Working),
            session("idle", S::Idle),
            // Codealong's own review of it works for that review, not on the PR.
            Session { helper: Some(Helper { pr: Some("o/app#4".into()), ..Default::default() }), ..session("review", S::Working) },
            // One you're talking to works for you.
            Session { helper: Some(Helper { pr: Some("o/app#5".into()), yours: true, ..Default::default() }), ..session("talked", S::Working) },
            // Archived, it lends nothing.
            Session { archived: true, ..session("gone", S::Working) },
            // It paged you with its turn still going, so it's with what needs you.
            Session { paged: Some(codealong_peer::model::Raised::default()), ..session("paged", S::Working) },
        ];
        // A session working from another worktree only visits this one: it lends nothing.
        let mut other = Lane::new("other", "Apps", "App");
        other.sessions = vec![Session { visitor: Some("worked here".into()), ..session("visits", S::Working) }];
        let mini = Replica {
            lanes: vec![own, other],
            prs: vec![
                card(1, "open", &["claude:c:fixing", "claude:c:idle"], &["own", "own"]),
                card(2, "draft", &["claude:c:fixing"], &["own"]),
                card(3, "open", &["claude:c:idle"], &["own"]),
                card(4, "open", &["claude:c:review"], &["own"]),
                card(5, "open", &["claude:c:talked"], &["own"]),
                card(6, "open", &["claude:c:visits"], &["other"]),
                card(7, "merged", &["claude:c:fixing"], &["own"]),
                card(8, "open", &["claude:c:gone"], &["own"]),
                // From a Mac before 2026-10-29, which doesn't say where each is listed: where it's
                // listed as its own.
                card(9, "open", &["claude:c:fixing"], &[]),
                card(10, "open", &["claude:c:paged"], &["own"]),
            ],
            ..Replica::default()
        };
        let feeds = vec![(mac("mini"), &mini)];
        let work: Vec<(u64, Option<PrAgentWork>)> = all_prs(&feeds, &crate::github::You::default()).iter().map(|p| (p.number, p.agent_work)).collect();
        use PrAgentWork::{Fixing, Working};
        assert_eq!(work, vec![(1, Some(Fixing)), (2, Some(Working)), (3, None), (4, None), (5, Some(Fixing)), (6, None), (7, None), (8, None), (9, Some(Fixing)), (10, None)]);
    }

    /// The conversation or bot whose helper made a PR is listed with it while it's open, after the
    /// ones that worked on it, and what it does isn't the PR's (PrsView.tsx `prSessionsNow`).
    #[test]
    fn a_helpers_conversation_is_listed_on_its_pr_and_isnt_at_work_on_it() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Harness, Lane, Session, Status as S};
        let mac = |key: &str| Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let card = |(state, at, repo): (&str, i64, &str), sessions: &[&str], parents: &[&str]| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": "O/App#5", "repo": "O/App", "project": "Apps", "number": 5, "title": "T", "url": format!("https://github.com/{repo}/pull/5"), "updatedAt": at, "state": state, "author": null, "head": "b", "sessions": sessions, "helperParents": parents, "helperParentLanes": ["main"]})).unwrap();
        let mut main = Lane::new("main", "Apps", "App");
        main.sessions = vec![Session { status: S::Working, ..Session::new(Harness::Claude, "c", "bot") }];
        let of = |here: (&str, i64, &str), there: (&str, i64, &str)| {
            let mini = Replica { lanes: vec![main.clone()], prs: vec![card(here, &["claude:c:h"], &["claude:c:bot"])], ..Replica::default() };
            let studio = Replica { prs: vec![card(there, &["claude:c:x"], &["claude:c:boss"])], ..Replica::default() };
            all_prs(&[(mac("mini"), &mini), (mac("studio"), &studio)], &crate::github::You::default()).remove(0)
        };
        let open = of(("open", 10, "O/App"), ("open", 10, "O/App"));
        assert_eq!(open.sessions, ["@mini:claude:c:h", "@mini:claude:c:bot", "@studio:claude:c:x", "@studio:claude:c:boss"]);
        assert_eq!((open.worked_on, open.agent_work), (vec!["@mini:claude:c:h".to_string(), "@studio:claude:c:x".into()], None));
        let over = ["@mini:claude:c:h", "@studio:claude:c:x"];
        assert_eq!(of(("merged", 20, "O/App"), ("merged", 20, "O/App")).sessions, over);
        // Nor from a Mac that hasn't seen it merge, whichever its row is from, nor from one that
        // has its repo by the name it had.
        assert_eq!(of(("merged", 20, "O/App"), ("open", 10, "O/App")).sessions, over);
        assert_eq!(of(("open", 10, "O/App"), ("merged", 20, "O/App")).sessions, over);
        assert_eq!(of(("merged", 20, "O/Renamed"), ("open", 10, "O/App")).sessions, over);
    }

    #[test]
    fn a_prs_primary_session_is_the_first_macs_that_names_one_and_leads_its_sessions() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        let mac = |key: &str, name: &str| Device { key: key.into(), short: key.into(), name: name.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let card = |sessions: &[&str], primary: Option<&str>, by: Option<&str>| serde_json::from_value::<codealong_peer::pr::PrCard>(serde_json::json!({"key": "O/App#5", "repo": "O/App", "project": "Apps", "number": 5, "title": "T", "url": "https://github.com/O/App/pull/5", "state": "open", "author": null, "head": "b", "sessions": sessions, "primary": primary, "primaryBy": by})).unwrap();
        // The first Mac is from before these: the second, which says, speaks for the PR.
        let older = Replica { prs: vec![card(&["claude:a:1"], None, None)], ..Replica::default() };
        let mini = Replica { prs: vec![card(&["claude:b:2", "claude:b:3"], Some("claude:b:3"), Some("pushed"))], ..Replica::default() };
        let laptop = Replica { prs: vec![card(&["claude:c:4"], Some("claude:c:4"), Some("opened"))], ..Replica::default() };
        let feeds = vec![(mac("older", "Studio"), &older), (mac("mini", "Mac mini"), &mini), (mac("laptop", "Laptop"), &laptop)];
        let prs = all_prs(&feeds, &crate::github::You::default());
        let primary = prs[0].primary.clone().unwrap();
        assert_eq!(primary.key, "@mini:claude:b:3");
        assert_eq!(primary.says, "The PR\u{2019}s primary session on Mac mini: when that Mac nudges the PR, only this one is told what happens on it. It pushed to the PR\u{2019}s branch most. The PR\u{2019}s menu there picks another.");
        assert_eq!(prs[0].sessions, ["@mini:claude:b:3", "@older:claude:a:1", "@mini:claude:b:2", "@laptop:claude:c:4"]);

        // One a later version names says what being primary means, and no more.
        let later = Replica { prs: vec![card(&["claude:b:2"], Some("claude:b:2"), Some("reviewed"))], ..Replica::default() };
        let feeds = vec![(mac("mini", "Mac mini"), &later)];
        assert_eq!(all_prs(&feeds, &crate::github::You::default())[0].primary.as_ref().map(|p| p.says.as_str()), Some("The PR\u{2019}s primary session on Mac mini: when that Mac nudges the PR, only this one is told what happens on it. The PR\u{2019}s menu there picks another."));

        // None named: they stay in the order they came.
        let feeds = vec![(mac("older", "Studio"), &older)];
        let prs = all_prs(&feeds, &crate::github::You::default());
        assert_eq!((prs[0].primary.clone(), prs[0].sessions.clone()), (None, vec!["@older:claude:a:1".to_string()]));
    }

    #[test]
    fn a_prs_key_is_its_name_on_github() {
        assert_eq!(pr_key("https://github.com/new/app/pull/12", "old/app#12"), "new/app#12");
        assert_eq!(pr_key("https://ghe.example.com/o/app/pull/3#discussion", "o/app#3"), "o/app#3");
        assert_eq!(pr_key("", "app#4"), "app#4");
        // A link in a conversation to a PR itself goes to it by that key; one to its files or a
        // comment on it, or to anything else, isn't one.
        assert_eq!(pr_key_of("https://github.com/acme/app/pull/12".into()).as_deref(), Some("acme/app#12"));
        assert_eq!(pr_key_of("https://github.com/acme/app/pull/12/".into()).as_deref(), Some("acme/app#12"));
        assert_eq!(pr_key_of("https://github.com/acme/app/pull/12/files".into()), None);
        assert_eq!(pr_key_of("https://github.com/acme/app/pull/12#issuecomment-9".into()), None);
        assert_eq!(pr_key_of("https://github.com/acme/app/issues/12".into()), None);
        assert_eq!(pr_key_of("codealong://session/claude:work:k".into()), None);
        assert_eq!(pr_key("https://github.com/o/app/issues/5", "o/app#5"), "o/app#5");
    }

    #[test]
    fn sessions_has_no_cutoff_or_review_rows_and_queue_counts_work_by_project() {
        let mut rows: Vec<_> = (0..30).map(|i| row(&format!("old{i}"), "Atlas", Status::Idle, i)).collect();
        rows.push(row("working", "Atlas", Status::Working, NOW));
        rows.push(SessionRow { project: "Kestrel".into(), ..row("other", "Plan", Status::Working, NOW) });
        rows.push(SessionRow { archived: true, ..row("done", "Done", Status::Stopped, NOW) });
        let prs = [pr_row("o/app#4", "Review", true)];
        let list = quick_list(&rows, &prs, "App", "", &[], &[], false, NOW);
        assert_eq!(list.sections.iter().map(|s| (s.group, s.rows.len())).collect::<Vec<_>>(), [(QuickGroup::Working, 1), (QuickGroup::Recent, 30)]);
        assert_eq!(working_count(&rows, &["App".into()], NOW), list.working);
        assert_eq!(working_count(&rows, &[], NOW), 2);
        assert_eq!(working_count(&rows, &["Atlas".into()], NOW), 0);
        // A session and its helper in two of the projects are one at work, as the lock screen has it.
        let helper = SessionRow { helper_of: Some("working".into()), project: "Kestrel".into(), ..row("helper", "Tiles", Status::Working, NOW) };
        rows.retain(|r| r.key != "other");
        rows.push(helper);
        assert_eq!(working_count(&rows, &["App".into(), "Kestrel".into()], NOW), 1);
    }

    #[test]
    fn typed_words_find_titles_first_then_what_was_said() {
        let mut other = row("branch", "Fix login", Status::Idle, NOW);
        other.branch = Some("quick-search".into());
        let rows = vec![row("said", "Other work", Status::Needs, NOW), other, row("title", "Quick search on the phone", Status::Idle, NOW - 5)];
        let said = [SaidHit { key: "said".into(), snippet: "make the quick search".into(), you: true, at: NOW, score: 0 }];
        let prs = [pr_row("app#3", "Quick search", false)];
        let l = quick_list(&rows, &prs, "", "quick search", &said, &[], false, NOW);
        assert_eq!(keys(&l), [(QuickGroup::Sessions, vec!["title".to_string(), "branch".into(), "said".into()]), (QuickGroup::Prs, vec!["app#3".into()])]);
        // Jev's ranking leads.
        let l = quick_list(&rows, &[], "", "quick search", &said, &["said".into()], false, NOW);
        assert_eq!(keys(&l)[0].1[0], "said");
        // Another project's are left out.
        assert!(quick_list(&rows, &prs, "Other", "quick", &said, &[], false, NOW).sections.is_empty());
    }

    #[test]
    fn a_suggestion_opens_a_session_that_waits_and_starts_in_a_new_worktree_when_sure() {
        let short = "abcdef0123";
        let mut waits = row(&remote_key(short, "s1"), "Waits", Status::Needs, NOW);
        waits.at_a_prompt = true;
        let rows: HashMap<String, SessionRow> = [(waits.key.clone(), waits)].into_iter().collect();
        let w = Worktree { id: "/r".into(), project: "App".into(), repo: "app".into(), name: "app".into(), branch: None, last_activity: NOW, device: "abcdef0123ffff".into(), main: true, folder: false, chat: false, reuse: None, joins_work: false, codealong: false, codealong_ios: false };
        let worktrees: HashMap<String, Worktree> = [(remote_key(short, "/r"), w)].into_iter().collect();
        let route = api::Route {
            action: api::Action::Send,
            actions: vec![(api::Action::Send, 0.8), (api::Action::Start, 0.2)],
            sessions: vec![api::Pick { id: "s1".into(), p: 0.9 }],
            no_session: 0.1,
            lanes: vec![api::Pick { id: "/r".into(), p: 1.0 }],
            repos: vec![],
            own_worktree: 0.7,
            own_worktree_asked: 0.7,
            no_repo: 0.0,
            habit: Default::default(),
            duplicate: None,
            teammate: None,
            agents: vec![],
            project_agents: Default::default(),
            needs: None,
            bots: vec![],
            standalone: 1.0,
            starts: Default::default(),
            model: "jev".into(),
            ms: 1,
            input_tokens: 0,
        };
        let s = suggestions(&route, short, &around(&rows, &worktrees, &[], true));
        assert_eq!(s.iter().map(|s| s.kind).collect::<Vec<_>>(), [SuggestKind::Open, SuggestKind::Start]);
        assert_eq!(s[0].sureness, Sureness::Likely);
        assert!(s[1].new_worktree);
        // One that's idle is sent to; one another app runs is opened, as its Mac sends it nothing.
        let kinds = |host_app: Option<String>| {
            let idle = SessionRow { host_app, ..row(&remote_key(short, "s1"), "Idle", Status::Idle, NOW) };
            suggestions(&route, short, &around(&[(idle.key.clone(), idle)].into_iter().collect(), &worktrees, &[], true))[0].kind
        };
        assert_eq!((kinds(None), kinds(Some("Atlas Desktop".into()))), (SuggestKind::Send, SuggestKind::Open));
        // Stuck, it needs you but asks nothing that what's typed would answer.
        let stuck = row(&remote_key(short, "s1"), "Stuck", Status::Needs, NOW);
        assert_eq!(suggestions(&route, short, &around(&[(stuck.key.clone(), stuck)].into_iter().collect(), &worktrees, &[], true))[0].kind, SuggestKind::Send);
    }

    fn a_bot(id: &str, project: &str, session: Option<&str>) -> BotRow {
        BotRow {
            key: format!("@abcdef0123:{id}"),
            device: "abcdef0123ffff".into(),
            device_name: "Mac".into(),
            named_twice: false,
            id: id.into(),
            slug: id.into(),
            name: id.to_uppercase(),
            face: None,
            takes: None,
            status: None,
            status_at: None,
            asks: vec![],
            standing: Status::Idle,
            badge: None,
            stands: String::new(),
            paused: false,
            holds: false,
            paused_apart: None,
            pause: "Pause bot".into(),
            snoozed_as: Vec::new(),
            starting: false,
            waiting: 0,
            waits: None,
            writes_to: None,
            queued: vec![],
            wakes_at: None,
            session: session.map(|s| format!("@abcdef0123:{s}")),
            kept: None,
            n: 1,
            fresh: None,
            since: None,
            schedules: 0,
            past: vec![],
            prs: vec![],
            problem: None,
            said: None,
            project: project.into(),
        }
    }

    /// On Macs that take all that's sent.
    fn around<'a>(rows: &'a HashMap<String, SessionRow>, worktrees: &'a HashMap<String, Worktree>, bots: &'a [BotRow], any_project: bool) -> Around<'a> {
        Around { rows, worktrees, repo_id: &|w| format!("{}/{}", w.project, w.repo), isolates_in: &[], bots, bot_projects: &|b| Some(vec![b.project.clone()]), any_project, sends: &|_| true }
    }

    /// The main repo's route.test.ts, for what a phone shows of it.
    #[test]
    fn whats_typed_is_handed_to_a_bot_a_mac_weighed_for_it() {
        let short = "abcdef0123";
        let pick = |id: &str, p: f64| api::Pick { id: id.into(), p };
        let worktrees: HashMap<String, Worktree> = [(remote_key(short, "/app"), worktree("/app", true, Some(crate::WorktreeReuse::Free), NOW))].into_iter().collect();
        let of = |r: SessionRow| (r.key.clone(), r);
        let rows: HashMap<String, SessionRow> = [
            of(row(&remote_key(short, "s1"), "Tiles", Status::Idle, NOW)),
            of(SessionRow { live: true, project: "App".into(), ..row(&remote_key(short, "keeps"), "Triage", Status::Working, NOW) }),
            of(SessionRow { helper_of: Some(remote_key(short, "keeps")), helps_an_agent: true, ..row(&remote_key(short, "helps"), "Fix the tiles", Status::Working, NOW) }),
        ].into_iter().collect();
        let bots = [a_bot("triage", "App", Some("keeps")), a_bot("docs", "Site", None)];
        let shown = |r: &api::Route, any: bool| suggestions(r, short, &around(&rows, &worktrees, &bots, any)).into_iter().map(|s| (s.kind, s.key, (s.p * 100.0).round() as u32)).collect::<Vec<_>>();
        let start = |bots: Vec<api::Pick>, standalone: f64| api::Route { bots, standalone, ..route(&[("/app", 1.0)], 0.1, 0.0) };
        let kinds = |got: Vec<(SuggestKind, String, u32)>| got.into_iter().map(|(k, key, p)| (k, key.split(':').take(2).collect::<Vec<_>>().join(":"), p)).collect::<Vec<_>>();
        let hand = |id: &str, p: u32| (SuggestKind::Bot, format!("bot:{id}"), p);
        let own = |p: u32| (SuggestKind::Start, "start:abcdef0123ffff".to_string(), p);
        // New work likelier a bot's than its own: the bot leads, and its own session follows.
        assert_eq!(kinds(shown(&start(vec![pick("triage", 0.7)], 0.3), false)), [hand("triage", 70), own(30)]);
        assert_eq!(kinds(shown(&start(vec![pick("triage", 0.3)], 0.7), false)), [own(70), hand("triage", 30)]);
        // One of another project isn't handed work of this one, asked in none; what was weighed for
        // it is its own session's. Asked in a project, its Mac has weighed that already.
        assert_eq!(kinds(shown(&start(vec![pick("docs", 0.8)], 0.2), true)), [own(100)]);
        assert_eq!(kinds(shown(&start(vec![pick("docs", 0.8)], 0.2), false)), [hand("docs", 80), own(20)]);
        // Nor is one that can't be written to from here, however sure its Mac is of it.
        assert_eq!(kinds(shown(&start(vec![pick("@far:gone", 0.9)], 0.1), true)), [own(100)]);
        // A bot's session is handed to as the bot, by both that's for it, and isn't there twice.
        let sent = api::Route { action: api::Action::Send, actions: vec![(api::Action::Send, 0.8), (api::Action::Start, 0.2)], sessions: vec![pick("keeps", 0.75), pick("s1", 0.2)], no_session: 0.05, ..start(vec![pick("triage", 0.5)], 0.5) };
        assert_eq!(kinds(shown(&sent, true)), [hand("triage", 70), (SuggestKind::Send, "send:@abcdef0123".into(), 16)]);
        // One without a session is weighed among them by its own name.
        let named = api::Route { sessions: vec![pick("bot:docs", 0.9)], bots: vec![], standalone: 0.0, ..sent.clone() };
        assert_eq!(kinds(shown(&named, true)), [hand("docs", 72), own(20)]);
        // Looked for, or from a Mac that weighs no bots, its session is a session.
        let found = api::Route { action: api::Action::Find, actions: vec![(api::Action::Find, 0.9)], ..sent.clone() };
        assert_eq!(shown(&found, true)[0].0, SuggestKind::Open);
        let before = api::Route { bots: vec![], standalone: 0.0, ..sent };
        assert_eq!(kinds(shown(&before, true)), [(SuggestKind::Send, "send:@abcdef0123".into(), 60), (SuggestKind::Send, "send:@abcdef0123".into(), 16), own(20)]);
        // Work a bot's helper is on already is its bot's to hear of.
        let dup = api::Route { actions: vec![(api::Action::Start, 0.8), (api::Action::Send, 0.2)], duplicate: Some(pick("helps", 0.9)), ..start(vec![], 0.0) };
        assert_eq!(kinds(shown(&dup, true)), [own(80), hand("triage", 18)]);
        // One you took over is yours to send to, wherever it came from.
        let mine: HashMap<String, SessionRow> = rows.iter().map(|(k, r)| (k.clone(), SessionRow { helps_an_agent: false, ..r.clone() })).collect();
        assert_eq!(suggestions(&dup, short, &around(&mine, &worktrees, &bots, true))[1].kind, SuggestKind::Send);
        // A bot's session that moved can be on no card of its bot's, but says whose it is.
        let mut moved = rows.clone();
        let copy = remote_key(short, "copy");
        moved.insert(copy.clone(), SessionRow { bot: Some(crate::BotOf::from(&codealong_peer::model::SessionBot { id: "triage".into(), slug: "triage".into(), name: "Triage".into(), emoji: None, n: 1, current: false, paused: false, asks_first: false, ..Default::default() })), ..row(&copy, "Triage", Status::Idle, NOW) });
        moved.get_mut(&remote_key(short, "helps")).unwrap().helper_of = Some(copy);
        assert_eq!(suggestions(&dup, short, &around(&moved, &worktrees, &bots, true))[1].key, "bot:triage");
        // The answering Mac's copy of it, while it's on both.
        let far = BotRow { key: "@aaa:triage".into(), device: "aaa".into(), ..a_bot("triage", "App", None) };
        let near = suggestions(&dup, short, &around(&moved, &worktrees, &[far, bots[0].clone()], true));
        assert_eq!(near[1].bot.as_ref().map(|b| b.key.as_str()), Some("@abcdef0123:triage"));
        // Two bots it could be are both there, and neither's session apart.
        let pair = [a_bot("triage", "App", Some("keeps")), a_bot("docs", "App", Some("s1"))];
        let both = api::Route { sessions: vec![pick("keeps", 0.5), pick("s1", 0.4)], bots: vec![pick("triage", 0.0)], ..api::Route { action: api::Action::Send, actions: vec![(api::Action::Send, 0.8), (api::Action::Start, 0.2)], no_session: 0.1, ..start(vec![], 1.0) } };
        assert_eq!(kinds(suggestions(&both, short, &around(&rows, &worktrees, &pair, true)).into_iter().map(|s| (s.kind, s.key, (s.p * 100.0).round() as u32)).collect()), [hand("triage", 40), own(20), hand("docs", 32)]);
        // One on its way between Macs is the answering Mac's, whose session it weighed.
        let away = BotRow { key: "@aaa:triage".into(), device: "aaa".into(), session: Some("@aaa:moved".into()), ..a_bot("triage", "App", None) };
        let moving = suggestions(&both, short, &around(&rows, &worktrees, &[away, pair[0].clone()], true));
        assert_eq!(moving[0].bot.as_ref().map(|b| b.key.as_str()), Some("@abcdef0123:triage"));
        // One at a prompt is handed it as the bot, where its Mac weighed no bot, rather than opened.
        let mut held = rows.clone();
        held.get_mut(&remote_key(short, "keeps")).unwrap().at_a_prompt = true;
        let none = api::Route { bots: vec![], standalone: 1.0, ..both.clone() };
        assert_eq!((suggestions(&none, short, &around(&held, &worktrees, &pair, true))[0].kind, suggestions(&none, short, &around(&held, &worktrees, &[], true))[0].kind), (SuggestKind::Bot, SuggestKind::Open));
        // A session whose Mac takes nothing from here is only to open.
        let shut = Around { sends: &|_| false, ..around(&rows, &worktrees, &[], true) };
        assert_eq!(suggestions(&both, short, &shut)[0].kind, SuggestKind::Open);
    }

    /// The likeliest repo is by all its worktrees, not the likeliest worktree's, for where new work
    /// starts, which bots take it and how likely each is (route.ts `startBuilders`, `scoreBots`).
    #[test]
    fn new_work_is_the_likeliest_repos_and_so_are_the_bots_that_take_it() {
        let short = "abcdef0123";
        let of = |id: &str, project: &str, repo: &str, main: bool| (remote_key(short, id), Worktree { project: project.into(), repo: repo.into(), ..worktree(id, main, None, NOW) });
        // Both repos are called maps, and the answering Mac calls Atlas's project something else.
        let worktrees: HashMap<String, Worktree> = [of("/a1", "Atlas", "maps", true), of("/a2", "Atlas", "maps", false), of("/k", "Kestrel", "maps", true)].into_iter().collect();
        let theirs = |w: &Worktree| if w.project == "Atlas" { "Maps app/maps".to_string() } else { format!("{}/{}", w.project, w.repo) };
        let rows = HashMap::new();
        let bots = [a_bot("triage", "Atlas", None), a_bot("other", "Kestrel", None)];
        let pick = |id: &str, p: f64| api::Pick { id: id.into(), p };
        let shown = |r: &api::Route| suggestions(r, short, &Around { repo_id: &theirs, bot_projects: &|b| Some(vec![if b.project == "Atlas" { "Maps app".into() } else { b.project.clone() }]), ..around(&rows, &worktrees, &bots, true) }).into_iter().map(|s| (s.key, s.new_worktree, (s.p * 1000.0).round() as u32)).collect::<Vec<_>>();
        let r = api::Route { bots: vec![pick("triage", 0.33)], standalone: 0.67, repos: vec![pick("Maps app/maps", 0.6), pick("Kestrel/maps", 0.4)], ..route(&[("/k", 0.4), ("/a1", 0.3), ("/a2", 0.3)], 0.9, 0.0) };
        let atlas = "start:new:abcdef0123ffff:Maps app/maps".to_string();
        assert_eq!(shown(&r)[..2], [(atlas.clone(), true, 402), ("bot:triage".to_string(), false, 330)]);
        // Kestrel's bot isn't handed Atlas's work, and what was weighed for it is a start's.
        assert_eq!(shown(&api::Route { bots: vec![pick("other", 0.33)], ..r.clone() })[0], (atlas.clone(), true, 600));
        // A Mac that doesn't say how likely each repo is has its worktrees summed.
        assert_eq!(shown(&api::Route { repos: vec![], ..r.clone() }), shown(&r));
        // The next repo is the next start, and only the likeliest has a worktree of its own made.
        assert_eq!(shown(&api::Route { bots: vec![], standalone: 1.0, ..r })[1].0, "start:new:abcdef0123ffff:Kestrel/maps", "none of its own reusable");
    }

    /// What each Mac calls a project is its own: one is asked, and its bots told apart, by its names.
    #[test]
    fn a_mac_is_asked_by_its_own_names_for_projects() {
        use codealong_peer::client::Device;
        use codealong_peer::feed::Replica;
        use codealong_peer::model::{Harness, Lane, Session};
        let mac = |short: &str| Device { key: format!("{short}-key"), short: short.into(), name: short.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true };
        let lane = |id: &str, project: &str, repo: &str, at: i64| { let mut l = Lane::new(id, project, repo); (l.repo_slug, l.last_activity) = (Some(format!("northwind/{repo}")), at); l };
        let card = |id: &str, project: &str| codealong_peer::api::BotCard { id: id.into(), name: id.into(), project: Some(project.into()), ..Default::default() };
        // The first Mac has both repos in Atlas; the other keeps them apart.
        let here_mac = Replica { lanes: vec![lane("/m", "Atlas", "maps", 1), lane("/s", "Atlas", "site", 2)], bots: vec![card("away", "Atlas")], ..Replica::default() };
        let mut site = lane("/s", "Beta", "site", 9);
        site.sessions = vec![Session::new(Harness::Claude, "claude", "keeps")];
        let other = Replica { lanes: vec![lane("/m", "Alpha", "maps", 5), site], bots: vec![codealong_peer::api::BotCard { session: Some("claude:claude:keeps".into()), ..card("beta", "Beta") }, card("alpha", "Alpha")], ..Replica::default() };
        let feeds = [(mac("one"), &here_mac), (mac("two"), &other)];
        assert_eq!(crate::project_names(&feeds, "two", "Atlas"), ["Beta", "Alpha"], "the latest active first");
        assert_eq!((crate::project_names(&feeds, "one", "Atlas"), crate::project_names(&feeds, "two", "Osprey")), (vec!["Atlas".to_string()], vec!["Osprey".to_string()]));
        // As a talk with its queue is, by every name it has for them, and for none of them, all of it.
        let talk = |projects: &[&str]| crate::calls::queue_of(&feeds, "two", &projects.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        assert_eq!((talk(&["Atlas"]).as_str(), talk(&["Atlas", "Osprey", "Beta"]).as_str(), talk(&[]).as_str()), ("queue:Beta\nAlpha", "queue:Beta\nAlpha\nOsprey", "queue"));
        // One that has the project goes by it, whatever else of it was active since; and one that has a
        // repo of it in no project isn't asked for that.
        let split = Replica { lanes: vec![lane("/m", "Atlas", "maps", 1), lane("/s", "Beta", "site", 9), lane("/t", crate::ELSEWHERE, "tools", 10)], ..Replica::default() };
        let whole = Replica { lanes: vec![lane("/m", "Atlas", "maps", 1), lane("/s", "Atlas", "site", 1), lane("/t", "Atlas", "tools", 1)], ..Replica::default() };
        assert_eq!(crate::project_names(&[(mac("one"), &whole), (mac("two"), &split)], "two", "Atlas"), ["Atlas", "Beta"]);
        let loose = Replica { lanes: vec![lane("/t", crate::ELSEWHERE, "tools", 10)], ..Replica::default() };
        assert_eq!(crate::project_names(&[(mac("one"), &whole), (mac("two"), &loose)], "two", "Atlas"), ["Atlas"]);
        let rows = crate::bots::bot_rows(&feeds, &crate::session_rows(&feeds, true));
        let of = |id: &str| crate::bot_projects(&feeds, "two", rows.iter().find(|b| b.id == id).unwrap());
        assert_eq!((of("alpha"), of("beta")), (Some(vec!["Alpha".to_string()]), Some(vec!["Beta".to_string(), "Beta".into()])));
        assert_eq!(of("away"), Some(vec!["Beta".to_string(), "Alpha".into()]), "another Mac's, by what it's lined up with");
    }

    #[test]
    fn new_work_joins_a_worktrees_only_when_its_mac_is_sure_and_it_holds_some() {
        use crate::WorktreeReuse::*;
        let short = "abcdef0123";
        let at = |joins: bool| -> HashMap<String, Worktree> { [worktree("/app", true, Some(Open), NOW), worktree("/app-2", false, Some(Free), NOW - 5), Worktree { joins_work: joins, ..worktree("/task", false, None, NOW - 1) }].into_iter().map(|w| (remote_key(short, &w.id), w)).collect() };
        let start = |lanes: &[(&str, f64)], joins: bool, own: f64| suggestions(&route(lanes, own, 0.0), short, &around(&HashMap::new(), &at(joins), &[], true)).into_iter().map(|s| (s.worktree.unwrap().id, (s.p * 100.0).round() as u32)).collect::<Vec<_>>();
        // Sure of it, it joins the work there, then the rest of the repo; less sure, or with nothing
        // there to join, or with a worktree of its own wanted, it starts where the repo's work does.
        assert_eq!(start(&[("/task", 0.8), ("/app", 0.2)], true, 0.1), [("/task".to_string(), 80), ("/app-2".into(), 20)]);
        assert_eq!(start(&[("/task", 0.7), ("/app", 0.3)], true, 0.1), [("/app-2".to_string(), 100)]);
        assert_eq!(start(&[("/task", 0.8), ("/app", 0.2)], false, 0.1), [("/app-2".to_string(), 100)]);
        assert_eq!(start(&[("/task", 0.8), ("/app", 0.2)], true, 0.9), [("/app".to_string(), 100)]);
    }

    #[test]
    fn whats_looked_for_among_none_of_the_sessions_suggests_nothing() {
        let short = "abcdef0123";
        let found = row(&remote_key(short, "s1"), "Tiles", Status::Idle, NOW);
        let rows: HashMap<String, SessionRow> = [(found.key.clone(), found)].into_iter().collect();
        let find = |p: f64| api::Route { action: api::Action::Find, actions: vec![(api::Action::Find, 0.9)], sessions: vec![api::Pick { id: "s1".into(), p }], no_session: 1.0 - p, ..route(&[], 0.0, 0.0) };
        assert_eq!(suggestions(&find(0.7), short, &around(&rows, &HashMap::new(), &[], true)).len(), 1);
        assert!(suggestions(&find(0.3), short, &around(&rows, &HashMap::new(), &[], true)).is_empty());
        // Nor is it new work for being for none of them.
        let worktrees: HashMap<String, Worktree> = [(remote_key(short, "/app"), worktree("/app", true, None, NOW))].into_iter().collect();
        let start = |p: f64| suggestions(&api::Route { actions: vec![(api::Action::Find, 0.95), (api::Action::Start, p)], lanes: vec![api::Pick { id: "/app".into(), p: 1.0 }], ..find(0.6) }, short, &around(&rows, &worktrees, &[], true)).iter().any(|s| s.kind == SuggestKind::Start);
        assert!(!start(0.05) && start(0.2));
    }

    /// The bots you write to most are offered at once, the project's alone in one, without a Mac being
    /// asked; what one answers on is its session's account and model.
    #[test]
    fn a_prompt_is_offered_to_the_bots_you_write_to_most() {
        use codealong_peer::bots::{BotCard, BotWrote};
        use codealong_peer::feed::Replica;
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let card = |id: &str, project: &str, wrote: Option<(u32, i64)>| BotCard { id: id.into(), slug: id.into(), name: id.into(), project: Some(project.into()).filter(|p: &String| !p.is_empty()), wrote: wrote.map(|(times, ago)| BotWrote { at: NOW - ago, times }), ..BotCard::default() };
        let studio = Replica {
            bots: vec![
                BotCard { session: Some("claude:claude2:s1".into()), ..card("triage", "Atlas", Some((9, DAY))) },
                card("docs", "Atlas", Some((9, 2 * DAY))),
                card("kestrel", "Northwind", Some((30, DAY))),
                card("quiet", "Atlas", None),
                card("old", "Atlas", Some((40, 31 * DAY))),
                card("house", "", Some((1, DAY))),
            ],
            ..Replica::default()
        };
        // On its way from one Mac to the other, it's on both.
        let air = Replica { bots: vec![card("docs", "Atlas", Some((9, 3 * DAY)))], ..Replica::default() };
        let feeds = [(crate::bots::tests::device("m1", "Studio"), &studio), (crate::bots::tests::device("m2", "Air"), &air)];
        let rows = vec![SessionRow { account: "claude2".into(), model: Some("claude-opus-5-5".into()), ..row("@m1:claude:claude2:s1", "Triage", Status::Idle, NOW) }];
        let bots = crate::bots::bot_rows(&feeds, &rows);
        let keys = |project: &str| offered(&feeds, &rows, &bots, project, NOW).into_iter().map(|s| s.bot.unwrap().key).collect::<Vec<_>>();
        assert_eq!(keys("Atlas"), ["@m1:triage", "@m1:docs"]);
        assert_eq!(keys(""), ["@m1:kestrel", "@m1:triage", "@m1:docs"], "three at most, of any project");
        assert_eq!(keys("Kite"), [""; 0]);
        let on = offered(&feeds, &rows, &bots, "Atlas", NOW);
        assert_eq!(on.iter().map(|s| (s.kind, s.p, s.runs_on.as_str())).collect::<Vec<_>>(), [(SuggestKind::Bot, 0.0, "claude2 \u{b7} Opus 5.5"), (SuggestKind::Bot, 0.0, "")]);

        // They hold their places as a Mac's answer comes, each once however it's suggested.
        let triage = crate::BotOf { id: "triage".into(), handle: "bot:triage".into(), name: "Triage".into(), current: true, session: "session 1".into(), asks_first: false, paused: None };
        let sent = session_row(&SessionRow { bot: Some(triage.clone()), ..rows[0].clone() }, false, 0.4);
        let before = session_row(&SessionRow { bot: Some(crate::BotOf { current: false, ..triage }), ..row("before", "Triage", Status::Idle, NOW) }, false, 0.3);
        let other = session_row(&row("a", "Fix the header", Status::Idle, NOW), false, 0.6);
        let docs = Suggestion { p: 0.2, ..on[1].clone() };
        let all = |stale: bool| who_could_take(on.clone(), vec![other.clone(), sent.clone(), docs.clone(), before.clone()], stale).into_iter().map(|s| (s.key, s.p)).collect::<Vec<_>>();
        let is = |key: &str, p: f64| (key.to_string(), p);
        assert_eq!(all(false), [is("bot:triage", 0.4), is("bot:docs", 0.2), is("send:a", 0.6), is("send:before", 0.3)]);
        assert_eq!(all(true)[..2], [is("bot:triage", 0.0), is("bot:docs", 0.0)], "weighed for other words");
        assert_eq!(who_could_take(Vec::new(), vec![docs.clone()], false), [docs]);
    }

    #[test]
    fn a_bots_row_says_what_handing_to_it_does() {
        let bot = a_bot("triage", "App", Some("keeps"));
        let at = |status: Status, live: bool| SessionRow { live, at_a_prompt: status == Status::Needs, ..row("@abcdef0123:keeps", "Triage", status, NOW) };
        assert_eq!(bot_why(&bot, None), "Starts a session out of sight");
        assert_eq!(bot_why(&bot, Some(&at(Status::Idle, false))), "Resumes out of sight");
        assert_eq!(bot_why(&bot, Some(&at(Status::Idle, true))), "Coordinates this or hands off to a helper");
        assert_eq!(bot_why(&BotRow { waiting: 1, ..bot.clone() }, Some(&at(Status::Working, true))), "2 ahead of this");
        assert_eq!(bot_why(&bot, Some(&at(Status::Needs, true))), "Queues until its prompt is answered");
        // A schedule's commands to allow, or a question its reply ends on, hold nothing up.
        let asks = SessionRow { at_a_prompt: false, schedule_asks: true, ..at(Status::Needs, true) };
        assert_eq!(bot_why(&bot, Some(&asks)), "Coordinates this or hands off to a helper");
        // What others sent a paused one waits until it's resumed, so only its turn is ahead of this.
        let paused = BotRow { waiting: 1, paused: true, holds: true, ..bot.clone() };
        assert_eq!(bot_why(&paused, Some(&at(Status::Idle, true))), "Coordinates this or hands off to a helper");
        assert_eq!(bot_why(&paused, Some(&at(Status::Working, true))), "1 ahead of this");
        // Its status line leads what it takes, after what's ahead.
        let takes = BotRow { takes: Some("Small fixes".into()), ..bot };
        assert_eq!(bot_why(&takes, Some(&at(Status::Working, true))), "1 ahead of this \u{b7} Small fixes");
        assert_eq!(bot_why(&BotRow { status: Some("2 PRs wait on you".into()), ..takes }, None), "2 PRs wait on you");
    }

    #[test]
    fn whats_typed_can_be_sent_to_any_bot_or_session() {
        let at = |id: &str, title: &str, project: &str, ago: i64| SessionRow { project: project.into(), ..row(&format!("@abcdef0123:{id}"), title, Status::Idle, NOW - ago) };
        let rows = [
            at("old", "Rotate the keys", "Atlas", 90),
            at("new", "Tidy the tiles", "Atlas", 10),
            at("far", "Export invoices", "Northwind", 1),
            SessionRow { at_a_prompt: true, ..at("asks", "Pick a font", "Atlas", 50) },
            SessionRow { archived: true, ..at("gone", "Archived one", "Atlas", 0) },
            SessionRow { unattended: true, ..at("helper", "Check the tiles", "Atlas", 5) },
            at("keeps", "Sort what came in", "Atlas", 3),
            // At work since, which doesn't move it: you wrote to it before the rest.
            SessionRow { last_activity: NOW, ..at("busy", "Bake the maps", "Atlas", 95) },
            SessionRow { goes_on_as: Some(crate::MovedTo { key: "@abcdef0123:new".into(), account: "work".into(), words: String::new(), says: String::new() }), ..at("moved", "Tidy the tiles, before", "Atlas", 99) },
        ];
        let bots = [a_bot("other", "Northwind", None), BotRow { status: Some("2 reports wait".into()), ..a_bot("triage", "Atlas", Some("keeps")) }];
        let shown = |project: &str, query: &str| send_to(&rows, &bots, project, query, &|r| r.key != "@abcdef0123:old").into_iter().map(|s| (s.kind, s.key.rsplit(':').next().unwrap().to_string())).collect::<Vec<_>>();
        let of = |kind: SuggestKind, key: &str| (kind, key.to_string());
        use SuggestKind::{Bot, Open, Send};
        // The project's first, the one you wrote to last leading; a bot's session is the bot's, and a
        // helper or an archived one isn't listed. One that asks you something, that moved on, or whose
        // Mac takes nothing from here, is opened.
        assert_eq!(shown("Atlas", ""), [of(Bot, "triage"), of(Bot, "other"), of(Send, "new"), of(Open, "asks"), of(Open, "old"), of(Send, "busy"), of(Open, "moved"), of(Send, "far")]);
        assert_eq!(shown("", "")[2], of(Send, "far"));
        // A search finds a helper too, by whatever a search of the list goes by.
        assert_eq!(shown("Atlas", "tiles"), [of(Send, "helper"), of(Send, "new"), of(Open, "moved")]);
        assert_eq!(shown("Atlas", "northwind"), [of(Bot, "other"), of(Send, "far")]);
        // A bot by its address, by where it stands, and by what the session it keeps going is called.
        for query in ["triage", "bot:triage", "reports wait", "what came in"] {
            assert_eq!(shown("Atlas", query), [of(Bot, "triage")], "{query}");
        }
        assert!(shown("", "archived").is_empty());
        // One bot on two Macs, on its way from one to the other, is one.
        let twice = [a_bot("triage", "Atlas", None), BotRow { key: "@fedcba9876:triage".into(), ..a_bot("triage", "Atlas", None) }];
        assert_eq!(send_to(&[], &twice, "", "", &|_| true).len(), 1);
        // However many there are, by one name too, each can be got to.
        let many: Vec<_> = (0..200).map(|n| at(&format!("n{n}"), "One of many", "Atlas", n)).collect();
        assert_eq!([send_to(&many, &[], "", "", &|_| true).len(), send_to(&many, &[], "", "one of many", &|_| true).len()], [200, 200]);
    }

    #[test]
    fn routing_waits_for_a_few_words() {
        assert!(!worth_routing("login".into()));
        assert!(worth_routing("fix the login".into()));
        for search in ["", "  ", "login", "build failure", " fix\nthe login "] {
            assert!(!reads_as_prompt(search.into(), false), "{search:?}");
        }
        assert!(reads_as_prompt("fix the login page".into(), false));
        assert!(reads_as_prompt("".into(), true));
        assert_eq!(still_said(vec![SaidHit { key: "k".into(), snippet: "Quick search".into(), you: false, at: 0, score: 0 }], "quick sea".into()).len(), 1);
        assert!(still_said(vec![SaidHit { key: "k".into(), snippet: "Quick".into(), you: false, at: 0, score: 0 }], "quick sea".into()).is_empty());
    }

    #[test]
    fn short_words_count_whole_among_others_and_better_matches_lead() {
        let rows = vec![row("a", "Fix class names", Status::Idle, NOW), row("b", "Fix the c compiler", Status::Idle, NOW - 5)];
        // Alone, a short word is a search as you type; among others, only a whole word.
        assert_eq!(keys(&quick_list(&rows, &[], "", "c", &[], &[], false, NOW))[0].1, ["a", "b"]);
        assert_eq!(keys(&quick_list(&rows, &[], "", "fix c", &[], &[], false, NOW))[0].1, ["b"]);
        // Found by what was said, the better match leads.
        let said = [SaidHit { key: "a".into(), snippet: "webhook".into(), you: true, at: NOW, score: 1 }, SaidHit { key: "b".into(), snippet: "the webhook".into(), you: true, at: NOW, score: 9 }];
        assert_eq!(keys(&quick_list(&rows, &[], "", "webhook", &said, &[], false, NOW))[0].1, ["b", "a"]);
    }

    #[test]
    fn a_session_is_found_by_a_label_it_wears() {
        let labelled = SessionRow { labels: vec![crate::SessionLabel { id: "l-1".into(), name: "Needs design".into(), color: "pink".into() }], ..row("a", "Fix the header", Status::Idle, NOW) };
        let rows = vec![labelled, row("b", "Fix the footer", Status::Idle, NOW - 50)];
        assert_eq!(keys(&quick_list(&rows, &[], "", "design", &[], &[], false, NOW)), [(QuickGroup::Sessions, vec!["a".to_string()])]);
        assert_eq!(keys(&quick_list(&rows, &[], "", "fix design", &[], &[], false, NOW)), [(QuickGroup::Sessions, vec!["a".to_string()])]);
    }

    #[test]
    fn archived_sessions_are_found_by_words_and_listed_when_asked_for() {
        let archived = |key: &str, title: &str, at: i64| SessionRow { archived: true, ..row(key, title, Status::Idle, at) };
        let mut branch = row("branch", "Other work", Status::Idle, NOW - 50);
        branch.branch = Some("login-fix".into());
        let rows = vec![archived("old", "Fix the login", NOW), row("live", "Login page", Status::Idle, NOW - 50), branch, archived("older", "Login again", NOW)];
        // Left out, and counted.
        let l = quick_list(&rows, &[], "", "login", &[], &[], false, NOW);
        assert_eq!(keys(&l), [(QuickGroup::Sessions, vec!["live".to_string(), "branch".into()])]);
        assert_eq!(l.archived_found, 2);
        // Asked for, each after the others that match as closely, though it was active later.
        let l = quick_list(&rows, &[], "", "login", &[], &[], true, NOW);
        assert_eq!(keys(&l), [(QuickGroup::Sessions, vec!["live".to_string(), "old".into(), "older".into(), "branch".into()])]);
        assert_eq!((l.sections[0].count, l.archived_found), (4, 2));
        // With nothing typed, they're left out whatever's asked.
        let pinned = SessionRow { pinned: Some(0), ..archived("pinned", "Pinned", NOW) };
        assert!(keys(&quick_list(&[pinned], &[], "", "", &[], &[], true, NOW)).is_empty());
        // Done, it's found left out too, after the others, as the Mac's Sessions view lists Done
        // ones under its Done & Archived heading while it's shut; still counted.
        let recent = SessionRow { done: true, ..archived("recent", "Login done", NOW) };
        let rows = vec![recent.clone(), row("live", "Login page", Status::Idle, NOW - 50), archived("older", "Login again", NOW)];
        let l = quick_list(&rows, &[], "", "login", &[], &[], false, NOW);
        assert_eq!((keys(&l), l.archived_found), (vec![(QuickGroup::Sessions, vec!["live".to_string(), "recent".into()])], 2));
        // Listed with the rest, the Done come before the Archived, as Done & Archived lists them.
        let l = quick_list(&rows, &[], "", "login", &[], &[], true, NOW);
        assert_eq!(keys(&l), vec![(QuickGroup::Sessions, vec!["live".to_string(), "recent".into(), "older".into()])]);
        assert!(keys(&quick_list(&[recent], &[], "", "", &[], &[], false, NOW)).is_empty(), "not without words");
    }

    #[test]
    fn archived_sessions_a_mac_serves_are_counted_as_it_answered() {
        let archived = |key: &str, device: &str| SessionRow { archived: true, device: device.into(), ..row(key, "Fix the webhook", Status::Idle, NOW - 3_600_000) };
        // One an older Mac sent in its feed, and one read from a Mac that serves them, which says
        // the words find three there.
        let rows = vec![archived("inline", "old"), archived("read", "new")];
        let served = || crate::archive::Served { devices: ["new".to_string()].into(), total: 3, keys: ["read".to_string()].into() };
        let l = quick_list_served(&rows, &[], "", "webhook", &[], &[], false, NOW, Some(served()), &Working::default());
        assert_eq!(l.archived_found, 4, "the older Mac's one and the three the other says");
        // Before it answers, what's read is counted.
        assert_eq!(quick_list(&rows, &[], "", "webhook", &[], &[], false, NOW).archived_found, 2);
        // What its search found is found here though the words are in what it's about, which
        // the row doesn't carry; the older Mac's isn't.
        let about = vec![SessionRow { title: "Payments".into(), ..archived("read", "new") }, SessionRow { title: "Payments".into(), ..archived("inline", "old") }];
        let l = quick_list_served(&about, &[], "", "webhook", &[], &[], true, NOW, Some(served()), &Working::default());
        assert_eq!((keys(&l), l.archived_found), (vec![(QuickGroup::Sessions, vec!["read".to_string()])], 3));
    }

    fn worktree(id: &str, main: bool, reuse: Option<crate::WorktreeReuse>, at: i64) -> Worktree {
        Worktree { id: id.into(), project: "App".into(), repo: "app".into(), name: id.trim_start_matches('/').into(), branch: None, last_activity: at, device: "abcdef0123ffff".into(), main, folder: false, chat: false, reuse, joins_work: false, codealong: false, codealong_ios: false }
    }

    fn route(lanes: &[(&str, f64)], own_worktree: f64, no_repo: f64) -> api::Route {
        api::Route {
            action: api::Action::Start,
            actions: vec![(api::Action::Start, 1.0)],
            sessions: vec![],
            no_session: 1.0,
            lanes: lanes.iter().map(|(id, p)| api::Pick { id: id.to_string(), p: *p }).collect(),
            no_repo,
            repos: vec![],
            own_worktree,
            own_worktree_asked: own_worktree,
            habit: Default::default(),
            duplicate: None,
            teammate: None,
            agents: vec![],
            project_agents: Default::default(),
            needs: None,
            bots: vec![],
            standalone: 1.0,
            starts: Default::default(),
            model: "jev".into(),
            ms: 1,
            input_tokens: 0,
        }
    }

    #[test]
    fn new_work_starts_in_a_free_reusable_worktree_or_a_chat() {
        use crate::WorktreeReuse::*;
        let short = "abcdef0123";
        let mut chats = worktree("/chats", false, None, 0);
        chats.chat = true;
        chats.project = crate::ELSEWHERE.into();
        let all = [worktree("/app", true, Some(Open), NOW), worktree("/app-2", false, Some(Landed), NOW - 10), worktree("/app-3", false, Some(Free), NOW - 20), worktree("/app-old", false, None, NOW - 30), chats];
        let worktrees: HashMap<String, Worktree> = all.iter().map(|w| (remote_key(short, &w.id), w.clone())).collect();
        let rows = HashMap::new();
        let start = |r: &api::Route| suggestions(r, short, &around(&rows, &worktrees, &[], true)).into_iter().map(|s| (s.worktree.unwrap().id, s.new_worktree)).collect::<Vec<_>>();
        // Picked, the main checkout with work under way: new work goes to the free one, not the
        // landed one, though that was active since.
        assert_eq!(start(&route(&[("/app", 0.9)], 0.1, 0.0)), [("/app-3".to_string(), false)]);
        // Sure it wants a worktree of its own: a new one, made from the main checkout.
        assert_eq!(start(&route(&[("/app-3", 0.9)], 0.9, 0.0)), [("/app".to_string(), true)]);
        // A question about none of them goes to a chat, with the worktree after it.
        assert_eq!(start(&route(&[("/app-3", 0.4)], 0.1, 0.6)), [("/chats".to_string(), false), ("/app-3".to_string(), false)]);
        // Unsure of a chat, it comes after the worktree.
        assert_eq!(start(&route(&[("/app-3", 0.7)], 0.1, 0.3)), [("/app-3".to_string(), false), ("/chats".to_string(), false)]);

        // With nothing typed, a start goes to the latest repo's free worktree, else its main
        // checkout; never to a chat.
        assert_eq!(crate::start_worktree(&all, "", &[]).unwrap().id, "/app-3");
        let plain = [worktree("/app-old", false, None, NOW), worktree("/app", true, None, NOW - 10)];
        assert_eq!(crate::start_worktree(&plain, "", &[]).unwrap().id, "/app");
        assert!(crate::start_worktree(&all[4..], "", &[]).is_none());
    }

    #[test]
    fn a_start_picks_a_repo_then_a_worktree_in_it() {
        use crate::WorktreeReuse::*;
        let mut chats = worktree("/chats", false, None, NOW);
        chats.chat = true;
        chats.project = crate::ELSEWHERE.into();
        let mut web = worktree("/web", true, None, NOW - 5);
        web.repo = "web".into();
        // Most recently active first, as a Mac's worktrees are.
        let all = [
            chats,
            worktree("/task-new", false, None, NOW - 1),
            worktree("/landed", false, Some(Landed), NOW - 2),
            worktree("/busy", false, Some(Open), NOW - 3),
            web,
            worktree("/free", false, Some(Free), NOW - 6),
            worktree("/review", false, Some(Review), NOW - 7),
            worktree("/task-old", false, None, NOW - 8),
            worktree("/app", true, Some(Open), NOW - 9),
        ];
        let ids = |ws: &[Worktree]| ws.iter().map(|w| w.id.clone()).collect::<Vec<_>>();

        // Each repo once, the latest first, never the chats; each starts where new work goes.
        let repos = crate::start_repos(&all, "", &[]);
        assert_eq!(repos.iter().map(|r| (r.repo.as_str(), r.starts_in.id.as_str())).collect::<Vec<_>>(), [("app", "/free"), ("web", "/web")]);
        assert_eq!(crate::start_worktree(&all, "", &[]).unwrap().id, "/free");

        // The worktree menu: where new work starts first, the ones holding other work after.
        let app = crate::repo_of(&all, "App", "app");
        let menu = crate::repo_worktrees(&app);
        assert_eq!(menu.from.map(|w| w.id), Some("/app".into()));
        assert_eq!(ids(&menu.ready), ["/free", "/landed"]);
        assert_eq!(menu.main.map(|w| w.id), Some("/app".into()));
        assert_eq!(ids(&menu.under_way), ["/busy", "/review"]);
        assert_eq!(ids(&menu.others), ["/task-new", "/task-old"]);

        // A new worktree is made from the main checkout; without one ready, a start goes to the
        // main checkout though it has work under way, never to a worktree that has.
        assert_eq!(crate::start_worktree_in(&app, &all, true, &[]).unwrap().id, "/app");
        let none_ready: Vec<Worktree> = all.iter().filter(|w| w.id != "/free" && w.id != "/landed").cloned().collect();
        assert_eq!(crate::start_worktree_in(&crate::repo_of(&none_ready, "App", "app"), &none_ready, false, &[]).unwrap().id, "/app");
        // Nor without a main checkout: the latest worktree then.
        let no_main: Vec<Worktree> = none_ready.iter().filter(|w| !w.main).cloned().collect();
        assert_eq!(crate::start_worktree_in(&crate::repo_of(&no_main, "App", "app"), &no_main, false, &[]).unwrap().id, "/task-new");
        // A repo of plain folders makes no worktree.
        let mut notes = worktree("/notes", false, None, NOW);
        notes.folder = true;
        assert!(crate::repo_worktrees(&[&notes]).from.is_none());
        assert_eq!(crate::start_worktree_in(&[&notes], std::slice::from_ref(&notes), true, &[]).unwrap().id, "/notes");

        // Where the place picked moves a session out of the main checkout before it changes
        // anything (a Claude Code background job), it starts there, work under way or not.
        let isolates = ["/app".to_string()];
        assert_eq!(crate::start_worktree_in(&app, &all, false, &isolates).unwrap().id, "/app");
        assert_eq!(crate::start_repos(&all, "", &isolates)[0].starts_in.id, "/app");
        assert_eq!(crate::start_worktree(&all, "", &isolates).unwrap().id, "/app");
        // Another repo's main checkout changes nothing here, nor does a worktree that isn't one.
        assert_eq!(crate::start_worktree_in(&app, &all, false, &["/web".to_string()]).unwrap().id, "/free");
        assert_eq!(crate::start_worktree_in(&app, &all, false, &["/busy".to_string()]).unwrap().id, "/free");
        // New worktree is still made from the checkout for it.
        assert_eq!(crate::start_worktree_in(&app, &all, true, &isolates).unwrap().id, "/app");
    }

    /// The session header names the other sessions that own the open PRs it worked on, or its
    /// worktree's where no PR lists it and it's on that branch; not where it owns one itself.
    #[test]
    fn other_sessions_own_the_open_prs_a_session_is_on() {
        let pr = |key: &str, number: u64, state: &str, primary: Option<&str>, sessions: &[&str]| PrRow {
            number,
            state: state.into(),
            primary: primary.map(|k| PrPrimary { key: k.into(), says: String::new() }),
            sessions: sessions.iter().map(|s| s.to_string()).collect(),
            worked_on: sessions.iter().map(|s| s.to_string()).collect(),
            ..pr_row(key, "Fix", false)
        };
        let mut me = row("@d:a", "Fix", Status::Idle, 1);
        me.worktree_pr = Some(crate::WorktreePr { key: "o/r#9".into(), number: 9, url: String::new(), its: true });
        let pr_owners = |me: crate::SessionRow, prs: Vec<PrRow>| pr_owners_named(me, prs, |k| Some(format!("“{k}”")));
        let owners = |me: &crate::SessionRow, prs: Vec<PrRow>| pr_owners(me.clone(), prs).into_iter().map(|o| (o.key, o.numbers[0])).collect::<Vec<_>>();
        let listed = vec![
            pr("o/r#1", 1, "open", Some("@d:b"), &["@d:b", "@d:a"]),
            pr("o/r#2", 2, "approved", Some("@d:a"), &["@d:a"]),
            pr("o/r#3", 3, "merged", Some("@d:c"), &["@d:a"]),
            pr("o/r#4", 4, "open", None, &["@d:a"]),
            pr("o/r#9", 9, "open", Some("@d:z"), &["@d:z"]),
        ];
        // The PRs that list it, not its worktree's, which another session worked on.
        assert_eq!(owners(&me, listed), [("@d:b".to_string(), 1)]);
        // Listed on none, its worktree's PR, while it's on the worktree's branch.
        assert_eq!(owners(&me, vec![pr("o/r#9", 9, "open", Some("@d:z"), &["@d:z"])]), [("@d:z".to_string(), 9)]);
        // Found by a name its Mac had for it before the repo was renamed, in any case.
        let renamed = PrRow { known_as: vec!["o/r#9".into(), "o/new#9".into()], ..pr("o/new#9", 9, "open", Some("@d:z"), &["@d:z"]) };
        me.worktree_pr.as_mut().unwrap().key = "O/r#9".into();
        assert_eq!(owners(&me, vec![renamed.clone()]), [("@d:z".to_string(), 9)]);
        // Off the worktree's branch, not its PR, though a Mac with no PR list counts the
        // worktree's sessions as the PR's; one its card lists the session on still is.
        me.worktree_pr.as_mut().unwrap().its = false;
        assert!(owners(&me, vec![renamed]).is_empty());
        let inferred = PrRow { worked_on: vec!["@d:z".into()], ..pr("O/r#9", 9, "open", Some("@d:z"), &["@d:z", "@d:a"]) };
        assert!(owners(&me, vec![inferred]).is_empty());
        assert_eq!(owners(&me, vec![pr("O/r#9", 9, "open", Some("@d:z"), &["@d:z", "@d:a"])]), [("@d:z".to_string(), 9)]);
        // Another PR it worked on still counts.
        assert_eq!(owners(&me, vec![pr("o/r#1", 1, "open", Some("@d:b"), &["@d:a"])]), [("@d:b".to_string(), 1)]);
        // One owner of several is named once, with all it owns; two owners at most.
        let several = vec![
            pr("o/r#12", 12, "open", Some("@d:b"), &["@d:a"]),
            pr("o/r#13", 13, "open", Some("@d:c"), &["@d:a"]),
            pr("o/r#14", 14, "open", Some("@d:b"), &["@d:a"]),
            pr("o/r#15", 15, "open", Some("@d:b"), &["@d:a"]),
            pr("o/r#16", 16, "open", Some("@d:e"), &["@d:a"]),
        ];
        let named = pr_owners(me.clone(), several).into_iter().map(|o| (o.key, o.what)).collect::<Vec<_>>();
        assert_eq!(named, [("@d:b".to_string(), "#12, #14 and #15".to_string()), ("@d:c".to_string(), "#13".to_string())]);
        assert_eq!(listed_in_words(&["#1".into(), "#2".into()]), "#1 and #2");
        // Two of its PRs with one number, in two forks of a repo, are both named, by their keys.
        let twins = vec![
            PrRow { repo: "app".into(), ..pr("northwind/app#12", 12, "open", Some("@d:b"), &["@d:a"]) },
            PrRow { repo: "app".into(), ..pr("kestrel/app#12", 12, "open", Some("@d:b"), &["@d:a"]) },
            PrRow { repo: "app".into(), ..pr("kestrel/app#3", 3, "open", Some("@d:b"), &["@d:a"]) },
        ];
        let named = pr_owners(me.clone(), twins).into_iter().map(|o| o.what).collect::<Vec<_>>();
        assert_eq!(named, ["northwind/app#12, kestrel/app#12 and #3"]);
        // So are two owners' PRs with one number: each entry says which it owns.
        let apart = vec![pr("northwind/app#12", 12, "open", Some("@d:b"), &["@d:a"]), pr("kestrel/app#12", 12, "open", Some("@d:c"), &["@d:a"])];
        let named = pr_owners(me.clone(), apart).into_iter().map(|o| o.what).collect::<Vec<_>>();
        assert_eq!(named, ["northwind/app#12", "kestrel/app#12"]);
        // Owners nothing here names (archived, on a Mac not yet asked) are passed over before the
        // two are taken, as the Mac names only the ones its window can: the third is named.
        let hidden = vec![
            pr("o/r#21", 21, "open", Some("@d:gone"), &["@d:a"]),
            pr("o/r#22", 22, "open", Some("@d:lost"), &["@d:a"]),
            pr("o/r#23", 23, "open", Some("@d:c"), &["@d:a"]),
            pr("o/r#24", 24, "open", Some("@d:gone"), &["@d:a"]),
        ];
        let mut asked = Vec::new();
        let named = pr_owners_named(me.clone(), hidden, |k| {
            asked.push(k.to_string());
            (k == "@d:c").then(|| "Fix the footer".to_string())
        });
        assert_eq!(named.into_iter().map(|o| (o.key, o.title, o.what)).collect::<Vec<_>>(), [("@d:c".to_string(), "Fix the footer".to_string(), "#23".to_string())]);
        assert_eq!(asked, ["@d:gone", "@d:lost", "@d:c"], "each asked once");
    }
}
