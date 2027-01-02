//! A Mac's bots, as its feed shares them with a device that keeps them (codealong-peer's `bots`,
//! `FeedMsg::bots` to a device that says `proto::BOTS`): each as the list's faces and its page show
//! it (`BotRow`), its conversation as its page reads and draws it (`BotTalk`, the Mac's
//! botConversation.ts and BotConversation.tsx), and what you write to it or answer it with, which
//! its Mac takes as yours. A Mac from before bots were shared sends none, and its bots' sessions
//! are listed under Bots as before (`lists::orchestrator_sessions`).

use std::collections::HashMap;
use std::sync::Mutex;

use codealong_peer::api::{self, params, BotAsk, BotCard, BotConversation, BotEnded, BotEntry, BotEntryKind};
use codealong_peer::bots::{BotAlong, BotHanded};
use codealong_peer::client::Client;
use codealong_peer::feed::{remote_key, split_remote};

use crate::sent::SentAt;
use crate::session_prs::{OpenPrs, SessionPr, SessionPrs};
use crate::{answer_lines, here_key, md, named, older_mac, AnswerLine, ChoicePreview, Core, CoreError, Emblem, Feeds, InboxSection, Mark, Question, SendOutcome, SentFile, SessionRow, Status};

/// The first build that finds the files in what its bots said by when they said it
/// (`proto::BOT_SAID`): one from before looks for them in a session's record, which hasn't got them,
/// so its bots' pictures are only named, as they were.
const BOT_SAID_SINCE: (u32, u32, u32) = (0, 62, 0);

/// The first release whose Mac keeps everything but what you write from waking a paused bot
/// (20d170f60): what others send it waits until it's resumed. One before skips its schedules alone.
const PAUSES_BOT_SINCE: (u32, u32, u32) = (0, 71, 0);

/// What a bot's being paused means on a Mac of build `app`, in a sentence (bots.ts `PAUSED_MEANS`).
pub(crate) fn paused_means(app: &str) -> &'static str {
    if crate::builds_since(app, PAUSES_BOT_SINCE) {
        "Paused: only what you write wakes it. Its schedules are skipped, and what others send it waits until it\u{2019}s resumed."
    } else {
        "Its schedules are paused: each run is skipped."
    }
}

/// What a request about a bot (its key here) names it by where a session's key goes, for the files in
/// what it said (botConversation.ts `botAddress`).
#[uniffi::export]
pub fn bot_address(bot: String) -> String {
    split_remote(&bot).map(|(short, id)| remote_key(short, &format!("bot:{id}"))).unwrap_or(bot)
}

/// The bot (its key here) that `address` names (`bot_address`); none for a session's key.
#[uniffi::export]
pub fn bot_at(address: String) -> Option<String> {
    let (short, id) = split_remote(&address)?;
    Some(remote_key(short, id.strip_prefix("bot:")?))
}

/// How the files in what a bot said are found: whether its Mac finds them (`BOT_SAID_SINCE`), and
/// which of the paths it names its Mac has said are there (`BotTalk::find_named`).
#[derive(Clone, Copy, Default)]
pub(crate) struct SaidFiles<'a> {
    finds: bool,
    looks: Option<&'a named::Looks>,
    /// The home folder there, where it's known, by which a link under it (`~/report.pdf`) is asked for.
    home: Option<&'a str>,
}

impl SaidFiles<'_> {
    /// Of a Mac on the build `app`.
    fn on(app: &str) -> SaidFiles<'static> {
        SaidFiles { finds: crate::builds_since(app, BOT_SAID_SINCE), ..SaidFiles::default() }
    }

    /// The pictures and files in what a bot said at `at` in its session `session`: `texts`, each on its
    /// own, as its Mac reads them, so a fence left open in an ask's words doesn't take in its question.
    /// None of what it said on another Mac before it moved to this one: this one hasn't the files, and
    /// that one hasn't the bot (the Mac's BotWords.tsx).
    fn of<'t>(&self, session: &str, at: i64, texts: impl IntoIterator<Item = &'t str>) -> Vec<SentFile> {
        if !self.finds || !said_here(session) {
            return Vec::new();
        }
        let (cursor, n) = said_at(at);
        let mut files: Vec<SentFile> = Vec::new();
        for path in texts.into_iter().flat_map(md::shown_pictures) {
            if !files.iter().any(|f| f.path == path) {
                files.push(SentFile { cursor, n, index: named::place_of(&path), shown: true, ..SentFile::of(&path) });
            }
        }
        if let Some(looks) = self.looks {
            looks.found((cursor, n), &mut files);
        }
        files
    }
}

impl SaidFiles<'_> {
    /// The files a bot put in front of you in its session `session`, by the entry at `at` that has them;
    /// or, of one on another Mac than it's on now, only their names: this Mac hasn't them.
    fn handed(&self, session: &str, at: i64, paths: &[String]) -> (Vec<SentFile>, Vec<String>) {
        if !self.finds || !said_here(session) {
            return (Vec::new(), paths.iter().map(|p| SentFile::of(p).name).collect());
        }
        let (cursor, n) = said_at(at);
        let mut files: Vec<SentFile> = Vec::new();
        for path in paths {
            if !files.iter().any(|f| f.path == *path) {
                files.push(SentFile { cursor, n, index: named::place_of(path), shown: true, ..SentFile::of(path) });
            }
        }
        (files, Vec::new())
    }

    /// Of the files in what a bot said at `at`, those one part of it (`text`) names.
    fn named_in(&self, session: &str, at: i64, text: &str) -> Vec<SentFile> {
        let names = named_by_a_bot(&[text.to_string()], self.home);
        self.of(session, at, [text]).into_iter().filter(|f| f.written.is_empty() || names.contains(&f.written)).collect()
    }
}

/// Where a file in what a bot said at `at` is asked for (`api::BOT_SAID`).
fn said_at(at: i64) -> (u64, u32) {
    (u64::try_from(at).unwrap_or_default(), api::BOT_SAID)
}

/// Whether a bot said something on the Mac it's on now, by the session that said it.
fn said_here(session: &str) -> bool {
    !session.is_empty() && split_remote(session).is_none()
}

/// The home folder on a Mac, by the worktrees it shares.
fn home_on(replica: &codealong_peer::feed::Replica) -> Option<&str> {
    replica.lanes.iter().find_map(|l| named::home_of(&l.path))
}

/// What an ask says that its files are found in: its words, its questions, and what its choices say
/// of themselves.
fn ask_texts(a: &BotAsk) -> impl Iterator<Item = &str> {
    let questions = a.questions.iter().flat_map(|q| std::iter::once(q.question.as_str()).chain(q.options.iter().filter_map(|o| o.description.as_deref())));
    std::iter::once(a.text.as_str()).chain(questions).chain(a.questions.is_empty().then_some(a.question.as_str()))
}

/// A bot on one of your Macs, as the list's faces and its page show it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotRow {
    /// Its key here, which its page goes by: its Mac's short id and its id there, as a session's
    /// is (`@<short>:<id>`).
    pub key: String,
    /// Its Mac (`DeviceRow::key`).
    pub device: String,
    pub device_name: String,
    /// Another Mac shares a bot of the same name: where both are shown, its Mac's name tells them
    /// apart.
    pub named_twice: bool,
    /// Its id on its Mac.
    pub id: String,
    /// What it's named by: `security`, written `bot:security`.
    pub slug: String,
    pub name: String,
    /// What it shows beside its name: its picture, read from its Mac as a session's emblem is, with
    /// its emoji while that comes, else its emoji; none for neither.
    pub face: Option<Emblem>,
    /// What work it's to be handed from a start box, where its settings say (`Bot::takes`). None from
    /// Macs before 0.64, and from one that keeps the bot inside a boundary.
    pub takes: Option<String>,
    /// Its one-line status, as its session last set it (`codealong bot status`), and when.
    pub status: Option<String>,
    pub status_at: Option<i64>,
    /// Its asks to you still open, the oldest first.
    pub asks: Vec<BotAskView>,
    /// What its face says at its corner (the Mac's bots.ts `botBadge`): `Needs` when it asks you
    /// something or its session waits on you or stopped with an error, `Unread` when its session
    /// said something for you, `Working`, `Idle`, or `Stopped` for no session.
    pub standing: Status,
    /// The mark at its face's corner: `standing`'s, or a recording light while its session hears a
    /// meeting, working or between turns (`hears`); none where it's idle or has no session.
    pub badge: Option<Mark>,
    /// Where it stands, in a few words (BotsBand.tsx `BADGE_WORD`, bots.ts `noSessionWords`).
    pub stands: String,
    /// Its schedules are skipped, and on a Mac that holds it (`PAUSES_BOT_SINCE`), what others send it
    /// waits. What you write still reaches it.
    pub paused: bool,
    /// It's paused on a Mac that keeps what others send it until it's resumed (`PAUSES_BOT_SINCE`), so
    /// what waits for it isn't ahead of what you write.
    pub holds: bool,
    /// What that means (`paused_means`), for its page where `stands` doesn't say it's paused.
    pub paused_apart: Option<String>,
    /// What its menu's pause says (bots.ts `botActions`): "Pause bot" or "Resume bot", of its
    /// schedules on a Mac that pauses no more than those.
    pub pause: String,
    /// What its Mac is asked to snooze it by (`Core::snooze`): itself, on one that keeps a bot's snooze
    /// on the bot (`BOT_SNOOZE_SINCE`), and the session it keeps going, which an older one knows alone and
    /// a newer one can have a snooze on from before.
    pub snoozed_as: Vec<String>,
    /// A session starting for it hasn't shown yet.
    pub starting: bool,
    /// Messages waiting for its session's turn to end, or to go.
    pub waiting: u32,
    /// What `waiting` comes to, for its page and its session's, in a sentence (`waits_words`): what
    /// waits there shows in the bot's conversation as if it had gone. None when nothing waits.
    pub waits: Option<String>,
    /// Its session, by its key here, where what you write goes straight to it, as the Mac's bot panel
    /// sends it (the main repo's `bots::live_session`): into its turn, or held by its harness with
    /// Send now beside it, rather than among what waits for its turn to end (`waiting`). None while
    /// it isn't running, or waits on you at a prompt, which what you write would answer; the bot
    /// takes it then. One grown past its context cap is written to all the same: its Mac hands it to
    /// the bot between turns, and has it go into a turn going on, as what's typed there does (the main
    /// repo's prompts.rs `to_outgrown_bot`), where waiting for the next session could take hours. Only
    /// from a Mac that keeps what its harness holds out of the conversation (`queued`).
    pub writes_to: Option<String>,
    /// What you wrote that its session's harness holds until its turn ends (`yours_queued`), for
    /// its page to show under the conversation with Send now and Remove, as the Mac's bot panel
    /// does: only from a Mac that keeps those out of the conversation meanwhile (0.50), where they
    /// would otherwise show twice.
    pub queued: Vec<crate::HeldMessage>,
    /// When the first of the schedules that wake it runs next, where that's what it stands at: its
    /// page says when by the clock in place of `stands`.
    pub wakes_at: Option<i64>,
    /// Its session, by its key here, as the next message would find it: none before its first,
    /// once it's archived, or while one that takes over is starting.
    pub session: Option<String>,
    /// The session it keeps going, by its key here: its session, or once that's marked done or
    /// gone, its last, until another takes over.
    pub kept: Option<String>,
    /// Its session's number among its sessions, the first being 1; 0 before its first.
    pub n: u32,
    /// What its menu's fresh start says (bots.ts `botActions`): "Start afresh" with a session,
    /// "Wake now" without; none while a session starting for it hasn't shown, which another
    /// would only follow.
    pub fresh: Option<String>,
    /// When its session took over.
    pub since: Option<i64>,
    /// How many schedules wake it.
    pub schedules: u32,
    /// Its earlier sessions, the latest first: each opened as any archived session is.
    pub past: Vec<BotPastSession>,
    /// The PRs its session is on (`SessionRow::prs`), as the Mac's panel of it has them on chips;
    /// between sessions, its helpers' open ones (`SessionPrs::between_sessions`).
    pub prs: Vec<SessionPr>,
    /// Why it can't start a session as it is.
    pub problem: Option<String>,
    /// When its conversation was last added to: its page reads it again once this moves on.
    pub said: Option<i64>,
    /// The project of the worktree it starts in, which lists it there.
    pub project: String,
}

/// One of a bot's earlier sessions, as the Mac's Earlier sessions menu lists it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotPastSession {
    /// Its key here.
    pub key: String,
    /// Its number among the bot's sessions.
    pub n: u32,
    /// When it took over, and when another took over from it.
    pub from: i64,
    pub to: i64,
    /// Why another took over, in a few words (bots.ts `endedWords`).
    pub ended: String,
}

/// The bot that started a full session of yours (`codealong start` without `--helper`), as its Mac's
/// row says it on a chip (lineage.ts `botStarters`, LaneRow.tsx `StartedByChip`): listed on its own,
/// as any of yours is, it would otherwise read as one you started, or as a helper of the bot's out
/// of its place.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct StartedBy {
    /// The bot's key here (`BotRow::key`), whose page it opens.
    pub bot: String,
    pub name: String,
    /// Its face, as its row in the list shows it (`BotRow::face`): its name stands for it without.
    pub face: Option<Emblem>,
    /// "Started by Kestrel", as the Mac's chip says it on hovering.
    pub words: String,
}

/// The bot that started `s` (the Mac's lineage.ts `botStarters`), among the bots its Mac shares
/// (`cards`), found by the session that started it (`by_key` is its Mac's, archived ones read here
/// too): the bot whose session that is, now or before, by the bot its record names, then the bot
/// whose session it is now, then one that lists it among its earlier sessions (bots.ts
/// `earlierSession`), since an archived one isn't always read. None for a helper, whose own row
/// says it's one, or a headless run, counted on the row of the session that started it.
pub(crate) fn started_by(s: &codealong_peer::model::Session, by_key: &HashMap<&str, &codealong_peer::model::Session>, cards: &[BotCard], short: &str) -> Option<StartedBy> {
    let o = s.origin.as_ref().filter(|o| o.how == codealong_peer::model::OriginHow::Started && !o.key.is_empty() && o.key != s.key)?;
    if s.helper.is_some() || s.headless || cards.is_empty() {
        return None;
    }
    let from = o.key.as_str();
    let card = by_key
        .get(from)
        .and_then(|f| f.bot.as_ref())
        .and_then(|b| cards.iter().find(|c| c.id == b.id))
        .or_else(|| cards.iter().find(|c| c.session.as_deref() == Some(from)))
        .or_else(|| cards.iter().find(|c| c.past.iter().any(|p| p.key == from)))?;
    let name = name_of(card);
    Some(StartedBy { bot: remote_key(short, &card.id), face: face(card), words: format!("Started by {name}"), name })
}

/// What a bot is called: its name, else its slug.
fn name_of(b: &BotCard) -> String {
    if b.name.trim().is_empty() { b.slug.clone() } else { b.name.clone() }
}

/// Why one of a bot's sessions was taken over from, in a few words (bots.ts `endedWords`).
fn ended_words(e: BotEnded) -> &'static str {
    match e {
        BotEnded::Stale => "gone on long enough",
        BotEnded::Fresh => "started afresh",
        BotEnded::Done => "marked done",
        BotEnded::Gone => "left the board",
    }
}

/// One of a bot's asks to you: a question or several, with words ahead of them and what it's about
/// (`bots::BotAsk`, the Mac's BotAsk.tsx).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotAskView {
    /// What an answer names it by (`BotAsk::target_key`): its id, or `at:<ms>` for one asked before
    /// asks had ids.
    pub key: String,
    /// When it asked.
    pub at: i64,
    /// Its short title, when it has one.
    pub title: Option<String>,
    /// Words ahead of its questions, in Markdown; empty where its one question says it all.
    pub text: String,
    /// Its questions, at least one.
    pub questions: Vec<BotAskQuestion>,
    /// What it's about, as links its Markdown shows (`about_text`).
    pub about: String,
    /// What it's called in a line (`BotAsk::headline`): its title, else its first question.
    pub headline: String,
    /// The PR one of its choices merges when you pick it (`AskMerge`), which is that choice, left
    /// out of its question's: only where it asks one question, as the Mac's tray shows it.
    pub merge: Option<BotMerge>,
    /// The idle sessions one of its choices archives when you pick it (`AskArchive`), which is that
    /// choice, left out of its question's as `merge` is.
    pub archive: Option<BotArchive>,
    /// The pictures and files its words and questions show and name, for them to show and link to.
    pub files: Vec<SentFile>,
}

/// The choice of a bot's ask that merges a PR when you pick it (`bots::AskMerge`, Macs from 0.55),
/// set apart from its other choices as the Mac's tray has it (BotMergeChoice.tsx, botMerge.ts):
/// the bot's label for it, then what picking it does in Codealong's words, from what GitHub said
/// as the bot asked. Its own button merges it (`BotTalk::merge`): the engine refuses its label as a plain
/// answer. A Mac from before it took that from a phone (`DeviceRow::takes_merges`) has `there` in the
/// button's place, as the Mac's card does for a bot on another machine.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotMerge {
    /// The choice it rides on: the bot's label, inline Markdown.
    pub option: String,
    /// The PR as GitHub named it when the bot asked, else its number.
    pub title: String,
    /// What it merges and how: "northwind/web#12 at 1a2b3c4 \u{b7} Squash and merge".
    pub what: String,
    /// The terms it merges on, at your tap.
    pub terms: String,
    /// Its button, and what that says while GitHub is at it: "Squash and merge #12", "Merging…".
    pub button: String,
    pub working: String,
    /// Why there's no button for it, where its Mac takes none from here.
    pub there: String,
    /// The PR's repo (`owner/name`), number and the head commit the bot judged it at, by which its
    /// merge box is read to say whether it has merged, closed or moved on since (`bot_merge_stale`).
    pub repo: String,
    pub number: u64,
    pub head: String,
}

/// The choice of a bot's ask that archives idle sessions when you pick it (`bots::AskArchive`, Macs from
/// 0.66), set apart from its other choices as the Mac's tray has it (BotArchiveChoice.tsx,
/// botArchive.ts): its Mac archives those left checked, each looked at again first (`BotTalk::archive`).
/// Its label is refused as a plain answer, so a Mac that takes no tap for it from a phone
/// (`DeviceRow::takes_asks`) has `there` in the button's place.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotArchive {
    /// The choice it rides on: the bot's label, inline Markdown.
    pub option: String,
    /// "Archives 3 sessions".
    pub does: String,
    pub sessions: Vec<BotArchiveSession>,
    /// Why there's no button for it, where its Mac takes none from here.
    pub there: String,
}

/// One idle session a bot's ask offers to archive.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotArchiveSession {
    /// Its key here, which its page goes by.
    pub key: String,
    /// Its title as the bot asked, or its key where it had none.
    pub title: String,
    /// Why the bot thinks it's done with, in a few words.
    pub reason: Option<String>,
    /// Why it can't be archived as asked any more ("Working now"), by its Mac's list as it is now; none
    /// while it can.
    pub stale: Option<String>,
    /// A worktree made for it can go with it.
    pub worktree: bool,
}

/// What the card of a `BotArchive` says with some of its sessions checked (`bot_archive_says`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotArchiveSays {
    /// Those a tap archives, by their keys here: checked, and still as the bot asked.
    pub keys: Vec<String>,
    /// "Archive 2 of 3 sessions".
    pub button: String,
    /// The terms it archives on, at the tap.
    pub terms: String,
    /// Said in place of the button once none of them can be archived.
    pub stale: Option<String>,
}

/// Why a session a bot offered to archive (`at`: its last activity as the bot asked) can't be as asked
/// any more, by its Mac's list (botArchive.ts `archiveSessionState`).
fn stale_archive(at: i64, s: &codealong_peer::model::Session) -> Option<&'static str> {
    use codealong_peer::model::Status as S;
    Some(match s.status {
        _ if s.archived => "Archived already",
        _ if s.bot.is_some() || s.orchestrator.is_some() => "Bot session",
        S::Working => "Working now",
        S::Needs | S::Error => "Waiting on you",
        S::Unread => "Has an unread reply",
        _ if s.background.is_some() || s.running.is_some() => "Running a command",
        _ if s.stalled_since.is_some() => "Stuck mid-turn",
        _ if s.listening => "Listening to a meeting",
        _ if s.snoozed_until.is_some() => "Snoozed",
        _ if s.held_back() => "Held back",
        _ if s.queued_at.is_some() || !s.queued.is_empty() => "Has a queued message",
        _ if at > 0 && s.last_activity > at => "Active since it asked",
        _ => return None,
    })
}

/// A bot's ask's archive, its sessions as the bot had them (`stale_in` says how they are now).
fn archive_view(a: &codealong_peer::bots::AskArchive, short: &str) -> BotArchive {
    let n = a.sessions.len();
    BotArchive {
        option: a.option.clone(),
        does: if n == 1 { "Archives a session".into() } else { format!("Archives {n} sessions") },
        sessions: a
            .sessions
            .iter()
            .map(|s| BotArchiveSession {
                key: remote_key(short, &s.key),
                title: if s.title.trim().is_empty() { s.key.clone() } else { s.title.clone() },
                reason: Some(s.reason.trim().to_string()).filter(|r| !r.is_empty()),
                stale: None,
                worktree: s.worktree,
            })
            .collect(),
        there: "Its Mac archives them: pick it in Codealong there.".into(),
    }
}

/// Says of the sessions `asks` offer to archive how they are now, on the Mac whose bot asks: as the bot
/// asked them, one that has since moved on isn't to be archived for having been idle then.
fn stale_in(asks: &mut [BotAskView], raw: &[BotAsk], replica: &codealong_peer::feed::Replica) {
    for (view, ask) in asks.iter_mut().zip(raw) {
        let (Some(card), Some(offered)) = (view.archive.as_mut(), ask.archive.as_ref()) else { continue };
        for (row, s) in card.sessions.iter_mut().zip(&offered.sessions) {
            let now = replica.lanes.iter().flat_map(|l| l.sessions.iter()).find(|n| n.key == s.key);
            row.stale = now.and_then(|n| stale_archive(s.at, n)).map(str::to_string);
        }
    }
}

/// What the card says with the sessions in `unchecked` kept open (botArchive.ts `archiveButton`,
/// `archiveTerms`, `allStaleNote`).
#[uniffi::export]
pub fn bot_archive_says(archive: BotArchive, unchecked: Vec<String>) -> BotArchiveSays {
    let able: Vec<&BotArchiveSession> = archive.sessions.iter().filter(|s| s.stale.is_none()).collect();
    let checked: Vec<&BotArchiveSession> = able.iter().copied().filter(|s| !unchecked.contains(&s.key)).collect();
    let several = able.len() > 1;
    let button = match checked.len() {
        _ if !several => "Archive session".to_string(),
        0 => "Select sessions to archive".to_string(),
        n if n == able.len() => format!("Archive {n} sessions"),
        n => format!("Archive {n} of {} sessions", able.len()),
    };
    let theirs: Vec<&BotArchiveSession> = checked.iter().copied().filter(|s| s.worktree).collect();
    let worktrees = match theirs.as_slice() {
        [] => String::new(),
        [_] if !several => "Its worktree is removed only if nothing in it would be lost. ".into(),
        [one] => format!("The worktree of \u{201c}{}\u{201d} is removed only if nothing in it would be lost. ", one.title),
        all if all.len() == checked.len() => "Each one\u{2019}s worktree is removed only if nothing in it would be lost. ".into(),
        some => format!("{} of them have a worktree made for them, each removed only if nothing in it would be lost. ", some.len()),
    };
    let what = if several { "the checked sessions" } else { "this session" };
    let whether = if several { "each is" } else { "it\u{2019}s" };
    let stale = able.is_empty().then(|| {
        let already = archive.sessions.iter().all(|s| s.stale.as_deref() == Some("Archived already"));
        match archive.sessions.as_slice() {
            [_] if already => "This session has been archived already.".to_string(),
            [one] => format!("{}: nothing left to archive.", one.stale.as_deref().unwrap_or_default()),
            _ if already => "All of these sessions have been archived already.".to_string(),
            _ => "None of these sessions are still idle and unchanged.".to_string(),
        }
    });
    BotArchiveSays {
        keys: checked.iter().map(|s| s.key.clone()).collect(),
        button,
        terms: format!("At your tap, Codealong archives {what} if {whether} still idle and unchanged. {worktrees}Conversations stay on its Mac to unarchive."),
        stale,
    }
}

/// What its bot's open asks want of you, for the row of a session that waits on you for them, at work
/// or between turns (queueView.ts `queueWants`): how many questions there are and what the first is,
/// which its card opens on. None for one that waits on you for something else, which comes first.
pub(crate) fn wants(s: &codealong_peer::model::Session, cards: &[BotCard]) -> Option<String> {
    let asking = if s.status == codealong_peer::model::Status::Needs { s.asks } else { s.midturn_wait().is_some() && s.paged.is_none() };
    let of = s.bot.as_ref().filter(|b| asking && b.current)?;
    let asks = asks_of(cards.iter().find(|c| c.id == of.id)?);
    let count: usize = asks.iter().map(|a| a.questions.len().max(1)).sum();
    let first = one_line(&md::plain_words(asks.first()?.headline()));
    Some(if count > 1 { format!("{count} questions \u{b7} {first}") } else { first })
}

/// A commit as the card names it.
fn short_head(oid: &str) -> &str {
    oid.get(..7).unwrap_or(oid)
}

/// A bot's ask's merge (`AskMerge`) in Codealong's words (botMerge.ts `mergeWhat`, `mergeTerms`).
fn merge_view(m: &codealong_peer::bots::AskMerge) -> BotMerge {
    let queued = m.queue || m.method.is_none();
    let how = match m.method.filter(|_| !queued) {
        Some(method) => crate::merge::method_label(crate::prs::method_of(method)),
        None => "Through its merge queue".to_string(),
    };
    let review = if m.no_review { "no review needed here" } else { "still approved" };
    let (button, working) = crate::merge::ask_button(m.method.filter(|_| !queued).map(crate::prs::method_of), m.number);
    BotMerge {
        button,
        working: working.into(),
        option: m.option.clone(),
        title: if m.title.trim().is_empty() { format!("#{}", m.number) } else { m.title.clone() },
        what: format!("{}#{} at {} \u{b7} {how}", m.repo, m.number, short_head(&m.head)),
        terms: format!("At your tap, under your GitHub sign-in, if it\u{2019}s at that commit, {review}, and its required checks passed{}.", if m.queue { "; the queue runs them again" } else { "" }),
        there: "Its Mac merges it: pick it in Codealong there.".into(),
        repo: m.repo.clone(),
        number: m.number,
        head: m.head.clone(),
    }
}

/// Why a bot's ask's merge isn't to be picked any more, by the PR's merge box as GitHub has it now
/// (botMerge.ts `staleOf`): it merged, closed, or moved on from the commit the bot judged it at.
/// None while it's as asked.
#[uniffi::export]
pub fn bot_merge_stale(merge: BotMerge, merge_box: crate::prs::MergeBox) -> Option<String> {
    let n = merge.number;
    match merge_box.state.as_str() {
        "MERGED" => return Some(format!("#{n} has merged since it asked.")),
        "CLOSED" => return Some(format!("#{n} was closed since it asked.")),
        _ => {}
    }
    (!merge_box.head.is_empty() && !merge_box.head.eq_ignore_ascii_case(&merge.head)).then(|| format!("#{n} has moved on to {} since it asked at {}.", short_head(&merge_box.head), short_head(&merge.head)))
}

/// One question of a bot's ask, which its answer is keyed by.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotAskQuestion {
    pub question: String,
    /// A word or two naming it.
    pub header: Option<String>,
    /// The choices it offers, besides what you'd write yourself.
    pub options: Vec<BotChoice>,
    /// More than one can be picked.
    pub multi_select: bool,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotChoice {
    pub label: String,
    /// What it says about itself, as a session's question's choice does (`QuestionChoice`).
    pub description: Option<String>,
    /// What it would look like, to see before picking it.
    pub preview: Option<ChoicePreview>,
    /// The bot recommends it.
    pub recommended: bool,
    /// The pictures and files its description shows and names, to show under its button, whose words
    /// can't be links.
    pub files: Vec<SentFile>,
}

/// An ask still open, by its bot's key here and its own (`BotAskView::key`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq, Hash)]
pub struct BotAskRef {
    pub bot: String,
    pub ask: String,
}

/// Every bot's asks still open on the Macs, by their bots' keys and their own.
pub(crate) fn open_ask_refs(feeds: &Feeds) -> Vec<BotAskRef> {
    feeds.iter().flat_map(|(d, r)| r.bots.iter().flat_map(move |b| open_asks(b, &d.short, SaidFiles::default()).into_iter().map(move |a| BotAskRef { bot: remote_key(&d.short, &b.id), ask: a.key }))).collect()
}

/// What answering an ask came to: where it went, in a sentence, and what you answered as its Mac
/// wrote it in the conversation.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotAnswered {
    pub message: String,
    pub answered: String,
}

/// Your answer to one question of an ask: the choices picked, or words of your own.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotPick {
    pub question: String,
    pub picks: Vec<String>,
}

/// An ask as the phone shows it, its questions as its Mac normalized them, or for an ask from
/// before it did, the one its words and choices make.
fn ask_view(a: &BotAsk, short: &str, files: SaidFiles) -> BotAskView {
    let questions: Vec<BotAskQuestion> = if a.questions.is_empty() {
        vec![BotAskQuestion { question: a.question.clone(), header: None, options: a.choices.iter().map(|c| BotChoice { label: c.clone(), description: None, preview: None, recommended: false, files: Vec::new() }).collect(), multi_select: false }]
    } else {
        a.questions
            .iter()
            .map(|q| BotAskQuestion {
                question: q.question.clone(),
                header: q.header.clone().filter(|h| !h.trim().is_empty()),
                options: q.options.iter().map(|o| BotChoice { label: o.label.clone(), description: crate::choice_says(o), preview: ChoicePreview::of(o), recommended: o.recommended, files: o.description.as_deref().map(|d| files.named_in(&a.session, a.at, d)).unwrap_or_default() }).collect(),
                multi_select: q.multi_select,
            })
            .collect()
    };
    // The choice that merges, or archives, is its own card, never a pick an answer sends: its Mac
    // refuses that.
    let merge = a.merge.as_ref().filter(|_| questions.len() == 1);
    let archive = a.archive.as_ref().filter(|_| questions.len() == 1 && merge.is_none());
    let questions = match merge.map(|m| &m.option).or(archive.map(|a| &a.option)) {
        Some(card) => questions.into_iter().map(|q| BotAskQuestion { options: q.options.into_iter().filter(|o| o.label != *card).collect(), ..q }).collect(),
        None => questions,
    };
    BotAskView {
        merge: merge.map(merge_view),
        archive: archive.map(|a| archive_view(a, short)),
        files: files.of(&a.session, a.at, ask_texts(a)),
        key: a.target_key(),
        at: a.at,
        title: Some(a.title.trim().to_string()).filter(|t| !t.is_empty()),
        text: a.text.clone(),
        questions,
        about: about_text(&a.about),
        headline: a.headline().to_string(),
    }
}

/// A card's asks still open, the oldest first: all of them from a Mac that sends them all
/// (`BotCard::asks`), else its one (`BotCard::ask`).
fn open_asks(b: &BotCard, short: &str, files: SaidFiles) -> Vec<BotAskView> {
    asks_of(b).iter().map(|a| ask_view(a, short, files)).collect()
}

/// The same on `replica`, their sessions to archive as they are there now (`stale_in`).
fn open_asks_now(b: &BotCard, short: &str, files: SaidFiles, replica: &codealong_peer::feed::Replica) -> Vec<BotAskView> {
    let mut asks = open_asks(b, short, files);
    stale_in(&mut asks, asks_of(b), replica);
    asks
}

/// The same, as its Mac sends them.
pub(crate) fn asks_of(b: &BotCard) -> &[BotAsk] {
    if b.asks.is_empty() { b.ask.as_slice() } else { &b.asks }
}

/// What your answer says as words alone (`params::BotAnswer::text`), for a Mac from before asks
/// took answers by question: one question's picks, or each question's on a line of its own.
fn answer_text(picks: &[BotPick]) -> String {
    match picks {
        [one] => one.picks.join(", "),
        _ => picks.iter().map(|p| format!("- {}: {}", p.question, p.picks.join(", "))).collect::<Vec<_>>().join("\n"),
    }
}

/// Every bot the Macs share, by name, two of one name by Mac (as `orchestrator_sessions` lists
/// their sessions), with its session's row from `rows` for where it stands: every session's
/// (`session_rows` with `every`), since a bot's session can be in a worktree the list leaves out.
pub(crate) fn bot_rows(feeds: &Feeds, rows: &[SessionRow]) -> Vec<BotRow> {
    let by_key: HashMap<&str, &SessionRow> = rows.iter().map(|r| (r.key.as_str(), r)).collect();
    let projects = crate::Projects::of_feeds(feeds);
    let open_prs = OpenPrs::of(feeds.iter().map(|(_, r)| *r));
    let mut out: Vec<BotRow> = feeds
        .iter()
        .flat_map(|(d, replica)| replica.bots.iter().map(move |b| (d, replica, b)))
        .map(|(d, replica, b)| {
            let here = |k: &Option<String>| k.as_deref().filter(|k| !k.is_empty()).map(|k| remote_key(&d.short, k));
            let session = here(&b.session);
            let row = session.as_deref().and_then(|k| by_key.get(k).copied());
            // Its reporting helpers that wait on you, which its session's row doesn't count: its Mac
            // says so whether or not its own turn is over (bots.ts `botBadge`).
            let own = b.session.as_deref().unwrap_or_default();
            let helpers = replica.lanes.iter().flat_map(|l| l.sessions.iter()).find(|s| !own.is_empty() && s.key == own).and_then(|s| s.waiting_helpers.as_ref()).is_some_and(|w| w.waiting > 0);
            let key = remote_key(&d.short, &b.id);
            let family = crate::helpers::under(rows, session.as_deref().unwrap_or(&key));
            let standing = standing(b, row, helpers, &family);
            let fresh = (!b.starting).then(|| if session.is_some() { "Start afresh" } else { "Wake now" }.to_string());
            let holds = crate::builds_since(&d.app, PAUSES_BOT_SINCE);
            let stands = stands(b, standing, row, holds);
            BotRow {
                key,
                wakes_at: b.next_at.filter(|_| stands == WAKES),
                paused_apart: (b.paused && stands != no_session_words(b, holds)).then(|| paused_means(&d.app).to_string()),
                pause: format!("{} {}", if b.paused { "Resume" } else { "Pause" }, if holds { "bot" } else { "its schedules" }),
                device: d.key.clone(),
                device_name: d.name.clone(),
                named_twice: false,
                id: b.id.clone(),
                slug: b.slug.clone(),
                name: name_of(b),
                face: face(b),
                takes: b.takes.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string),
                status: b.status.as_ref().map(|s| s.line.clone()).filter(|l| !l.trim().is_empty()),
                status_at: b.status.as_ref().filter(|s| !s.line.trim().is_empty()).map(|s| s.at),
                asks: open_asks_now(b, &d.short, SaidFiles::on(&d.app), replica),
                stands,
                badge: badge(standing, row),
                standing,
                paused: b.paused,
                holds: b.paused && holds,
                snoozed_as: crate::builds_since(&d.app, crate::BOT_SNOOZE_SINCE).then(|| remote_key(&d.short, &format!("bot:{}", b.id))).into_iter().chain(session.clone()).collect(),
                starting: b.starting,
                waiting: b.waiting,
                waits: waits_words(b, row, holds),
                writes_to: row.filter(|r| !b.starting && r.live && !r.at_a_prompt && crate::builds_since(&d.app, crate::BOT_QUEUE_SINCE)).map(|r| r.key.clone()),
                queued: row.filter(|_| crate::builds_since(&d.app, crate::BOT_QUEUE_SINCE)).map(|r| crate::yours_queued(r.queued.clone())).unwrap_or_default(),
                kept: here(&b.kept),
                n: b.n,
                fresh,
                since: b.since,
                schedules: b.schedules,
                past: b.past.iter().filter(|p| !p.key.is_empty()).map(|p| BotPastSession { key: here_key(&d.short, &p.key), n: p.n, from: p.from, to: p.to, ended: ended_words(p.ended).into() }).collect(),
                prs: match (row, &session) {
                    (Some(r), _) => r.prs.clone(),
                    (None, Some(_)) => Vec::new(),
                    (None, None) => {
                        let sessions: HashMap<&str, &codealong_peer::model::Session> = replica.lanes.iter().flat_map(|l| l.sessions.iter()).map(|s| (s.key.as_str(), s)).collect();
                        SessionPrs::of(&replica.prs, &open_prs).between_sessions(b, &sessions)
                    }
                },
                session,
                problem: b.problem.clone().filter(|p| !p.trim().is_empty()),
                said: b.said,
                // Its project as the list has it, lined up across Macs: what each Mac calls a
                // project is its own.
                project: b.project.as_deref().filter(|p| !p.trim().is_empty()).map(|p| projects.orchestrated(&replica.lanes, p)).unwrap_or_default(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.device_name.cmp(&b.device_name)).then_with(|| a.key.cmp(&b.key)));
    let names: Vec<(String, String)> = out.iter().map(|b| (b.name.trim().to_lowercase(), b.device.clone())).collect();
    for b in &mut out {
        let name = b.name.trim().to_lowercase();
        b.named_twice = names.iter().any(|(n, d)| *n == name && *d != b.device);
    }
    out
}

/// What waits for a bot (`BotRow::waiting`), and what for: its session's turn, your answer there, or
/// a session to take it. `holds`: its Mac keeps what others send a paused one until it's resumed,
/// whatever its session is at; what you wrote can be among it where it has a session or one is
/// starting for it, so there it says no more than how many (bots.ts `pausedWords`). None for nothing.
fn waits_words(b: &BotCard, row: Option<&SessionRow>, holds: bool) -> Option<String> {
    if b.waiting == 0 {
        return None;
    }
    let what = messages_wait(b.waiting);
    Some(match row.filter(|_| !b.starting) {
        _ if b.paused && holds && (row.is_some() || b.starting) => format!("Paused \u{b7} {what}"),
        _ if b.paused && holds => format!("{what} until it\u{2019}s resumed"),
        Some(r) if r.at_a_prompt => format!("{what} for your answer in its session"),
        Some(r) if r.status == Status::Working => format!("{what} for its turn to end"),
        Some(_) => format!("{what} to go in"),
        None => format!("{what} for its next session"),
    })
}

fn messages_wait(n: u32) -> String {
    if n == 1 { "1 message waits".into() } else { format!("{n} messages wait") }
}

/// The bots listed under `project` (empty for all): those it's the project of, and those whose
/// session the list leads with there (`leads`, `orchestrator_sessions`): an orchestrator's lives
/// among the chats while it keeps watch over a project.
pub(crate) fn bots_in(bots: Vec<BotRow>, leads: &[SessionRow], project: &str) -> Vec<BotRow> {
    bots.into_iter().filter(|b| project.is_empty() || b.project.eq_ignore_ascii_case(project) || b.session.as_ref().is_some_and(|k| leads.iter().any(|r| r.key == *k))).collect()
}

/// Its face: its picture, with its emoji while that comes, as its Mac sends it to a device that
/// shows pictures; else its emoji.
fn face(b: &BotCard) -> Option<Emblem> {
    if let Some(f) = &b.face {
        return Some(Emblem::from(f));
    }
    b.emoji.as_ref().filter(|e| !e.trim().is_empty()).map(|e| Emblem { emoji: Some(e.clone()), picture: None, name: b.name.clone() })
}

/// The face of the bot whose session `s` is, among the bots its Mac shares (`cards`).
pub(crate) fn face_of(s: &codealong_peer::model::Session, cards: &[BotCard]) -> Option<Emblem> {
    s.bot.as_ref().and_then(|b| cards.iter().find(|c| c.id == b.id)).and_then(face)
}

/// What its face says at its corner, the most urgent first (bots.ts `botBadge`): its question to
/// you, its session or a helper of its waiting on you, then its session's turn or a helper's to
/// show you something, then either at work, or its session waiting on what it left running or on
/// its helpers, or set aside on its side conversation, as its row's mark draws it, or hearing a
/// meeting; else idle, or no session. A snoozed session waits on nobody. `family`: the helpers
/// listed under its session, by where they stand as the list has them.
fn standing(b: &BotCard, row: Option<&SessionRow>, helpers_wait: bool, family: &[&SessionRow]) -> Status {
    if b.ask.is_some() || !b.asks.is_empty() {
        return Status::Needs;
    }
    let one = |section: InboxSection| family.iter().any(|h| h.section == section && crate::helpers::active(h));
    let Some(r) = row else {
        // Between sessions, its helpers go on working for it.
        return match () {
            _ if one(InboxSection::NeedsYou) => Status::Needs,
            _ if one(InboxSection::YourTurn) => Status::Unread,
            _ if b.starting || one(InboxSection::Working) => Status::Working,
            _ => Status::Stopped,
        };
    };
    // `snoozed`, which a snoozed session at work keeps where it drops `snoozed_until`.
    if (helpers_wait && !r.snoozed) || one(InboxSection::NeedsYou) {
        return Status::Needs;
    }
    match r.mark {
        Mark::Needs | Mark::Error => Status::Needs,
        Mark::Unread => Status::Unread,
        _ if one(InboxSection::YourTurn) => Status::Unread,
        // One you marked unread while it hears, which its row's mark leaves to the recording light.
        Mark::Hearing if r.status == Status::Unread && !r.snoozed => Status::Unread,
        Mark::Working | Mark::Waiting | Mark::Stuck | Mark::Hearing => Status::Working,
        _ if one(InboxSection::Working) => Status::Working,
        Mark::Quiet | Mark::Archived | Mark::Done if r.status == Status::Stopped => Status::Stopped,
        Mark::Quiet | Mark::Archived | Mark::Done => Status::Idle,
    }
}

/// Its session hears a meeting and nothing more urgent leads its face (bots.ts `botBadge`, since
/// 0.59): it's listed as an active one meanwhile, its turns over or not.
fn hears(standing: Status, row: Option<&SessionRow>) -> bool {
    standing == Status::Working && row.is_some_and(|r| r.mark == Mark::Hearing)
}

/// The mark its face shows at its corner (`BotRow::badge`).
fn badge(standing: Status, row: Option<&SessionRow>) -> Option<Mark> {
    match standing {
        _ if hears(standing, row) => Some(Mark::Hearing),
        Status::Needs => Some(Mark::Needs),
        Status::Error => Some(Mark::Error),
        Status::Unread => Some(Mark::Unread),
        Status::Working => Some(Mark::Working),
        Status::Idle | Status::Stopped => None,
    }
}

/// Where it stands, in a few words: what its face says, and which of its sessions it's on; with no
/// session, what comes of what you write and what wakes it (`no_session_words`, with its `holds`).
fn stands(b: &BotCard, standing: Status, row: Option<&SessionRow>, holds: bool) -> String {
    // What it asks you leads, with a session or without.
    if b.asks.len() > 1 {
        return with_n(format!("Asks you {} things", b.asks.len()), if row.is_some() { b.n } else { 0 });
    }
    if b.ask.is_some() || !b.asks.is_empty() {
        return with_n("Asks you something".into(), if row.is_some() { b.n } else { 0 });
    }
    // With no session, what its helpers light its face for goes before what wakes it.
    match standing {
        Status::Needs if row.is_none() => return "No session · a helper needs you".into(),
        Status::Unread if row.is_none() => return "No session · a helper has something for you".into(),
        // Nor does one starting go before what the session it takes over from says to you.
        Status::Needs | Status::Unread | Status::Error => {}
        _ if b.starting => return "Its session is starting".into(),
        Status::Working if row.is_none() => return "No session · a helper is working".into(),
        _ if row.is_none() => return no_session_words(b, holds),
        _ => {}
    }
    let word = match standing {
        Status::Needs if row.is_some_and(|r| r.mark == crate::Mark::Error) => "Stopped with an error",
        Status::Needs | Status::Error => "Needs you",
        Status::Unread => "Your turn",
        Status::Working if hears(standing, row) => "Listening",
        Status::Working => "Working",
        Status::Idle => "Idle",
        Status::Stopped => "Its session stopped",
    };
    with_n(word.to_string(), b.n)
}

/// Where it stands, with which of its sessions it's on.
fn with_n(word: String, n: u32) -> String {
    if n > 0 { format!("{word} · session {n}") } else { word }
}

const WAKES: &str = "No session · its schedules wake it";
const PAUSED: &str = "Its schedules paused: what you write still starts a session";

/// What it stands at with no session (bots.ts `noSessionWords`), but for when its schedules wake
/// it, which its page says by the clock.
/// `holds`: its Mac keeps what others send a paused one (`PAUSES_BOT_SINCE`).
fn no_session_words(b: &BotCard, holds: bool) -> String {
    if b.paused && holds {
        return if b.waiting > 0 { format!("Paused · {}", messages_wait(b.waiting)) } else { "Paused · writing to it starts a session".into() };
    }
    if b.paused {
        return PAUSED.into();
    }
    if b.waiting > 0 {
        return format!("No session · {}", messages_wait(b.waiting));
    }
    if b.next_at.is_some() {
        return WAKES.into();
    }
    if b.schedules > 0 {
        return "No session · wakes when its schedules say".into();
    }
    "No session · writing to it starts one".into()
}

/// Whether the band of faces stands for `r`, the session of a bot whose Mac shares it, while it's
/// not active, as the Mac lists only the active bots in rows under its band until you ask for
/// more (bots.ts `botsListedRows`): its face leads to its page, and from there to its session.
pub(crate) fn band_has(bots: &[BotRow], r: &SessionRow) -> bool {
    let Some(b) = bots.iter().find(|b| b.device == r.device && b.session.as_deref() == Some(r.key.as_str())) else {
        return false;
    };
    !matches!(b.standing, Status::Needs | Status::Unread | Status::Working)
}

/// The bot `key` names among `bots` (`Core::bot`): its key here; else, as a link or its handle
/// names one (the Mac's codealongLinks.ts `remoteBotSession`, `bot_session_in`), the one whose id
/// or slug it is, else whose id or slug starts with it, else whose name it is, ignoring case, among
/// the bots of the Mac `on` (`DeviceRow::key`), or every Mac's without it. A name that fits more
/// than one names none.
pub(crate) fn bot_named<'a>(bots: &'a [BotRow], key: &str, on: Option<&str>) -> Option<&'a BotRow> {
    if let Some(b) = bots.iter().find(|b| b.key == key) {
        return Some(b);
    }
    let name = md::bot_link_name(key).unwrap_or_else(|| key.to_string());
    let name = name.trim();
    let name = match name.get(..4) {
        Some(head) if head.eq_ignore_ascii_case("bot:") => &name[4..],
        _ => name,
    }
    .to_lowercase();
    if name.is_empty() {
        return None;
    }
    let mine: Vec<&BotRow> = bots.iter().filter(|b| on.is_none_or(|d| b.device == d)).collect();
    let pick = |fits: &dyn Fn(&BotRow) -> bool| -> Option<&'a BotRow> {
        let all: Vec<&&BotRow> = mine.iter().filter(|b| fits(b)).collect();
        (all.len() == 1).then(|| *all[0])
    };
    pick(&|b| b.id.to_lowercase() == name || b.slug.to_lowercase() == name)
        .or_else(|| pick(&|b| b.id.to_lowercase().starts_with(&name) || b.slug.to_lowercase().starts_with(&name)))
        .or_else(|| pick(&|b| b.name.trim().to_lowercase() == name))
}

/// A bot's asks to you still open, over the box of the session it keeps going and of its own page.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotAskOver {
    /// The bot's key here (`BotRow::key`), which answering goes by.
    pub key: String,
    pub name: String,
    /// Its Mac (`DeviceRow::key`).
    pub device: String,
    /// Its asks still open, the oldest first: the first shows over the box until another's picked.
    pub asks: Vec<BotAskView>,
}

/// `Core::session_bot_ask`: the open asks of the bot `bot` (its id) on the Mac of `page`, a
/// session's key here or the bot's own, read from its card alone.
/// But those `read`, what's read of its conversation, says are closed: it can be ahead of the card,
/// whose ask would be offered again though its line says what you answered.
pub(crate) fn ask_over(feeds: &Feeds, page: &str, bot: &str, looks: Option<&named::Looks>, read: &[BotEntry]) -> Option<BotAskOver> {
    let (short, _) = split_remote(page)?;
    let (d, replica) = feeds.iter().find(|(d, _)| d.short == short)?;
    let card = replica.bots.iter().find(|b| b.id == bot)?;
    let closed = closed_in(read);
    let mut asks = open_asks_now(card, &d.short, SaidFiles { looks, home: home_on(replica), ..SaidFiles::on(&d.app) }, replica);
    asks.retain(|a| !closed.contains(&a.key));
    if asks.is_empty() {
        return None;
    }
    Some(BotAskOver {
        key: remote_key(&d.short, &card.id),
        name: if card.name.trim().is_empty() { card.slug.clone() } else { card.name.clone() },
        device: d.key.clone(),
        asks,
    })
}

/// A row of a bot's conversation as its page draws it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotLine {
    /// Its own among the rows, as long as the conversation is read (BotConversation.tsx `rowKey`).
    pub id: String,
    pub kind: BotLineKind,
}

#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum BotLineKind {
    /// What you wrote to it. An answer to one of its asks says what you answered each question a
    /// line at a time (`answers`), as the Mac's bubble of your answers does; else it's `text`. A
    /// command you ran in a terminal for its session is the command and what it printed (`ran`),
    /// in place of the words that told the session.
    You { text: String, at: i64, answers: Vec<AnswerLine>, ran: Option<BotRan> },
    /// A reply, a post, or a turn that failed: what it says to you.
    Said {
        /// Its words, in Markdown.
        text: String,
        /// What a post is about, as links its Markdown shows (`about_text`); empty for nothing.
        about: String,
        at: i64,
        /// How long its turn took (ms), for a reply or a turn.
        worked: Option<i64>,
        /// What woke a turn you didn't start.
        cause: Option<String>,
        /// That its turn ended in an error, in a sentence.
        failed: Option<String>,
        /// The session its turn was in, by its key here: its page shows the whole turn. None for a
        /// post.
        session: Option<String>,
        /// The pictures and files its words show and name, for them to show and link to.
        files: Vec<SentFile>,
    },
    /// Turns in a row that said nothing to you, as one line, open to a line each.
    Quiet {
        /// "2 quiet turns".
        count: String,
        /// What woke the first, and how many more: "Weekday sweep and 1 more".
        what: String,
        /// When the last ended.
        at: i64,
        turns: Vec<QuietTurn>,
    },
    /// An ask of its: open, answered, dismissed (by you, or withdrawn by it, in a sentence), or,
    /// for one from before asks had ids, superseded by the next such ask (botConversation.ts
    /// `askState`). `asked` is its questions, with what you picked once it's answered, for the line
    /// it folds to (BotAsk.tsx `PastBotAsk`); what you wrote is a row of its own after it.
    /// `merged` says what its merge's own click came to, where that answered it: "Merged", or
    /// "Queued" where its base merges through a queue, and `came` what its Mac said of it
    /// (the commit it merged as, or why it didn't need to), which the line opens to (BotAsk.tsx
    /// `PastBotAsk`), since what you answered shows the choice you picked. `archived` is that its
    /// archive's own tap answered it, with what its Mac said of it (which were archived and which stayed
    /// open, and why) in `came` too.
    Ask { ask: BotAskView, state: BotAskState, asked: Vec<Question>, dismissed: Option<String>, merged: Option<String>, came: Option<String>, archived: bool },
    /// Files it put in front of you (`BotEntry::handed`, Macs from 0.66), where it did, as the card its
    /// session's page has: above its reply about them, and out of the line a quiet turn or an update
    /// folds into (BotConversation.tsx `Files`).
    Files {
        /// What it said of them.
        caption: Option<String>,
        files: Vec<SentFile>,
        /// The names of those it put there on another Mac before it moved to this one, which hasn't
        /// them, in place of `files`.
        elsewhere: Vec<String>,
        at: i64,
        /// The words of its turn are folded away, so nothing under the card says when it was.
        alone: bool,
        /// What woke that turn.
        cause: Option<String>,
        /// The session the turn was in, by its key here.
        session: Option<String>,
    },
    /// Another of its sessions took over.
    TookOver { text: String, at: i64 },
    /// What it said along a turn of yours, in a row, as one line open to each in full
    /// (BotConversation.tsx `Updates`), from a Mac of 0.58 or later: its answers to what you sent
    /// into the turn show as `Said`.
    Updates {
        /// "3 updates".
        count: String,
        /// The latest's first line, in Markdown, for the line folded.
        latest: String,
        /// When the latest was said.
        at: i64,
        updates: Vec<BotUpdate>,
    },
}

/// One thing a bot said along a turn of yours (`BotLineKind::Updates`), whole.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotUpdate {
    /// Its words, in Markdown.
    pub text: String,
    pub at: i64,
    /// The session its turn was in, by its key here: its page shows the whole turn.
    pub session: Option<String>,
    /// The pictures and files its words show and name.
    pub files: Vec<SentFile>,
}

/// A command you ran in a terminal for a bot's session, as its Mac reads it back from the words
/// that told the session (`api::Ran`, Macs since 0.56; an older one's shows those words), shown as a
/// session's page shows one (`Item::input`, `output`, `ran_note`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotRan {
    pub command: String,
    /// What it printed, when it printed anything.
    pub output: Option<String>,
    /// What came of it, when that's news: "Exited with status 1", "Printed nothing".
    pub note: Option<String>,
    pub failed: bool,
}

impl From<&api::Ran> for BotRan {
    fn from(r: &api::Ran) -> BotRan {
        BotRan { command: r.command.clone(), output: r.output.clone().filter(|o| !o.is_empty()), note: Some(r.note.clone()).filter(|n| !n.is_empty()), failed: r.failed }
    }
}

/// Where an ask in the conversation stands.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotAskState {
    Open,
    Answered,
    Dismissed,
    Superseded,
}

/// Where the ask `e` stands by what came after it (botConversation.ts `askState`): answered or
/// dismissed by an entry that replies to it; else open, but for one from before asks had ids,
/// which the first you wrote after it answers, or the next such ask supersedes. With it, the
/// entry that answered it, whose picks its questions show, and the sentence its dismissal is.
fn ask_state<'a>(e: &BotEntry, after: &'a [BotEntry], all: &'a [BotEntry]) -> (BotAskState, Option<&'a BotEntry>, Option<String>) {
    let key = BotAsk::from_entry(e).map(|a| a.target_key()).unwrap_or_default();
    // What names it answers or closes it wherever it sorts: a bot that moved between Macs has its
    // entries on two clocks, so its answer can read as said before it.
    if let Some(t) = all.iter().find(|n| matches!(n.kind, BotEntryKind::You | BotEntryKind::Dismiss) && n.reply_to.as_deref() == Some(key.as_str())) {
        if t.kind == BotEntryKind::You {
            return (BotAskState::Answered, Some(t), None);
        }
        let who = if t.session.is_empty() { "You dismissed it" } else { "It withdrew it" };
        let why = t.text.trim();
        return (BotAskState::Dismissed, None, Some(if why.is_empty() { format!("{who}.") } else { format!("{who}: {why}") }));
    }
    if !e.id.is_empty() {
        return (BotAskState::Open, None, None);
    }
    match after.iter().find(|n| (n.kind == BotEntryKind::You && n.reply_to.is_none()) || (n.kind == BotEntryKind::Ask && n.id.is_empty())) {
        Some(n) if n.kind == BotEntryKind::You => (BotAskState::Answered, Some(n), None),
        Some(_) => (BotAskState::Superseded, None, None),
        None => (BotAskState::Open, None, None),
    }
}

/// The asks `read` says are no longer open, by their keys, as their lines do: those what it has of
/// yours answers or closes by name, though it was asked further back than what's read, and those from
/// before asks had ids that gave way to what came after.
fn closed_in(read: &[BotEntry]) -> std::collections::HashSet<String> {
    let mut entries = read.to_vec();
    entries.sort_by_key(|e| e.at);
    let named = entries.iter().filter(|e| matches!(e.kind, BotEntryKind::You | BotEntryKind::Dismiss)).filter_map(|e| e.reply_to.clone());
    let asked = entries.iter().enumerate().filter(|(_, e)| e.kind == BotEntryKind::Ask);
    let gave_way = asked.filter(|(i, e)| ask_state(e, &entries[i + 1..], &entries).0 != BotAskState::Open).filter_map(|(_, e)| BotAsk::from_entry(e)).map(|a| a.target_key());
    named.chain(gave_way).collect()
}

/// One of the turns a quiet line folds.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QuietTurn {
    pub at: i64,
    pub cause: Option<String>,
    /// Its last words in brief, on one line.
    pub text: String,
    /// The session it was in, by its key here.
    pub session: Option<String>,
}

/// Whether `e` says nothing to you: a turn something else woke it for that didn't fail (what it
/// posted shows as its own entries), or a reply of no words of its own that didn't fail
/// (botConversation.ts `isQuiet`).
fn is_quiet(e: &BotEntry) -> bool {
    !e.failed && (e.kind == BotEntryKind::Turn || (e.kind == BotEntryKind::Reply && e.text.trim().is_empty()))
}

/// The rows `entries` show as, in the order they happened (botConversation.ts `botRows`,
/// `inTimeOrder`): quiet turns in a row are one row, and so are a turn's updates on the way, and a
/// question is paired with what you wrote next, or the question asked next. The log is in the
/// order it was written, which is later for a turn's reply than for what you sent while it went
/// on, and for what it said along a turn than for what you sent as it said it; entries of one time
/// keep the log's order. A
/// session's key is made one here with `short`, its Mac's. `current` is the session its bot keeps
/// going, by its number and its key there: a turn of that number opens it, as a copy that was
/// moved or resumed goes on as the same session under another key (BotConversation.tsx
/// `current`).
pub(crate) fn bot_lines(logged: &[BotEntry], short: &str, current: Option<(u32, &str)>, files: SaidFiles) -> Vec<BotLine> {
    let mut entries = logged.to_vec();
    entries.sort_by_key(|e| e.at);
    let entries = &entries[..];
    let here = |e: &BotEntry| match current {
        Some((n, key)) if n > 0 && e.n == n && !key.is_empty() => Some(remote_key(short, key)),
        // One from before the bot moved here names the Mac it was on.
        _ => (!e.session.is_empty()).then(|| here_key(short, &e.session)),
    };
    let mut out: Vec<BotLine> = Vec::new();
    // The entries of the quiet line being made, folded once the run ends.
    let mut quiet: Vec<&BotEntry> = Vec::new();
    let fold = |quiet: &mut Vec<&BotEntry>, out: &mut Vec<BotLine>| {
        let (Some(first), Some(last)) = (quiet.first(), quiet.last()) else { return };
        let n = quiet.len();
        let woke = if first.cause.trim().is_empty() { "Something else".to_string() } else { first.cause.clone() };
        out.push(BotLine {
            id: format!("q{}", first.at),
            kind: BotLineKind::Quiet {
                count: if n == 1 { "1 quiet turn".into() } else { format!("{n} quiet turns") },
                what: if n > 1 { format!("{woke} and {} more", n - 1) } else { woke },
                at: last.at,
                turns: quiet.iter().map(|e| QuietTurn { at: e.at, cause: Some(e.cause.clone()).filter(|c| !c.trim().is_empty()), text: one_line(&e.text), session: here(e) }).collect(),
            },
        });
        quiet.clear();
    };
    // The updates of the line being made, folded once the run ends.
    let mut updates: Vec<&BotEntry> = Vec::new();
    let fold_updates = |updates: &mut Vec<&BotEntry>, out: &mut Vec<BotLine>| {
        let (Some(first), Some(last)) = (updates.first(), updates.last()) else { return };
        let n = updates.len();
        out.push(BotLine {
            id: format!("u{}", first.at),
            kind: BotLineKind::Updates {
                count: if n == 1 { "1 update".into() } else { format!("{n} updates") },
                latest: last.text.trim().lines().next().unwrap_or_default().to_string(),
                at: last.at,
                updates: updates.iter().map(|e| BotUpdate { text: e.text.clone(), at: e.at, session: here(e), files: files.of(&e.session, e.at, [e.text.as_str()]) }).collect(),
            },
        });
        updates.clear();
    };
    // The questions of the asks read, by their keys: an answer to one, which stays in the
    // conversation as yours, says what it answered by them (botConversation.ts `botRows`), wherever
    // it sorts (`ask_state`).
    let asks: HashMap<String, Vec<api::Question>> = entries.iter().filter(|e| e.kind == BotEntryKind::Ask).filter_map(BotAsk::from_entry).map(|a| (a.target_key(), a.questions)).collect();
    // Each entry, and ahead of it the files it has, at the time each was handed over.
    let mut steps: Vec<(i64, usize, Option<&BotHanded>)> = entries.iter().enumerate().flat_map(|(i, e)| e.handed.iter().map(move |h| (h.at, i, Some(h))).chain([(e.at, i, None)])).collect();
    steps.sort_by_key(|(at, ..)| *at);
    for (_, i, handed) in steps {
        let e = &entries[i];
        if let Some(h) = handed {
            fold(&mut quiet, &mut out);
            fold_updates(&mut updates, &mut out);
            let alone = e.along == Some(BotAlong::Update) || is_quiet(e);
            let (named, elsewhere) = files.handed(&e.session, e.at, &h.sent.files);
            let caption = h.sent.caption.clone().filter(|c| !c.trim().is_empty());
            let cause = Some(e.cause.clone()).filter(|c| !c.trim().is_empty());
            let id = format!("files{}{}", h.at, h.sent.files.first().map(String::as_str).unwrap_or_default());
            out.push(BotLine { id, kind: BotLineKind::Files { caption, files: named, elsewhere, at: h.at, alone, cause, session: here(e) } });
            continue;
        }
        // What closes an ask without a word of yours shows on the ask's line.
        if e.kind == BotEntryKind::Dismiss {
            continue;
        }
        if e.along == Some(BotAlong::Update) {
            fold(&mut quiet, &mut out);
            updates.push(e);
            continue;
        }
        fold_updates(&mut updates, &mut out);
        if e.kind != BotEntryKind::Ask && is_quiet(e) {
            quiet.push(e);
            continue;
        }
        fold(&mut quiet, &mut out);
        // An ask's row is its own by its key: two asked in one millisecond are two.
        let id = match BotAsk::from_entry(e) {
            Some(a) => format!("ask:{}", a.target_key()),
            None => format!("{}{}{}", kind_word(e.kind), e.at, kind_word(e.kind)),
        };
        let kind = match e.kind {
            BotEntryKind::Ask => {
                let ask = BotAsk::from_entry(e).unwrap_or_default();
                let (state, by, dismissed) = ask_state(e, &entries[i + 1..], entries);
                let picked = by.map(|b| &b.answers).filter(|a| !a.is_empty());
                let asked = ask.questions.iter().map(|q| crate::question_with(q, picked, false)).collect();
                let merged = ask.merge.as_ref().filter(|m| state == BotAskState::Answered && picked.is_some_and(|p| p.values().flatten().any(|l| *l == m.option))).map(|m| if m.queue { "Queued" } else { "Merged" }.to_string());
                let archived = ask.archive.as_ref().is_some_and(|a| state == BotAskState::Answered && picked.is_some_and(|p| p.values().flatten().any(|l| *l == a.option)));
                let came = by.filter(|_| merged.is_some() || archived).map(|b| b.text.trim().to_string()).filter(|t| !t.is_empty());
                BotLineKind::Ask { ask: ask_view(&ask, short, files), state, asked, dismissed, merged, came, archived }
            }
            BotEntryKind::Dismiss => continue,
            BotEntryKind::You => {
                let asked = e.reply_to.as_ref().and_then(|k| asks.get(k)).map(Vec::as_slice).unwrap_or_default();
                // What you said on a call, whose first words start a session told all of it.
                let text = crate::listening::said_on_call(&e.text).unwrap_or_else(|| e.text.clone());
                BotLineKind::You { text, at: e.at, answers: answer_lines(asked, &e.answers), ran: e.ran.as_ref().map(BotRan::from) }
            }
            BotEntryKind::TookOver => BotLineKind::TookOver { text: if e.text.trim().is_empty() { format!("Session {} took over", e.n) } else { e.text.clone() }, at: e.at },
            BotEntryKind::Reply | BotEntryKind::Post | BotEntryKind::Turn => {
                let post = e.kind == BotEntryKind::Post;
                BotLineKind::Said {
                    text: e.text.clone(),
                    about: about_text(&e.about),
                    at: e.at,
                    worked: e.from.filter(|_| !post).map(|from| (e.at - from).max(0)),
                    cause: Some(e.cause.clone()).filter(|c| e.kind == BotEntryKind::Turn && !c.trim().is_empty()),
                    failed: e.failed.then(|| if e.kind == BotEntryKind::Turn { "This turn ended in an error." } else { "Its turn ended in an error before it was done." }.to_string()),
                    session: if post { None } else { here(e) },
                    files: files.of(&e.session, e.at, [e.text.as_str()]),
                }
            }
        };
        out.push(BotLine { id, kind });
    }
    fold(&mut quiet, &mut out);
    fold_updates(&mut updates, &mut out);
    out
}

fn kind_word(k: BotEntryKind) -> &'static str {
    match k {
        BotEntryKind::You => "you",
        BotEntryKind::Reply => "reply",
        BotEntryKind::Post => "post",
        BotEntryKind::Turn => "turn",
        BotEntryKind::TookOver => "took-over",
        BotEntryKind::Ask => "ask",
        BotEntryKind::Dismiss => "dismiss",
    }
}

/// Words on one line, as a quiet turn's note shows them.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a post is about (`BotEntry::about`: keys, ids or links), as bare links its Markdown shows
/// (botConversation.ts `aboutText`): a session or a bot by its link, a web link as it is. A todo or
/// a schedule is left out, as the phone shows neither, and so is what's none of those.
pub(crate) fn about_text(about: &[String]) -> String {
    about
        .iter()
        .filter_map(|a| {
            let it = a.trim();
            let low = it.to_ascii_lowercase();
            if low.starts_with("codealong://session/") || low.starts_with("codealong://bot/") || low.starts_with("https://") || low.starts_with("http://") {
                return Some(it.to_string());
            }
            if md::is_session_key(it) {
                return Some(format!("codealong://session/{it}"));
            }
            md::bot_named_by(it).map(|name| format!("codealong://bot/{name}"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What you wrote that no reply has answered yet, as the engine counts it (botConversation.ts
/// `unanswered`): what you sent after the last a reply heard.
fn unanswered(entries: &[BotEntry]) -> impl Iterator<Item = &BotEntry> {
    let heard = entries.iter().filter_map(|e| e.heard).max().unwrap_or(i64::MIN);
    entries.iter().filter(move |e| e.kind == BotEntryKind::You && e.at > heard)
}

/// How long before what you wrote shows as its turn's prompt it may have been noted (voice.rs
/// `SLACK_MS`): it's noted as it's sent.
const SLACK_MS: i64 = 2_000;

/// Whether its session's turn now answers what you wrote (botConversation.ts `answersYou`): it's at
/// work, something you wrote is unanswered, and its turn began once the first of that was sent.
fn answers_you(entries: &[BotEntry], session: &SessionRow) -> bool {
    let Some(first) = unanswered(entries).next() else { return false };
    session.status == Status::Working && session.last_prompt_at >= first.at - SLACK_MS
}

/// A bot's conversation as its page shows it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotLines {
    /// Some of it has been read.
    pub loaded: bool,
    /// There's more before what's read.
    pub earlier: bool,
    pub lines: Vec<BotLine>,
    /// Its session at work, under the rows.
    pub working: Option<BotWorking>,
}

/// Its session at work, as the end of its conversation says it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotWorking {
    /// On what you wrote: its reply comes. Else on something else.
    pub answering: bool,
    /// The session, by its key here, where it's watched.
    pub session: String,
    /// When its turn began.
    pub since: i64,
}

/// What's read of its conversation with its last page read again (`tail`, as it's added to):
/// what was read before it kept, the tail in place of what it covers (botConversation.ts
/// `withTail`). A tail past what was read (more was added than a page since) is read alone.
fn with_tail(shown: Option<&BotConversation>, tail: BotConversation) -> BotConversation {
    match shown {
        Some(s) if tail.start >= s.start && (tail.start - s.start) as usize <= s.entries.len() => {
            let mut entries = s.entries[..(tail.start - s.start) as usize].to_vec();
            entries.extend(tail.entries);
            BotConversation { entries, start: s.start }
        }
        _ => tail,
    }
}

/// What's read with the page before it (`page`, read from `shown.start` back): ahead of it, when it
/// ends where what's read starts (botConversation.ts `withEarlier`).
fn with_earlier(shown: &BotConversation, page: BotConversation) -> BotConversation {
    if page.start as usize + page.entries.len() != shown.start as usize {
        return shown.clone();
    }
    let mut entries = page.entries;
    entries.extend(shown.entries.iter().cloned());
    BotConversation { entries, start: page.start }
}

/// What a bot's page has read of its conversation.
#[derive(Default)]
struct Shown {
    /// What its Mac's reads brought, and only that: where a page starts among its entries is
    /// counted from it.
    read: Option<BotConversation>,
    /// Reads of its last page asked for, and the last of them taken in: one that answers after a
    /// later one is behind it and goes.
    asked: u64,
    taken: u64,
    /// What was written here and no read has brought yet, each with the reads asked for by then:
    /// shown after what's read until a read that set out after it answers, which has it if its Mac
    /// does.
    written: Vec<(BotEntry, u64)>,
    /// The entries messages sent from here to its session were read back as, each that message's
    /// for good (`BotTalk::sends_in_record`).
    claimed: std::collections::HashSet<crate::sent::Place>,
}

/// Whether `a` and `b` are one entry: two dismissals in one millisecond, with no reason, are of
/// two asks where they reply to two. An ask is answered once, so your answer to one is the same
/// however it's told: what stands for a merge's here (`picked_here`) has this phone's clock and what its
/// Mac said of it, and its Mac's own the time and the words it kept.
fn same_entry(a: &BotEntry, b: &BotEntry) -> bool {
    let answers = |e: &BotEntry| e.kind == BotEntryKind::You && e.reply_to.is_some() && !e.answers.is_empty();
    a.kind == b.kind && a.reply_to == b.reply_to && ((a.at == b.at && a.text == b.text) || (answers(a) && answers(b)))
}

impl Shown {
    /// A read of its last page sets out: its number among them.
    fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// Its last page, as the `asked`th read brought it: taken in unless a later read was.
    fn take(&mut self, asked: u64, tail: BotConversation) {
        if asked <= self.taken {
            return;
        }
        self.taken = asked;
        let read = with_tail(self.read.as_ref(), tail);
        // A read that set out after it was written answers for it: its Mac has it or it's gone.
        self.written.retain(|(e, by)| !read.entries.iter().any(|r| same_entry(r, e)) && asked <= *by);
        self.read = Some(read);
    }

    /// The entry its Mac wrote for what you wrote here, until a read brings it (`shown`).
    fn wrote(&mut self, entry: BotEntry) {
        let read = self.read.as_ref().is_some_and(|r| r.entries.iter().any(|e| same_entry(e, &entry)));
        if !read && !self.written.iter().any(|(e, _)| same_entry(e, &entry)) {
            self.written.push((entry, self.asked));
        }
    }

    /// What its page shows: what was read, then what was written here that no read has brought,
    /// once each.
    fn shown(&self) -> Option<BotConversation> {
        let mut out = self.read.clone()?;
        let more: Vec<BotEntry> = self.written.iter().map(|(e, _)| e).filter(|e| !out.entries.iter().any(|r| same_entry(r, e))).cloned().collect();
        out.entries.extend(more);
        Some(out)
    }
}

/// A bot's conversation, read from its Mac and kept while the app runs, so its page opens with what
/// was read; and what you write to it.
#[derive(uniffi::Object)]
pub struct BotTalk {
    client: Client,
    /// Its Mac, by its short id.
    device: String,
    /// Its id there.
    id: String,
    shown: Mutex<Shown>,
    /// The files what it said names, and which of them are there (`find_named`).
    looks: Mutex<named::Looks>,
}

#[uniffi::export]
impl BotTalk {
    /// Reads its last page again, as it's added to (`BotRow::said`): what was read before it kept.
    pub fn read(&self) -> Result<(), CoreError> {
        let asked = self.shown.lock().unwrap_or_else(|e| e.into_inner()).ask();
        let tail = self.client.bot_conversation(&self.device, &self.id, None, 0).map_err(|e| self.refused(e))?;
        self.shown.lock().unwrap_or_else(|e| e.into_inner()).take(asked, tail);
        Ok(())
    }

    /// Reads the page before what's read, ahead of it.
    pub fn read_earlier(&self) -> Result<(), CoreError> {
        let Some(start) = self.shown.lock().unwrap_or_else(|e| e.into_inner()).read.as_ref().map(|r| r.start).filter(|s| *s > 0) else {
            return Ok(());
        };
        let page = self.client.bot_conversation(&self.device, &self.id, Some(start), 0).map_err(|e| self.refused(e))?;
        let mut st = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(read) = &st.read {
            st.read = Some(with_earlier(read, page));
        }
        Ok(())
    }

    /// Its conversation as read, as its page draws it, and its session at work now. Its open asks
    /// are over its box, whether or not what's read has them (`Core::session_bot_ask`).
    pub fn lines(&self) -> BotLines {
        let read = self.shown.lock().unwrap_or_else(|e| e.into_inner()).shown();
        let entries = read.as_ref().map(|r| r.entries.as_slice()).unwrap_or_default();
        let looks = self.looks.lock().unwrap_or_else(|e| e.into_inner());
        let home = self.home();
        let files = SaidFiles { looks: Some(&looks), home: home.as_deref(), ..SaidFiles::on(&self.build()) };
        let working = self.client.with_feeds(|feeds| {
            let (d, card) = feeds.iter().find(|(d, _)| d.short == self.device).and_then(|(d, r)| Some((d, r.bots.iter().find(|b| b.id == self.id)?)))?;
            let key = remote_key(&d.short, card.session.as_deref().filter(|k| !k.is_empty())?);
            // Every session's row: a bot's can be in a worktree the list leaves out.
            let row = crate::session_rows(feeds, true).into_iter().find(|r| r.key == key)?;
            (row.status == Status::Working).then(|| BotWorking { answering: answers_you(entries, &row), since: row.last_prompt_at, session: key })
        });
        let current = self.client.with_feeds(|feeds| {
            let card = feeds.iter().find(|(d, _)| d.short == self.device)?.1.bots.iter().find(|b| b.id == self.id)?;
            Some((card.n, card.session.clone().or_else(|| card.kept.clone())?))
        });
        BotLines { loaded: read.is_some(), earlier: read.as_ref().is_some_and(|r| r.start > 0), lines: bot_lines(entries, &self.device, current.as_ref().map(|(n, k)| (*n, k.as_str())), files), working }
    }

    /// Asks its Mac which of the files it names, in what's read of its conversation and in its open
    /// asks, are there, as a session's page asks of its replies (`Conversation::find_named`), and says
    /// whether more of them are than were: `lines` links to them then. A Mac before 0.62, which looks
    /// for them where they aren't, isn't asked.
    pub fn find_named(&self) -> bool {
        if !SaidFiles::on(&self.build()).finds {
            return false;
        }
        let read = self.shown.lock().unwrap_or_else(|e| e.into_inner()).shown().map(|r| r.entries).unwrap_or_default();
        let asks: Vec<BotAsk> = self.client.with_feeds(|feeds| feeds.iter().find(|(d, _)| d.short == self.device)?.1.bots.iter().find(|b| b.id == self.id).map(|b| asks_of(b).to_vec())).unwrap_or_default();
        let home = self.home();
        let said = said_with_files(&read, &asks);
        named::look_up(
            &self.looks,
            || {
                let mut looks = self.looks.lock().unwrap_or_else(|e| e.into_inner());
                for (at, texts) in &said {
                    looks.read(said_at(*at), texts.iter().map(|t| t.len()).sum(), || named_by_a_bot(texts, home.as_deref()));
                }
                looks.due(said.iter().map(|(at, _)| said_at(*at)), std::time::Instant::now())
            },
            |files| {
                let asked = serde_json::to_value(params::FileStat { key: format!("bot:{}", self.id), files }).ok()?;
                serde_json::from_value(self.client.ask(&self.device, api::SESSION_FILE_STAT, asked, crate::ACT_WAIT).ok()?).ok()
            },
        )
    }

    /// Writes `text` to it, as yours: straight to its session where that takes it now
    /// (`BotRow::writes_to`), else its session gets it once it can, or a session starts for it. Says
    /// where it went, or that it may not have got there (`SendOutcome::uncertain`), and shows it in the
    /// conversation at once, or once its Mac notes it there.
    pub fn send(&self, text: String) -> Result<SendOutcome, CoreError> {
        let to = self.client.with_feeds(|feeds| bot_rows(feeds, &crate::session_rows(feeds, true)).into_iter().find(|b| b.id == self.id && split_remote(&b.key).is_some_and(|(d, _)| d == self.device)));
        if let Some((name, key)) = to.and_then(|b| Some((b.name, b.writes_to?))) {
            let (_, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
            let sent = SendOutcome::from(self.client.send(&self.device, own, &text, false)?);
            return Ok(if sent.message.is_empty() { SendOutcome { message: format!("Sent to {name}."), ..sent } } else { sent });
        }
        let sent = self.client.bot_send(&self.device, &self.id, &text).map_err(|e| self.refused_to(e, "write to bots from here"))?;
        self.wrote(sent.entry);
        Ok(SendOutcome { message: sent.message, queued: None, uncertain: false, to_bot: false })
    }

    /// Which of the messages sent from here to its session what's read of its conversation has now, or
    /// went on past without (`sent::read_back_by_bot`): they're no longer shown as on their way.
    pub fn sends_in_record(&self, sends: Vec<SentAt>) -> Vec<String> {
        let mut st = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        let Some(read) = &st.read else { return Vec::new() };
        let found = crate::sent::read_back_by_bot(sends, &read.entries, &st.claimed);
        st.claimed.extend(found.iter().filter_map(|(_, step)| *step));
        found.into_iter().map(|(id, _)| id).collect()
    }

    /// Pauses it, so that only what you write wakes it (on a Mac before 0.71, only its schedules are
    /// skipped), or resumes it. Says what it did, as its Mac's windows say it.
    pub fn pause(&self, paused: bool) -> Result<String, CoreError> {
        let to = if paused { "pause bots from here" } else { "resume bots from here" };
        Ok(self.client.bot_pause(&self.device, &self.id, paused).map_err(|e| self.refused_to(e, to))?.message)
    }

    /// Starts its session afresh: a new one takes over now, going on from its notes; or, with none,
    /// wakes it. Says what it did.
    pub fn fresh(&self) -> Result<String, CoreError> {
        Ok(self.client.bot_fresh(&self.device, &self.id).map_err(|e| self.refused_to(e, "start bots afresh from here"))?.message)
    }

    /// Answers its ask `ask` (`BotAskView::key`, asked at `at`) with `picks`, a choice or words of
    /// your own for each of its questions; its Mac refuses one that leaves a question out, and an
    /// answer to an ask answered or dismissed since. A Mac from before asks took answers by
    /// question takes the words alone.
    pub fn answer(&self, ask: String, at: i64, picks: Vec<BotPick>) -> Result<BotAnswered, CoreError> {
        let picks: Vec<BotPick> = picks.into_iter().map(|p| BotPick { picks: p.picks.into_iter().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect(), ..p }).filter(|p| !p.picks.is_empty()).collect();
        let params = params::BotAnswer {
            bot: self.id.clone(),
            at,
            text: answer_text(&picks),
            ask_id: ask_id_of(&ask).map(str::to_string),
            answers: picks.into_iter().map(|p| (p.question, p.picks)).collect(),
        };
        let said = self.client.ask(&self.device, api::BOT_ANSWER, serde_json::to_value(params).unwrap_or_default(), crate::ACT_WAIT).map_err(|e| self.refused_to(e, "answer bots from here"))?;
        let sent: api::BotSent = serde_json::from_value(said).map_err(|e| CoreError::Failed(e.to_string()))?;
        let answered = sent.entry.text.clone();
        self.wrote(sent.entry);
        Ok(BotAnswered { message: sent.message, answered })
    }

    /// Dismisses its ask `ask` (`BotAskView::key`, asked at `at`), as Dismiss on it in its Mac's
    /// windows does: it closes in its conversation, and the bot is told quietly to drop it. Its Mac
    /// refuses one answered or dismissed since. Says what it did, and shows it closed at once.
    pub fn dismiss(&self, ask: String, at: i64) -> Result<String, CoreError> {
        let changed = self.client.bot_dismiss(&self.device, &self.id, ask_id_of(&ask), at, "").map_err(|e| self.refused_to(e, "dismiss bots' asks from here"))?;
        self.wrote(dismissed_here(&ask, crate::now_ms()));
        Ok(changed.message)
    }

    /// Archives the sessions `keys` (their keys here) of those its ask `ask` (`BotAskView::key`) offers,
    /// at your tap on that choice's own button: its Mac looks at each again, archives those still idle
    /// and unchanged, and answers the ask with what came of it, which this says too. Refused where none
    /// could be, the ask left open.
    pub fn archive(&self, ask: String, keys: Vec<String>) -> Result<String, CoreError> {
        let asked = self.open_ask(&ask);
        let own: Vec<String> = keys.iter().filter_map(|k| split_remote(k)).filter(|(short, _)| *short == self.device).map(|(_, key)| key.to_string()).collect();
        let changed = self.client.bot_ask_archive(&self.device, &self.id, &ask, &own).map_err(|e| self.refused_to(e, "archive what bots offer from here"))?;
        let option = asked.as_ref().and_then(|a| a.archive.as_ref()).map(|a| a.option.clone());
        self.wrote(picked_here(&ask, asked.as_ref(), option, &changed.message, crate::now_ms()));
        Ok(changed.message)
    }

    /// Merges the PR its ask `ask` (`BotAskView::key`) offers, or puts it in its merge queue, at your tap on
    /// that choice's own button: its Mac asks GitHub again where the PR stands and merges it, as you, only
    /// at the commit the card shows (`head`), with its reviews and required checks as GitHub needs them.
    /// Says what came of it. Refused, with why, where it can't, the ask left open.
    pub fn merge(&self, ask: String, head: String) -> Result<String, CoreError> {
        let asked = self.open_ask(&ask);
        let changed = self.client.bot_ask_merge(&self.device, &self.id, &ask, &head).map_err(|e| self.refused_to(e, "merge what bots ask about from here"))?;
        let option = asked.as_ref().and_then(|a| a.merge.as_ref()).map(|m| m.option.clone());
        self.wrote(picked_here(&ask, asked.as_ref(), option, &changed.message, crate::now_ms()));
        Ok(changed.message)
    }
}

/// The id its Mac knows an ask by, from its key here (`BotAsk::target_key`): none for one from
/// before asks had ids, which goes by when it was asked.
fn ask_id_of(key: &str) -> Option<&str> {
    (!key.is_empty() && !key.starts_with("at:")).then_some(key)
}

impl BotTalk {
    /// Its open ask `ask` as its Mac last sent it, read before what closes it.
    fn open_ask(&self, ask: &str) -> Option<BotAsk> {
        self.client.with_feeds(|feeds| {
            let card = feeds.iter().find(|(d, _)| d.short == self.device)?.1.bots.iter().find(|b| b.id == self.id)?;
            asks_of(card).iter().find(|a| a.target_key() == ask).cloned()
        })
    }
}

/// What stands for your answer in the conversation once a tap on the button of a choice of its own
/// (`option`) has archived or merged what the ask `key` offered (the main repo's archive.rs
/// `record_answer`, merge.rs `kept`), until a read brings its Mac's own.
fn picked_here(key: &str, asked: Option<&BotAsk>, option: Option<String>, said: &str, at: i64) -> BotEntry {
    let picked = asked.and_then(|a| a.questions.first()).zip(option).map(|(q, option)| (q.question.clone(), vec![option]));
    BotEntry { kind: BotEntryKind::You, at, text: said.into(), reply_to: Some(key.into()), answers: picked.into_iter().collect(), ..BotEntry::default() }
}

/// What its Mac writes in the conversation when you dismiss the ask `key` there (voice.rs
/// `dismissed_in`, no session's, no reason), at `at` as this phone's clock has it: the answer
/// doesn't carry the entry, and the next read brings its own.
fn dismissed_here(key: &str, at: i64) -> BotEntry {
    BotEntry { kind: BotEntryKind::Dismiss, at, reply_to: Some(key.into()), ..BotEntry::default() }
}

/// What a bot said that its files are found in, by when it said it, the newest first: what's read of
/// its conversation (`read`) that it said on the Mac it's on, and its open `asks`. Two things said in
/// one millisecond are asked about together, as its Mac finds them.
fn said_with_files(read: &[BotEntry], asks: &[BotAsk]) -> Vec<(i64, Vec<String>)> {
    let mut said: std::collections::BTreeMap<i64, Vec<String>> = Default::default();
    let mut add = |session: &str, at: i64, texts: Vec<String>| {
        if said_here(session) {
            let all = said.entry(at).or_default();
            all.extend(texts.into_iter().filter(|t| !t.is_empty()).filter(|t| !all.contains(t)).collect::<Vec<_>>());
        }
    };
    // Not of a turn that said nothing to you, whose line has no links: its Mac would read its bot's
    // whole conversation again for each.
    for e in read.iter().filter(|e| !is_quiet(e) && !matches!(e.kind, BotEntryKind::You | BotEntryKind::Dismiss | BotEntryKind::TookOver)) {
        match BotAsk::from_entry(e) {
            Some(a) => add(&e.session, e.at, ask_texts(&a).map(str::to_string).collect()),
            None => add(&e.session, e.at, vec![e.text.clone()]),
        }
    }
    for a in asks {
        add(&a.session, a.at, ask_texts(a).map(str::to_string).collect());
    }
    said.into_iter().rev().filter(|(_, texts)| !texts.is_empty()).collect()
}

/// The files a bot's words name (`texts`, each on its own): those they link by a full path, which a
/// session's Mac says itself and nobody says of a bot's, and those they only name.
fn named_by_a_bot(texts: &[String], home: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in texts.iter().flat_map(|t| named::linked_in(t, home).into_iter().chain(named::names_in(t))) {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

impl BotTalk {
    /// The build its Mac is on, as it last said.
    fn build(&self) -> String {
        self.client.with_feeds(|feeds| feeds.iter().find(|(d, _)| d.short == self.device).map(|(d, _)| d.app.clone())).unwrap_or_default()
    }

    /// The home folder on its Mac, where that's known.
    fn home(&self) -> Option<String> {
        self.client.with_feeds(|feeds| feeds.iter().find(|(d, _)| d.short == self.device).and_then(|(_, r)| home_on(r)).map(str::to_string))
    }

    /// What was written here, at the end of what's read, until its last page is read again: a read
    /// asked for before, answering after, is behind it and goes.
    fn wrote(&self, entry: BotEntry) {
        self.shown.lock().unwrap_or_else(|e| e.into_inner()).wrote(entry);
    }

    fn refused(&self, e: String) -> CoreError {
        self.refused_to(e, "read bots' conversations here")
    }

    fn refused_to(&self, e: String, to: &str) -> CoreError {
        CoreError::Failed(older_mac(e, &self.client, &self.device, to))
    }
}

/// What leads the list under `project` (empty for all): the bots whose faces lead it
/// (`bots_in`), and the orchestrators' and bots' sessions listed in rows under them
/// (`orchestrator_sessions`), but for those of bots that aren't active whose faces are there,
/// which stand for them (`band_has`).
pub(crate) fn listed(feeds: &Feeds, project: &str) -> (Vec<BotRow>, Vec<SessionRow>) {
    let leads = crate::lists::orchestrator_sessions(&crate::unarchived_rows(feeds), project);
    // Every session's rows are read only where a Mac shares its bots.
    if feeds.iter().all(|(_, r)| r.bots.is_empty()) {
        return (Vec::new(), leads);
    }
    let bots = bots_in(bot_rows(feeds, &crate::session_rows(feeds, true)), &leads, project);
    let rows = leads.into_iter().filter(|r| !band_has(&bots, r)).collect();
    (bots, rows)
}

/// What leads the list under a project: the bots' faces, and the sessions in rows under them.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotLeads {
    pub bots: Vec<BotRow>,
    pub rows: Vec<SessionRow>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct BotPage {
    pub projects: Vec<String>,
    pub bots: Vec<BotRow>,
    pub rows: Vec<SessionRow>,
}

/// The Bots page opens each bot itself, even when its session is active. An older Mac
/// shares only the session, so keep that row as the way in.
fn bots_page(bots: Vec<BotRow>, sessions: &[SessionRow], project: &str) -> BotPage {
    // Include bots without a session, and the projects their sessions lead in.
    let projects = crate::project_list(bots.iter().map(|b| b.project.as_str()).chain(
        sessions.iter().filter(|r| !r.archived).flat_map(|r| {
            let current = crate::lists::bots_now(r).then_some(r.project.as_str());
            let watched = r.orchestrator.as_ref().and_then(|o| o.project.as_deref())
                .filter(|_| bots.iter().any(|b| b.session.as_ref() == Some(&r.key)));
            current.into_iter().chain(watched)
        })
    ).filter(|p| !p.is_empty()));
    let mut rows = crate::lists::orchestrator_sessions(sessions, project);
    let bots = bots_in(bots, &rows, project);
    rows.retain(|r| crate::lists::bots_now(r) && !bots.iter().any(|b| b.device == r.device && r.bot.as_ref().is_some_and(|bot| bot.id == b.id)));
    BotPage { projects, bots, rows }
}

#[uniffi::export]
impl Core {
    /// What leads the list under `project` (empty for all), worked out once (`listed`): the bots'
    /// faces, and the orchestrators' and bots' sessions in rows under them.
    pub fn bot_leads(&self, project: String) -> BotLeads {
        let (bots, rows) = self.client.with_feeds(|feeds| listed(feeds, &project));
        BotLeads { bots, rows }
    }

    pub fn bot_list(&self, project: String) -> BotPage {
        self.client.with_feeds(|feeds| {
            let bots = if feeds.iter().all(|(_, r)| r.bots.is_empty()) { vec![] } else { bot_rows(feeds, &crate::session_rows(feeds, true)) };
            bots_page(bots, &crate::all_rows(feeds), &project)
        })
    }

    /// The bot whose key here this is (`BotRow::key`), or that a link to one or its handle names
    /// (`bot_named`): among the bots of the Mac `on` (`DeviceRow::key`), or every Mac's without it.
    pub fn bot(&self, key: String, on: Option<String>) -> Option<BotRow> {
        let all = self.client.with_feeds(|feeds| bot_rows(feeds, &crate::session_rows(feeds, true)));
        bot_named(&all, &key, on.as_deref()).cloned()
    }

    /// What waits for the bot whose id is `bot` (`BotRow::waits`), on the Mac of session `page`, the one
    /// it keeps going: what's sent to the bot isn't in that session yet, which its page says.
    pub fn session_bot_waits(&self, page: String, bot: String) -> Option<String> {
        self.client.with_feeds(|feeds| {
            let (short, _) = split_remote(&page)?;
            let (mac, replica) = feeds.iter().find(|(d, _)| d.short == short)?;
            let card = replica.bots.iter().find(|b| b.id == bot && b.waiting > 0)?;
            let row = crate::session_rows(feeds, true).into_iter().find(|r| r.key == page);
            waits_words(card, row.as_ref(), crate::builds_since(&mac.app, PAUSES_BOT_SINCE))
        })
    }

    /// The asks to you still open of the bot whose id is `bot`, on the Mac of session `page` (its key
    /// here), for over that session's box: asked only for the session its bot keeps going
    /// (`BotOf::current`), as the Mac shows a bot's asks over its session's box alone, found by the
    /// bot's id as the Mac finds it, whichever key the session has now. Or of the bot whose own key
    /// `page` is, for over the box on its page, with a session or without. None without one.
    pub fn session_bot_ask(&self, page: String, bot: String) -> Option<BotAskOver> {
        let talk = split_remote(&page).and_then(|(short, _)| self.bot_talks.lock().unwrap_or_else(|e| e.into_inner()).get(&remote_key(short, &bot)).cloned());
        let read = talk.as_ref().and_then(|t| t.shown.lock().unwrap_or_else(|e| e.into_inner()).shown()).map(|r| r.entries).unwrap_or_default();
        let looks = talk.as_ref().map(|t| t.looks.lock().unwrap_or_else(|e| e.into_inner()));
        self.client.with_feeds(|feeds| ask_over(feeds, &page, &bot, looks.as_deref(), &read))
    }

    /// Every bot's asks still open, by their bots' keys and their own: what you've begun to answer
    /// of one that's closed since (answered on its Mac, or withdrawn) is let go.
    pub fn open_asks(&self) -> Vec<BotAskRef> {
        self.client.with_feeds(open_ask_refs)
    }

    /// The bot a link in the conversation of `page` (a session's key here) names, among the bots of
    /// that session's Mac alone, as its Mac reads it, whether or not the list has `page` now.
    pub fn bot_linked(&self, url: String, page: String) -> Option<BotRow> {
        let (short, _) = split_remote(&page)?;
        self.client.with_feeds(|feeds| {
            let device = feeds.iter().find(|(d, _)| d.short == short)?.0.key.clone();
            bot_named(&bot_rows(feeds, &crate::session_rows(feeds, true)), &url, Some(&device)).cloned()
        })
    }

    /// The conversation of the bot whose key here this is, kept while the app runs.
    pub fn bot_talk(&self, key: String) -> Result<std::sync::Arc<BotTalk>, CoreError> {
        let (device, id) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a bot on one of your Macs.".into()))?;
        let mut talks = self.bot_talks.lock().unwrap_or_else(|e| e.into_inner());
        Ok(talks.entry(key.clone()).or_insert_with(|| std::sync::Arc::new(BotTalk { client: self.client.clone(), device: device.to_string(), id: id.to_string(), shown: Mutex::default(), looks: Mutex::default() })).clone())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use codealong_peer::api::{BotAsk, BotStatusLine};

    fn entry(kind: BotEntryKind, at: i64, text: &str) -> BotEntry {
        BotEntry { kind, at, text: text.into(), ..BotEntry::default() }
    }

    fn kinds(lines: &[BotLine]) -> Vec<&'static str> {
        lines
            .iter()
            .map(|l| match &l.kind {
                BotLineKind::You { .. } => "you",
                BotLineKind::Said { .. } => "said",
                BotLineKind::Quiet { .. } => "quiet",
                BotLineKind::Ask { .. } => "ask",
                BotLineKind::TookOver { .. } => "took-over",
                BotLineKind::Updates { .. } => "updates",
                BotLineKind::Files { .. } => "files",
            })
            .collect()
    }

    /// What a bot shows and names is asked for by the bot and when it said it, as its Mac finds it
    /// (the main repo's actions/bots.rs `said_at`), of a Mac that does, and only what it said there.
    #[test]
    fn what_a_bot_shows_is_asked_for_by_when_it_said_it() {
        let q = |question: &str| api::Question { question: question.into(), header: None, options: Vec::new(), multi_select: false, form: None };
        let here = |kind, at, text: &str| BotEntry { session: "claude:atlas:s1".into(), ..entry(kind, at, text) };
        let choice = |label: &str, says: &str| api::Choice { label: label.into(), description: Some(says.into()), recommended: false, preview: None };
        let entries = [
            here(BotEntryKind::Turn, 5, "Looked in `notes/quiet.md`"),
            here(BotEntryKind::Post, 10, "The first cut: ![Old](/tmp/kestrel/old.png), as in `notes/plan.md`"),
            // The fence left open in its words doesn't take in its question.
            BotEntry { id: "ask-1".into(), questions: vec![api::Question { options: vec![choice("Light", "![Light](/tmp/kestrel/light.png)"), choice("Dark", "As it is")], ..q("Which one? ![Both](/tmp/kestrel/both.png)") }], ..here(BotEntryKind::Ask, 20, "Two looks: ![Hero](/tmp/kestrel/hero.png)\n```\n![no](/tmp/kestrel/fenced.png)") },
            BotEntry { session: "@m2:claude:atlas:s0".into(), ..entry(BotEntryKind::Reply, 40, "There: ![Then](/tmp/kestrel/elsewhere.png)") },
            here(BotEntryKind::You, 50, "Like ![this](/tmp/kestrel/yours.png)"),
        ];
        let files = |files: SaidFiles| {
            bot_lines(&entries, "m1", None, files)
                .into_iter()
                .map(|l| match l.kind {
                    BotLineKind::Said { files, .. } => files,
                    BotLineKind::Ask { ask, .. } => ask.files,
                    _ => Vec::new(),
                })
                .map(|files| files.into_iter().map(|f| (f.cursor, f.n, f.index, f.request("bot:b-1").path)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let at = |at: u64, path: &str| (at, api::BOT_SAID, named::place_of(path), path.to_string());
        let shown = [vec![], vec![at(10, "/tmp/kestrel/old.png")], vec![at(20, "/tmp/kestrel/hero.png"), at(20, "/tmp/kestrel/both.png"), at(20, "/tmp/kestrel/light.png")], vec![], vec![]];
        assert_eq!(files(SaidFiles::on("0.62.0")), shown);
        assert_eq!(files(SaidFiles::on("0.61.1")).concat(), [], "one from before looks in a session's record");

        // A choice's are its own.
        let BotLineKind::Ask { ask, .. } = &bot_lines(&entries, "m1", None, SaidFiles::on("0.62.0"))[2].kind else { panic!() };
        assert_eq!(ask.questions[0].options.iter().map(|o| o.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec!["light.png"], vec![]]);

        // What it names besides, once its Mac has said it's there.
        let said = said_with_files(&entries, &[BotAsk { at: 60, question: "Go on with `out/a.md`?".into(), session: "claude:atlas:s1".into(), ..Default::default() }]);
        assert_eq!(said.iter().map(|(at, texts)| (*at, texts.len())).collect::<Vec<_>>(), [(60, 1), (20, 4), (10, 1)], "the newest first, what it said here alone, and no turn that said nothing to you");
        assert_eq!(named_by_a_bot(&["[Report](~/kestrel/report.pdf) and `notes/plan.md`".into(), "`notes/plan.md`".into()], Some("/Users/me")), ["/Users/me/kestrel/report.pdf", "notes/plan.md"]);
        let looks = Mutex::new(named::Looks::default());
        let due = || {
            let mut looks = looks.lock().unwrap();
            looks.read(said_at(10), 1, || named_by_a_bot(&said[2].1, None));
            looks.due([said_at(10)], std::time::Instant::now())
        };
        let there = |files: Vec<api::FileAt>| Some(files.iter().map(|f| Some(api::FileEntry { path: format!("/w/shop/{}", f.path), kind: api::FileKind::File, ..Default::default() })).collect());
        assert!(named::look_up(&looks, due, there));
        let looks = looks.into_inner().unwrap();
        assert_eq!(files(SaidFiles { looks: Some(&looks), ..SaidFiles::on("0.62.0") })[1], [at(10, "/tmp/kestrel/old.png"), at(10, "notes/plan.md")]);
        assert_eq!(bot_address("@m1:b-1".into()), "@m1:bot:b-1");

        // A choice has what it links under home, and a picture it links to as well once.
        let says = "![Plot](/tmp/plot.png), [download](/tmp/plot.png), [report](~/report.pdf)";
        let mut looks = named::Looks::default();
        looks.read(said_at(70), 1, || named_by_a_bot(&[says.to_string()], Some("/Users/me")));
        let due = looks.due([said_at(70)], std::time::Instant::now());
        looks.hear(&due, due.iter().map(|f| Some(api::FileEntry { path: f.path.clone(), kind: api::FileKind::File, ..Default::default() })).collect());
        let of = SaidFiles { looks: Some(&looks), home: Some("/Users/me"), ..SaidFiles::on("0.62.0") };
        assert_eq!(of.named_in("claude:atlas:s1", 70, says).iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["/tmp/plot.png", "/Users/me/report.pdf"]);
    }

    /// An ask whose answer or dismissal names it is closed by it, though that sorts before it, as
    /// it can for a bot whose entries were written on two Macs' clocks.
    #[test]
    fn an_ask_is_closed_by_what_names_it_wherever_it_sorts() {
        let ask = BotEntry { kind: BotEntryKind::Ask, at: 10, id: "ask-a".into(), text: "Ship it?".into(), choices: vec!["Yes".into(), "No".into()], ..BotEntry::default() };
        let key = BotAsk::from_entry(&ask).unwrap().target_key();
        let dismissed = BotEntry { kind: BotEntryKind::Dismiss, at: 8, reply_to: Some(key.clone()), ..BotEntry::default() };
        let lines = bot_lines(&[ask.clone(), dismissed], "m1", None, SaidFiles::default());
        let BotLineKind::Ask { state, .. } = &lines.iter().find(|l| matches!(l.kind, BotLineKind::Ask { .. })).unwrap().kind else { panic!() };
        assert_eq!(*state, BotAskState::Dismissed);
        let answered = BotEntry { kind: BotEntryKind::You, at: 9, text: "Yes".into(), reply_to: Some(key), ..BotEntry::default() };
        let lines = bot_lines(&[ask, answered], "m1", None, SaidFiles::default());
        let BotLineKind::Ask { state, .. } = &lines.iter().find(|l| matches!(l.kind, BotLineKind::Ask { .. })).unwrap().kind else { panic!() };
        assert_eq!(*state, BotAskState::Answered);

        // What you answered says it by the ask's questions, in their order and by their headers.
        let q = |text: &str, header: &str| api::Question { question: text.into(), header: Some(header.into()), options: vec![], multi_select: false, form: None };
        let asked = BotEntry { kind: BotEntryKind::Ask, at: 20, id: "ask-b".into(), questions: vec![q("Which channel?", "Channel"), q("Ship today?", "Ship")], ..BotEntry::default() };
        let key = BotAsk::from_entry(&asked).unwrap().target_key();
        let picks = [("Ship today?", "Yes"), ("Which channel?", "Beta")].map(|(q, a)| (q.to_string(), vec![a.to_string()])).into_iter().collect();
        let answer = BotEntry { kind: BotEntryKind::You, at: 19, text: "- Channel: Beta\n- Ship: Yes".into(), reply_to: Some(key), answers: picks, ..BotEntry::default() };
        let lines = bot_lines(&[asked, answer], "m1", None, SaidFiles::default());
        let BotLineKind::You { answers, .. } = &lines.iter().find(|l| matches!(l.kind, BotLineKind::You { .. })).unwrap().kind else { panic!() };
        let said: Vec<(Option<&str>, &str)> = answers.iter().map(|a| (a.header.as_deref(), a.answer.as_str())).collect();
        assert_eq!(said, [(Some("Channel"), "Beta"), (Some("Ship"), "Yes")]);
    }

    /// As the Mac's botConversation.test.ts has it: what a bot said along a turn of yours shows in
    /// the order it was said, though its log has it after what you sent meanwhile; its answer to
    /// that shows whole under it, and the updates in a row fold into a line with the latest.
    #[test]
    fn updates_along_a_turn_fold_into_a_line_in_time_order() {
        let reply = |at: i64, text: &str, along: Option<BotAlong>| BotEntry { kind: BotEntryKind::Reply, at, text: text.into(), along, session: "claude:atlas:s1".into(), ..BotEntry::default() };
        let entries = vec![
            entry(BotEntryKind::You, 1, "Run the tests"),
            reply(3, "Running the unit tests first.\nThen the browser ones.", Some(BotAlong::Update)),
            // Written after what you sent at 5, though said before it.
            reply(4, "**Unit tests** pass.", Some(BotAlong::Update)),
            entry(BotEntryKind::You, 5, "ETA?"),
            reply(6, "About two minutes.", Some(BotAlong::Answer)),
            reply(7, "Browser tests started.", Some(BotAlong::Update)),
            BotEntry { from: Some(1), ..reply(9, "All green.", None) },
            // A quiet turn after updates is a line of its own.
            BotEntry { kind: BotEntryKind::Turn, at: 10, cause: "Weekday sweep".into(), ..BotEntry::default() },
        ];
        let mut logged = entries.clone();
        logged.swap(2, 3);
        let lines = bot_lines(&logged, "m1", None, SaidFiles::default());
        assert_eq!(kinds(&lines), ["you", "updates", "you", "said", "updates", "said", "quiet"]);
        let BotLineKind::Updates { count, latest, at, updates } = &lines[1].kind else { panic!() };
        assert_eq!((count.as_str(), latest.as_str(), *at), ("2 updates", "**Unit tests** pass.", 4));
        assert_eq!(updates[0].text, "Running the unit tests first.\nThen the browser ones.");
        assert_eq!(updates[0].session.as_deref(), Some("@m1:claude:atlas:s1"));
        assert_eq!(lines[1].id, "u3");
        let BotLineKind::Said { text, .. } = &lines[3].kind else { panic!() };
        assert_eq!(text, "About two minutes.");
        let BotLineKind::Updates { count, latest, .. } = &lines[4].kind else { panic!() };
        assert_eq!((count.as_str(), latest.as_str()), ("1 update", "Browser tests started."));
    }

    /// As the Mac's botConversation.test.ts has it: quiet turns in a row fold into one line, a turn
    /// that failed or posted shows, and a reply with no words is quiet.
    #[test]
    fn quiet_turns_in_a_row_are_one_line_and_what_says_something_shows() {
        let turn = |at: i64, cause: &str| BotEntry { kind: BotEntryKind::Turn, at, cause: cause.into(), text: "Checked the  queue.\nNothing new.".into(), session: "claude:atlas:s1".into(), ..BotEntry::default() };
        let entries = vec![
            entry(BotEntryKind::You, 1, "Look at the deploy"),
            BotEntry { kind: BotEntryKind::Reply, at: 3, text: "It's green.".into(), session: "claude:atlas:s1".into(), from: Some(2), ..BotEntry::default() },
            turn(5, "Weekday sweep"),
            turn(6, ""),
            BotEntry { kind: BotEntryKind::Reply, at: 7, ..BotEntry::default() },
            BotEntry { failed: true, ..turn(8, "Nightly") },
            BotEntry { kind: BotEntryKind::Post, at: 9, text: "PR #7 waits on you.".into(), about: vec!["claude:atlas:s2".into(), "t-0a1b2c3d4".into(), "https://github.com/acme/web/pull/7".into()], from: Some(1), ..BotEntry::default() },
            BotEntry { kind: BotEntryKind::TookOver, at: 10, n: 3, ..BotEntry::default() },
        ];
        let lines = bot_lines(&entries, "m1", None, SaidFiles::default());
        assert_eq!(kinds(&lines), ["you", "said", "quiet", "said", "said", "took-over"]);
        let BotLineKind::Said { worked, session, cause, failed, .. } = &lines[1].kind else { panic!() };
        assert_eq!((*worked, session.as_deref(), cause, failed), (Some(1), Some("@m1:claude:atlas:s1"), &None, &None));
        let BotLineKind::Quiet { count, what, at, turns } = &lines[2].kind else { panic!() };
        assert_eq!((count.as_str(), what.as_str(), *at), ("3 quiet turns", "Weekday sweep and 2 more", 7));
        assert_eq!(turns[0].text, "Checked the queue. Nothing new.");
        assert_eq!(turns[1].cause, None);
        assert_eq!(lines[2].id, "q5");
        let BotLineKind::Said { cause, failed, .. } = &lines[3].kind else { panic!() };
        assert_eq!((cause.as_deref(), failed.as_deref()), (Some("Nightly"), Some("This turn ended in an error.")));
        // A post isn't a turn: it took no time, and has no turn to show in its session.
        let BotLineKind::Said { worked, session, about, .. } = &lines[4].kind else { panic!() };
        assert_eq!((*worked, session), (None, &None));
        assert_eq!(about, "codealong://session/claude:atlas:s2 https://github.com/acme/web/pull/7");
        let BotLineKind::TookOver { text, .. } = &lines[5].kind else { panic!() };
        assert_eq!(text, "Session 3 took over");
        // One quiet turn alone says what woke it, or that something did.
        let BotLineKind::Quiet { count, what, .. } = &bot_lines(&[turn(1, "")], "m1", None, SaidFiles::default())[0].kind else { panic!() };
        assert_eq!((count.as_str(), what.as_str()), ("1 quiet turn", "Something else"));
    }

    /// A command you ran for its session is the command and what it printed, as its Mac reads it
    /// back; what a Mac from before sends, or you wrote yourself, is as you wrote it.
    #[test]
    fn a_command_you_ran_for_a_bots_session_shows_what_it_printed() {
        let report = "[Codealong \u{b7} user ran in terminal \u{b7} exit 1]\n\n```\nnpm test\n```";
        let sent = |ran: serde_json::Value| serde_json::from_value::<BotEntry>(serde_json::json!({ "kind": "you", "at": 4, "text": report, "ran": ran })).unwrap();
        let ran = |e: BotEntry| match bot_lines(&[e], "m1", None, SaidFiles::default()).pop().unwrap().kind {
            BotLineKind::You { ran, .. } => ran,
            _ => panic!(),
        };
        let failed = sent(serde_json::json!({ "command": "npm test", "shell": true, "cwd": "/Users/me/projects/atlas", "output": "FAIL auth.test.ts", "note": "Exited with status 1", "failed": true }));
        assert_eq!(ran(failed), Some(BotRan { command: "npm test".into(), output: Some("FAIL auth.test.ts".into()), note: Some("Exited with status 1".into()), failed: true }));
        // One that went well says nothing of how it ended.
        assert_eq!(ran(sent(serde_json::json!({ "command": "git status", "output": "clean" }))), Some(BotRan { command: "git status".into(), output: Some("clean".into()), note: None, failed: false }));
        assert_eq!(ran(entry(BotEntryKind::You, 4, report)), None);
    }

    /// Each ask's state, what its questions show you picked (each question's picks and own words
    /// joined, none where nothing was), and its dismissal's sentence.
    fn ask_states(lines: &[BotLine]) -> Vec<(BotAskState, Option<String>, Option<String>)> {
        lines
            .iter()
            .filter_map(|l| match &l.kind {
                BotLineKind::Ask { state, asked, dismissed, .. } => {
                    let picks: Vec<String> = asked.iter().filter(|q| q.answered).map(|q| [q.picked.clone(), q.own.clone()].concat().join(", ")).collect();
                    Some((*state, (!picks.is_empty()).then(|| picks.join(" / ")), dismissed.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// What each of your rows says: its answers a line each where it has them, else its words.
    fn yours(lines: &[BotLine]) -> Vec<String> {
        lines
            .iter()
            .filter_map(|l| match &l.kind {
                BotLineKind::You { text, answers, .. } if answers.is_empty() => Some(text.clone()),
                BotLineKind::You { answers, .. } => Some(answers.iter().map(|a| format!("{}: {}", a.header.as_deref().unwrap_or(&a.question), a.answer)).collect::<Vec<_>>().join(" | ")),
                _ => None,
            })
            .collect()
    }

    /// An ask from before asks had ids is answered by the first you wrote after it, or superseded
    /// by the next such ask, and is never folded, nor ends a quiet run without starting its own row.
    #[test]
    fn a_question_takes_what_you_wrote_next_or_gives_way_to_the_next() {
        let ask = |at: i64, q: &str| BotEntry { kind: BotEntryKind::Ask, at, text: q.into(), choices: vec!["Now".into(), "Later".into()], ..BotEntry::default() };
        let entries = vec![ask(1, "Rotate the key?"), ask(2, "Rotate it today?"), BotEntry { kind: BotEntryKind::Turn, at: 3, ..BotEntry::default() }, entry(BotEntryKind::You, 4, "Now"), ask(5, "Merge it?")];
        let lines = bot_lines(&entries, "m1", None, SaidFiles::default());
        assert_eq!(kinds(&lines), ["ask", "ask", "quiet", "you", "ask"]);
        // Answered in words alone, it picked nothing: what you wrote is its own row.
        assert_eq!(ask_states(&lines), [(BotAskState::Superseded, None, None), (BotAskState::Answered, None, None), (BotAskState::Open, None, None)]);
        assert_eq!(yours(&lines), ["Now"]);
        // Its questions go with each, for the line it folds to: an open one's too, which folds once
        // its bot is gone from its Mac.
        let asked = |l: &BotLine| match &l.kind {
            BotLineKind::Ask { asked, .. } => asked.len(),
            _ => panic!(),
        };
        assert_eq!((asked(&lines[0]), asked(&lines[1]), asked(&lines[4])), (1, 1, 1));
        let BotLineKind::Ask { ask, .. } = &lines[0].kind else { panic!() };
        assert_eq!((ask.key.as_str(), ask.headline.as_str()), ("at:1", "Rotate the key?"));
        assert_eq!(ask.questions.len(), 1);
        assert_eq!(ask.questions[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Now", "Later"]);
    }

    /// Files a bot put in front of you are a card where it did, above its reply about them and out of the
    /// line its quiet turns and its updates fold into (botConversation.ts `botRows`), asked for by the
    /// entry that has them; those it put there on another Mac are only named.
    #[test]
    fn files_a_bot_put_in_front_of_you_are_a_card_where_it_did() {
        let here = |kind, at, text: &str| BotEntry { session: "claude:atlas:s1".into(), ..entry(kind, at, text) };
        let handed = |at, files: &[&str]| vec![BotHanded { at, sent: api::SentFiles { files: files.iter().map(|f| f.to_string()).collect(), caption: Some("The tour".into()) } }];
        let entries = [
            entry(BotEntryKind::You, 10, "Show me the tour"),
            BotEntry { handed: handed(20, &["/w/tour.html", "/w/hero.png", "/w/tour.html"]), ..here(BotEntryKind::Reply, 30, "It's open above.") },
            BotEntry { cause: "Weekday sweep".into(), ..here(BotEntryKind::Turn, 40, "All quiet") },
            BotEntry { cause: "Weekday sweep".into(), handed: handed(50, &["/w/report.pdf"]), ..here(BotEntryKind::Turn, 60, "Drew the report") },
            BotEntry { along: Some(BotAlong::Update), handed: handed(70, &["/w/draft.md"]), ..here(BotEntryKind::Reply, 80, "A first draft") },
            BotEntry { session: "@m2:claude:atlas:s0".into(), handed: handed(90, &["/w/then/old.png"]), ..entry(BotEntryKind::Reply, 100, "As it was") },
        ];
        let lines = bot_lines(&entries, "m1", None, SaidFiles::on("0.66.0"));
        assert_eq!(kinds(&lines), ["you", "files", "said", "quiet", "files", "quiet", "files", "updates", "files", "said"]);
        let card = |i: usize| match &lines[i].kind {
            BotLineKind::Files { caption, files, elsewhere, at, alone, cause, session } => {
                assert_eq!(caption.as_deref(), Some("The tour"));
                (files.iter().map(|f| (f.request("bot:b-1").path, f.cursor, f.n)).collect::<Vec<_>>(), elsewhere.clone(), *at, *alone, cause.clone(), session.is_some())
            }
            _ => panic!(),
        };
        let file = |path: &str, at: u64| (path.to_string(), at, api::BOT_SAID);
        // Asked for by its reply, which is under it and says when.
        assert_eq!(card(1), (vec![file("/w/tour.html", 30), file("/w/hero.png", 30)], vec![], 20, false, None, true));
        assert_eq!(card(4), (vec![file("/w/report.pdf", 60)], vec![], 50, true, Some("Weekday sweep".into()), true));
        assert_eq!((card(6).2, card(6).3), (70, true));
        assert_eq!(card(8), (vec![], vec!["old.png".into()], 90, false, None, true));
        assert_eq!(lines.iter().map(|l| l.id.as_str()).collect::<std::collections::HashSet<_>>().len(), lines.len(), "each is its own row");
    }

    /// A bot's ask that offers to archive idle sessions shows that choice apart, with how each session is
    /// now, and says what a tap does with those left checked (botArchive.ts).
    #[test]
    fn a_choice_that_archives_says_which_sessions_still_can_be() {
        use codealong_peer::bots::{AskArchive, AskArchiveSession};
        use codealong_peer::model::{Harness, Session, Status as S};
        let options = ["Archive ready sessions", "Keep open"].map(|l| api::Choice { label: l.into(), description: None, recommended: false, preview: None }).to_vec();
        let offered = |key: &str, title: &str, worktree| AskArchiveSession { key: key.into(), title: title.into(), reason: "Merged".into(), at: 100, worktree };
        let raw = BotAsk::from_entry(&BotEntry {
            id: "ask-a".into(),
            questions: vec![api::Question { question: "Archive these?".into(), header: None, options, multi_select: false, form: None }],
            archive: Some(AskArchive { option: "Archive ready sessions".into(), sessions: vec![offered("claude:c:one", "Disk cleanup", true), offered("claude:c:two", "Smoke test", false), offered("claude:c:three", "", false), offered("claude:c:gone", "Gone", false)] }),
            ..entry(BotEntryKind::Ask, 200, "")
        })
        .unwrap();
        let one = |key: &str, f: &dyn Fn(&mut Session)| {
            let mut s = Session { key: format!("claude:c:{key}"), status: S::Idle, last_activity: 100, ..Session::new(Harness::Claude, "c", key) };
            f(&mut s);
            s
        };
        let replica = |two: &dyn Fn(&mut Session)| codealong_peer::feed::Replica { lanes: vec![codealong_peer::model::Lane { sessions: vec![one("one", &|_| {}), one("two", two), one("three", &|_| {})], ..codealong_peer::model::Lane::new("/w", "App", "app") }], ..Default::default() };
        let view = |two: &dyn Fn(&mut Session)| {
            let mut asks = vec![ask_view(&raw, "m1", SaidFiles::default())];
            stale_in(&mut asks, std::slice::from_ref(&raw), &replica(two));
            assert_eq!(asks[0].questions[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Keep open"]);
            asks[0].archive.clone().unwrap()
        };
        let card = view(&|_| {});
        assert_eq!((card.option.as_str(), card.does.as_str(), card.sessions[0].key.as_str(), card.sessions[2].title.as_str()), ("Archive ready sessions", "Archives 4 sessions", "@m1:claude:c:one", "claude:c:three"));
        assert!(card.sessions.iter().all(|s| s.stale.is_none()), "one its Mac doesn't list any more is that Mac's to say");
        let says = |c: &BotArchive, unchecked: &[&str]| bot_archive_says(c.clone(), unchecked.iter().map(|k| format!("@m1:claude:c:{k}")).collect());
        assert_eq!((says(&card, &[]).button.as_str(), says(&card, &["two"]).button.as_str(), says(&card, &["one", "two", "three", "gone"]).button.as_str()), ("Archive 4 sessions", "Archive 3 of 4 sessions", "Select sessions to archive"));
        assert_eq!(says(&card, &["two", "three"]).keys, ["@m1:claude:c:one", "@m1:claude:c:gone"]);
        assert_eq!(says(&card, &[]).terms, "At your tap, Codealong archives the checked sessions if each is still idle and unchanged. The worktree of \u{201c}Disk cleanup\u{201d} is removed only if nothing in it would be lost. Conversations stay on its Mac to unarchive.");
        assert!(!says(&card, &["one"]).terms.contains("worktree"), "none of those checked has one");
        // Each why it can't be, the first that holds.
        for (f, why) in [
            (&(|s: &mut Session| s.archived = true) as &dyn Fn(&mut Session), "Archived already"),
            (&|s| s.status = S::Working, "Working now"),
            (&|s| s.status = S::Needs, "Waiting on you"),
            (&|s| s.status = S::Unread, "Has an unread reply"),
            (&|s| s.background = Some("cargo build".into()), "Running a command"),
            (&|s| s.snoozed_until = Some(9), "Snoozed"),
            (&|s| s.queued_at = Some(9), "Has a queued message"),
            (&|s| s.last_activity = 101, "Active since it asked"),
        ] {
            let card = view(f);
            assert_eq!(card.sessions[1].stale.as_deref(), Some(why));
            assert_eq!(says(&card, &[]).button, "Archive 3 sessions");
        }
        // One alone is this session, and with none left the card says so in the button's place.
        let mut alone = BotArchive { sessions: vec![card.sessions[0].clone()], ..card.clone() };
        assert_eq!((says(&alone, &[]).button.as_str(), says(&alone, &[]).stale), ("Archive session", None));
        assert!(says(&alone, &[]).terms.starts_with("At your tap, Codealong archives this session if it\u{2019}s still idle and unchanged. Its worktree is removed only"));
        alone.sessions[0].stale = Some("Working now".into());
        assert_eq!((says(&alone, &[]).keys.len(), says(&alone, &[]).stale.as_deref()), (0, Some("Working now: nothing left to archive.")));
        // Answered by its tap, its line says so, until its Mac's own words come in the place of these.
        let asked = BotEntry { id: "ask-a".into(), questions: raw.questions.clone(), archive: raw.archive.clone(), ..entry(BotEntryKind::Ask, 200, "") };
        let archived = |e: BotEntry| match &bot_lines(&[asked.clone(), e], "m1", None, SaidFiles::default())[0].kind {
            BotLineKind::Ask { archived, state: BotAskState::Answered, came, .. } => (*archived, came.clone()),
            _ => panic!(),
        };
        assert_eq!(archived(picked_here("ask-a", Some(&raw), Some("Archive ready sessions".into()), "Archived 2 sessions (1 kept open).", 300)), (true, Some("Archived 2 sessions (1 kept open).".into())));
        assert_eq!(archived(BotEntry { reply_to: Some("ask-a".into()), answers: [("Archive these?".to_string(), vec!["Keep open".to_string()])].into(), ..entry(BotEntryKind::You, 300, "Keep open") }), (false, None));
    }

    /// What a bot's row in Queue says it wants: its open questions, the oldest ask's first, at work or
    /// between turns, unless something else has it wait on you (queueView.ts `queueWants`).
    #[test]
    fn a_bots_row_says_how_many_questions_wait_and_the_first() {
        use codealong_peer::model::{Harness, Raised, Session, SessionBot, Status as S};
        let q = |text: &str| api::Question { question: text.into(), header: None, options: Vec::new(), multi_select: false, form: None };
        let storage = BotAsk { title: "Storage".into(), questions: vec![q("Which disk?"), q("How much?")], ..Default::default() };
        let start = BotAsk { questions: vec![q("When to **start**?")], ..Default::default() };
        let cards = |asks: Vec<BotAsk>| vec![BotCard { id: "b-1".into(), asks, ..Default::default() }];
        let working = Session { status: S::Working, bot: Some(SessionBot { id: "b-1".into(), current: true, asked_at: Some(5), ..Default::default() }), ..Session::new(Harness::Claude, "c", "s") };
        assert_eq!(wants(&working, &cards(vec![storage.clone(), start.clone()])).as_deref(), Some("3 questions \u{b7} Storage"));
        assert_eq!(wants(&working, &cards(vec![start.clone()])).as_deref(), Some("When to start?"));
        assert_eq!(wants(&Session { status: S::Needs, asks: true, ..working.clone() }, &cards(vec![start.clone()])).as_deref(), Some("When to start?"));
        // A call to allow, a page or a snooze comes first, and answered it asks nothing.
        for s in [Session { status: S::Needs, ..working.clone() }, Session { paged: Some(Raised { at: 9, ..Default::default() }), ..working.clone() }, Session { snoozed_until: Some(9), ..working.clone() }] {
            assert_eq!(wants(&s, &cards(vec![start.clone()])), None);
        }
        assert_eq!(wants(&working, &cards(Vec::new())), None);
    }

    /// A bot's ask whose one question has a choice that merges a PR shows that choice apart, in
    /// Codealong's words, and never as a pick; once its click answered it, the ask's line says
    /// Merged, or Queued through a merge queue (botMerge.ts, BotAsk.tsx `PastBotAsk`).
    #[test]
    fn a_choice_that_merges_is_its_own_card_and_never_a_pick() {
        use codealong_peer::bots::AskMerge;
        use codealong_peer::pr::Method;
        let q = |text: &str| api::Question { question: text.into(), header: None, options: ["Merge now", "Wait"].map(|l| api::Choice { label: l.into(), description: Some("Squash and merge northwind/web#12".into()), recommended: false, preview: None }).to_vec(), multi_select: false, form: None };
        let merge = AskMerge { option: "Merge now".into(), repo: "northwind/web".into(), number: 12, title: "Add teams".into(), head: "1a2b3c4d5e6f".into(), method: Some(Method::Squash), ..AskMerge::default() };
        let ask = |qs: Vec<api::Question>, m: Option<AskMerge>| BotEntry { kind: BotEntryKind::Ask, at: 8, id: "ask-1".into(), questions: qs, merge: m, ..BotEntry::default() };
        let view = ask_view(&BotAsk::from_entry(&ask(vec![q("Merge #12?")], Some(merge.clone()))).unwrap(), "m1", SaidFiles::default());
        assert_eq!(view.questions[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Wait"]);
        let m = view.merge.expect("its merge");
        assert_eq!((m.option.as_str(), m.title.as_str(), m.what.as_str()), ("Merge now", "Add teams", "northwind/web#12 at 1a2b3c4 \u{b7} Squash and merge"));
        assert_eq!(m.terms, "At your tap, under your GitHub sign-in, if it\u{2019}s at that commit, still approved, and its required checks passed.");
        assert_eq!((m.button.as_str(), m.working.as_str(), m.there.as_str()), ("Squash and merge #12", "Merging\u{2026}", "Its Mac merges it: pick it in Codealong there."));
        // Through a queue, which picks the method, with no review asked of it.
        let queued = AskMerge { method: None, queue: true, no_review: true, title: String::new(), ..merge.clone() };
        let q2 = merge_view(&queued);
        assert_eq!((q2.title.as_str(), q2.what.as_str()), ("#12", "northwind/web#12 at 1a2b3c4 \u{b7} Through its merge queue"));
        assert_eq!((q2.button.as_str(), q2.working.as_str()), ("Add #12 to the merge queue", "Adding to the queue\u{2026}"));
        assert_eq!(q2.terms, "At your tap, under your GitHub sign-in, if it\u{2019}s at that commit, no review needed here, and its required checks passed; the queue runs them again.");
        // Asking more than one question, it isn't set apart, as the Mac's tray has it.
        let two = ask_view(&BotAsk::from_entry(&ask(vec![q("Merge #12?"), q("And #13?")], Some(merge.clone()))).unwrap(), "m1", SaidFiles::default());
        assert!(two.merge.is_none() && two.questions[0].options.len() == 2);
        // Answered by its click it says so on its line; answered otherwise, it doesn't.
        let you = |picked: &str| BotEntry { kind: BotEntryKind::You, at: 9, text: "Merged #12 as 9f8e7d6.".into(), reply_to: Some("ask-1".into()), answers: [("Merge #12?".to_string(), vec![picked.to_string()])].into(), ..BotEntry::default() };
        let merged = |m: AskMerge, picked: &str| match &bot_lines(&[ask(vec![q("Merge #12?")], Some(m)), you(picked)], "m1", None, SaidFiles::default())[0].kind {
            BotLineKind::Ask { merged, came, .. } => (merged.clone(), came.clone()),
            _ => panic!(),
        };
        // What its Mac said of the merge goes with it, for the line to open to.
        assert_eq!(merged(merge.clone(), "Merge now"), (Some("Merged".into()), Some("Merged #12 as 9f8e7d6.".into())));
        assert_eq!(merged(queued, "Merge now").0.as_deref(), Some("Queued"));
        assert_eq!(merged(merge.clone(), "Wait"), (None, None));
        // Its merge box says when it isn't to be picked any more: merged, closed, or moved on.
        let state = |state: &str, head: &str| crate::prs::MergeBox { state: state.into(), head: head.into(), ..crate::merge::tests::open_box() };
        assert_eq!(bot_merge_stale(m.clone(), state("OPEN", "1A2B3C4D5E6F")), None);
        assert_eq!(bot_merge_stale(m.clone(), state("OPEN", "")), None);
        assert_eq!(bot_merge_stale(m.clone(), state("MERGED", "1a2b3c4d5e6f")).as_deref(), Some("#12 has merged since it asked."));
        assert_eq!(bot_merge_stale(m.clone(), state("CLOSED", "1a2b3c4d5e6f")).as_deref(), Some("#12 was closed since it asked."));
        assert_eq!(bot_merge_stale(m, state("OPEN", "9f8e7d6c5b4a")).as_deref(), Some("#12 has moved on to 9f8e7d6 since it asked at 1a2b3c4."));
    }

    /// Asks with ids stay open together until what replies to each answers or dismisses it, as
    /// the Mac's `askState` has it: what you wrote otherwise answers none, an answer stays in the
    /// conversation as yours, right after its ask or not (ab497393), and what closes one without a
    /// word of yours shows on its line, never as a row.
    #[test]
    fn asks_with_ids_close_only_by_what_replies_to_them() {
        let q = |text: &str, labels: &[&str]| api::Question { question: text.into(), header: None, options: labels.iter().map(|l| api::Choice { label: l.to_string(), description: None, recommended: *l == "Yes", preview: None }).collect(), multi_select: false, form: None };
        let ask = |at: i64, id: &str, title: &str, qs: Vec<api::Question>| BotEntry { kind: BotEntryKind::Ask, at, id: id.into(), title: title.into(), questions: qs, ..BotEntry::default() };
        let you = |at: i64, text: &str, to: Option<&str>| BotEntry { kind: BotEntryKind::You, at, text: text.into(), reply_to: to.map(String::from), ..BotEntry::default() };
        let answering = |e: BotEntry, picks: &[(&str, &[&str])]| BotEntry { answers: picks.iter().map(|(q, a)| (q.to_string(), a.iter().map(|p| p.to_string()).collect())).collect(), ..e };
        let dismiss = |at: i64, to: &str, why: &str, session: &str| BotEntry { kind: BotEntryKind::Dismiss, at, text: why.into(), reply_to: Some(to.into()), session: session.into(), ..BotEntry::default() };
        let entries = vec![
            ask(1, "ask-a", "Release", vec![q("Ship today?", &["Yes", "No"]), q("Which channel?", &["Beta", "Stable"])]),
            ask(2, "ask-b", "", vec![q("Rotate the key?", &["Yes", "Later"])]),
            you(3, "Not now, still looking", None),
            answering(you(4, "- Ship today?: Yes\n- Which channel?: Beta", Some("ask-a")), &[("Ship today?", &["Yes"]), ("Which channel?", &["Beta", "Friday"])]),
            dismiss(5, "ask-b", "not needed", ""),
            ask(6, "ask-c", "", vec![q("Merge it?", &["Yes", "No"])]),
            you(7, "Yes", Some("ask-c")),
            ask(8, "ask-d", "", vec![q("Tag it?", &["Yes"])]),
            dismiss(9, "ask-d", "", "claude:atlas:s1"),
            ask(10, "ask-e", "", vec![q("Deploy?", &["Yes"])]),
        ];
        let lines = bot_lines(&entries, "m1", None, SaidFiles::default());
        assert_eq!(kinds(&lines), ["ask", "ask", "you", "you", "ask", "you", "ask", "ask"]);
        assert_eq!(
            ask_states(&lines),
            [
                (BotAskState::Answered, Some("Yes / Beta, Friday".into()), None),
                (BotAskState::Dismissed, None, Some("You dismissed it: not needed".into())),
                (BotAskState::Answered, None, None),
                (BotAskState::Dismissed, None, Some("It withdrew it.".into())),
                (BotAskState::Open, None, None),
            ]
        );
        // Picks it answers with go a question to a line; words alone, as they are.
        assert_eq!(yours(&lines), ["Not now, still looking", "Ship today?: Yes | Which channel?: Beta, Friday", "Yes"]);
        let BotLineKind::Ask { ask: first, .. } = &lines[0].kind else { panic!() };
        assert_eq!((first.key.as_str(), first.title.as_deref(), first.headline.as_str(), first.questions.len()), ("ask-a", Some("Release"), "Release", 2));
        // Two asks in one millisecond are two rows.
        let twins = bot_lines(&[ask(1, "ask-x", "", vec![q("One?", &[])]), ask(1, "ask-y", "", vec![q("Two?", &[])]), ask(1, "", "", vec![])], "m1", None, SaidFiles::default());
        assert_eq!(twins.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["ask:ask-x", "ask:ask-y", "ask:at:1"]);
        assert!(first.questions[0].options[0].recommended);
        assert!(!first.questions[0].options[1].recommended);
    }

    /// Your answer's lines go by the questions its ask asks, in their order and by their headers,
    /// then any it doesn't ask; an answer to an ask further back than what's read names each by
    /// its words (QuestionList.tsx `answeredOf`).
    #[test]
    fn an_answer_says_each_question_by_its_header() {
        let q = |text: &str, header: Option<&str>| api::Question { question: text.into(), header: header.map(String::from), options: vec![], multi_select: true, form: None };
        let asked = [q("Which regions?", Some("Regions")), q("Notes?", Some(" ")), q("When?", None)];
        let answers: std::collections::BTreeMap<String, Vec<String>> = [("When?", vec!["Today"]), ("Which regions?", vec!["eu", "us"]), ("Notes?", vec![]), ("Elsewhere?", vec!["No"])].into_iter().map(|(k, v)| (k.to_string(), v.into_iter().map(String::from).collect())).collect();
        let lines = answer_lines(&asked, &answers);
        let said: Vec<(Option<&str>, &str, &str)> = lines.iter().map(|l| (l.header.as_deref(), l.question.as_str(), l.answer.as_str())).collect();
        assert_eq!(said, [(Some("Regions"), "Which regions?", "eu, us"), (None, "When?", "Today"), (None, "Elsewhere?", "No")]);
        // Words of yours with a comma in them are yours whole, though a choice is among them.
        let days = api::Question { question: "Which days?".into(), header: None, options: vec![api::Choice { label: "Mon".into(), description: None, recommended: false, preview: None }], multi_select: true, form: None };
        let ask = BotEntry { kind: BotEntryKind::Ask, at: 1, id: "ask-d".into(), questions: vec![days], ..BotEntry::default() };
        let picks: std::collections::BTreeMap<String, Vec<String>> = [("Which days?".to_string(), vec!["before lunch, Mon".to_string()])].into_iter().collect();
        let answered = BotEntry { kind: BotEntryKind::You, at: 2, reply_to: Some("ask-d".into()), answers: picks, ..BotEntry::default() };
        let BotLineKind::Ask { asked, .. } = &bot_lines(&[ask, answered], "m1", None, SaidFiles::default())[0].kind else { panic!() };
        assert_eq!((asked[0].picked.clone(), asked[0].own.clone()), (Vec::<String>::new(), vec!["before lunch, Mon".to_string()]));
        let further = BotEntry { kind: BotEntryKind::You, at: 5, text: "- When?: Today".into(), reply_to: Some("ask-gone".into()), answers: [("When?".to_string(), vec!["Today".to_string()])].into_iter().collect(), ..BotEntry::default() };
        assert_eq!(yours(&bot_lines(&[further], "m1", None, SaidFiles::default())), ["When?: Today"]);
    }

    #[test]
    fn an_answer_says_itself_in_words_for_a_mac_from_before() {
        let pick = |q: &str, ps: &[&str]| BotPick { question: q.into(), picks: ps.iter().map(|p| p.to_string()).collect() };
        assert_eq!(answer_text(&[pick("Ship today?", &["Yes"])]), "Yes");
        assert_eq!(answer_text(&[pick("Which?", &["Beta", "Stable"])]), "Beta, Stable");
        assert_eq!(answer_text(&[pick("Ship today?", &["Yes"]), pick("Which channel?", &["Beta"])]), "- Ship today?: Yes\n- Which channel?: Beta");
    }

    /// An ask dismissed here goes to its Mac by its id, or by when it was asked for one from before
    /// asks had ids, and shows closed as yours at once, until a read that set out after it brings
    /// what its Mac wrote.
    #[test]
    fn an_ask_dismissed_here_closes_at_once_as_yours() {
        assert_eq!((ask_id_of("ask-7"), ask_id_of("at:7"), ask_id_of("")), (Some("ask-7"), None, None));
        let ask = |at: i64, id: &str| BotEntry { kind: BotEntryKind::Ask, at, id: id.into(), text: "Rotate the key?".into(), ..BotEntry::default() };
        let asked = vec![ask(1, ""), ask(2, "ask-b")];
        let mut shown = Shown { read: Some(BotConversation { entries: asked.clone(), start: 0 }), ..Shown::default() };
        let states = |shown: &Shown| ask_states(&bot_lines(&shown.shown().unwrap().entries, "m1", None, SaidFiles::default()));
        assert_eq!(states(&shown), [(BotAskState::Open, None, None), (BotAskState::Open, None, None)]);
        // Two in one millisecond are two.
        shown.wrote(dismissed_here("ask-b", 30));
        shown.wrote(dismissed_here("at:1", 30));
        let closed = (BotAskState::Dismissed, None, Some("You dismissed it.".to_string()));
        assert_eq!(states(&shown), [closed.clone(), closed.clone()]);
        // Its Mac's own entry, at its own time, stands for the one by its key; one its Mac doesn't
        // have goes with the read that set out after it.
        let mac = BotEntry { kind: BotEntryKind::Dismiss, at: 29, reply_to: Some("ask-b".into()), ..BotEntry::default() };
        let n = shown.ask();
        shown.take(n, BotConversation { entries: [asked, vec![mac]].concat(), start: 0 });
        assert_eq!(shown.shown().unwrap().entries.iter().filter(|e| e.kind == BotEntryKind::Dismiss).count(), 1);
        assert_eq!(states(&shown), [(BotAskState::Open, None, None), closed]);
    }

    #[test]
    fn what_a_post_is_about_is_links_the_phone_opens() {
        let about: Vec<String> = ["claude:atlas:s1", "@m2:codex:work:t", "bot:triage", "b-0a1b2c3d", "s-0a1b2c3d", "acme/web#7", "codealong://bot/ops", "codealong://todo/t-1", " http://example.com/x "].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            about_text(&about),
            "codealong://session/claude:atlas:s1 codealong://session/@m2:codex:work:t codealong://bot/triage codealong://bot/b-0a1b2c3d codealong://bot/ops http://example.com/x"
        );
        assert_eq!(about_text(&[]), "");
    }

    /// Its last page read again keeps what was read before it, and the page before goes ahead of
    /// what's read only where it ends where that starts (botConversation.ts `withTail`,
    /// `withEarlier`).
    #[test]
    fn pages_read_join_what_was_read() {
        let page = |start: u32, ats: &[i64]| BotConversation { start, entries: ats.iter().map(|at| entry(BotEntryKind::You, *at, "")).collect() };
        let ats = |c: &BotConversation| c.entries.iter().map(|e| e.at).collect::<Vec<_>>();
        let shown = page(10, &[10, 11, 12]);
        // Added to: the tail starts inside what's read.
        let joined = with_tail(Some(&shown), page(11, &[11, 12, 13]));
        assert_eq!((joined.start, ats(&joined)), (10, vec![10, 11, 12, 13]));
        // Right after what's read, and past it.
        assert_eq!(ats(&with_tail(Some(&shown), page(13, &[13]))), [10, 11, 12, 13]);
        assert_eq!(ats(&with_tail(Some(&shown), page(20, &[20]))), [20]);
        // Before what's read (it was cut on its Mac): read alone.
        assert_eq!(ats(&with_tail(Some(&shown), page(5, &[5, 6]))), [5, 6]);
        assert_eq!(ats(&with_tail(None, page(3, &[3]))), [3]);
        let earlier = with_earlier(&shown, page(7, &[7, 8, 9]));
        assert_eq!((earlier.start, ats(&earlier)), (7, vec![7, 8, 9, 10, 11, 12]));
        assert_eq!(with_earlier(&shown, page(6, &[6, 7, 8])), shown);
    }

    #[test]
    fn its_session_answers_you_once_its_turn_began_after_you_wrote() {
        let mut s = crate::quick::tests::row("@m1:claude:atlas:s1", "Watch", Status::Working, 0);
        s.last_prompt_at = 9_000;
        let you = |at: i64| entry(BotEntryKind::You, at, "Go on");
        assert!(answers_you(&[you(10_000)], &s), "noted as it's sent, a moment before its turn began");
        assert!(!answers_you(&[you(12_000)], &s), "it's at work on something else; what you wrote waits");
        // A reply that heard it answered it.
        let heard = BotEntry { kind: BotEntryKind::Reply, at: 10_500, heard: Some(10_000), ..BotEntry::default() };
        assert!(!answers_you(&[you(10_000), heard], &s));
        s.status = Status::Idle;
        assert!(!answers_you(&[you(10_000)], &s));
    }

    pub(crate) fn device(short: &str, name: &str) -> codealong_peer::client::Device {
        codealong_peer::client::Device { key: format!("key-{short}"), short: short.into(), name: name.into(), online: true, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true }
    }

    #[test]
    fn a_macs_bots_are_rows_with_where_they_stand() {
        use codealong_peer::feed::Replica;
        let card = |id: &str, name: &str| BotCard { id: id.into(), slug: name.to_lowercase(), name: name.into(), ..BotCard::default() };
        let one = Replica {
            bots: vec![
                BotCard {
                    session: Some("claude:atlas:s1".into()),
                    kept: Some("claude:atlas:s1".into()),
                    n: 2,
                    status: Some(BotStatusLine { line: "2 PRs wait on you".into(), at: 5, session: "claude:atlas:s1".into() }),
                    emoji: Some("🛡️".into()),
                    project: Some("Northwind".into()),
                    ..card("b-1", "Watch")
                },
                BotCard { ask: Some(BotAsk { at: 7, question: "Merge it?".into(), choices: vec!["Yes".into()], ..BotAsk::default() }), session: Some("claude:atlas:s2".into()), ..card("b-2", "atlas") },
                BotCard { waiting: 2, ..card("b-3", "Kestrel") },
                BotCard {
                    schedules: 2,
                    since: Some(40),
                    past: vec![codealong_peer::api::BotPast { key: "claude:atlas:s0".into(), n: 1, from: 10, to: 40, ended: BotEnded::Stale }],
                    ..card("b-4", "Northwind")
                },
            ],
            ..Replica::default()
        };
        let other = Replica { bots: vec![BotCard { paused: true, ..card("b-1", "Watch") }], ..Replica::default() };
        let feeds = [(device("m1", "Studio"), &one), (device("m2", "Air"), &other)];
        let mut working = crate::quick::tests::row("@m1:claude:atlas:s1", "Watch", Status::Working, 0);
        working.device = "key-m1".into();
        working.mark = crate::Mark::Working;
        let rows = vec![working.clone(), crate::quick::tests::row("@m1:claude:atlas:s2", "atlas", Status::Idle, 0)];
        let bots = bot_rows(&feeds, &rows);
        let names: Vec<(&str, &str)> = bots.iter().map(|b| (b.name.as_str(), b.device_name.as_str())).collect();
        assert_eq!(names, [("atlas", "Studio"), ("Kestrel", "Studio"), ("Northwind", "Studio"), ("Watch", "Air"), ("Watch", "Studio")]);
        // Two Macs' bots of one name are told apart by their Macs.
        assert_eq!(bots.iter().map(|b| b.named_twice).collect::<Vec<_>>(), [false, false, false, true, true]);
        // Its earlier sessions, by their keys here, with why another took over; and with no
        // session, that its schedules wake it.
        let northwind = &bots[2];
        assert_eq!(northwind.past, [BotPastSession { key: "@m1:claude:atlas:s0".into(), n: 1, from: 10, to: 40, ended: "gone on long enough".into() }]);
        assert_eq!((northwind.since, northwind.schedules, northwind.stands.as_str()), (Some(40), 2, "No session · wakes when its schedules say"));
        // Its fresh start: Wake now with no session, Start afresh with one, none while one starts.
        assert_eq!(northwind.fresh.as_deref(), Some("Wake now"));
        assert_eq!(bots[4].fresh.as_deref(), Some("Start afresh"));
        let starting = Replica { bots: vec![BotCard { starting: true, ..card("b-5", "Atlas") }], ..Replica::default() };
        assert_eq!(bot_rows(&[(device("m1", "Studio"), &starting)], &[])[0].fresh, None);
        let watch = &bots[4];
        assert_eq!((watch.key.as_str(), watch.session.as_deref(), watch.standing, watch.stands.as_str()), ("@m1:b-1", Some("@m1:claude:atlas:s1"), Status::Working, "Working · session 2"));
        assert_eq!((watch.status.as_deref(), watch.status_at, watch.project.as_str()), (Some("2 PRs wait on you"), Some(5), "Northwind"));
        assert_eq!(watch.face.as_ref().and_then(|f| f.emoji.as_deref()), Some("🛡️"));
        let asks = &bots[0];
        assert_eq!((asks.standing, asks.stands.as_str()), (Status::Needs, "Asks you something"));
        assert_eq!(asks.asks.iter().map(|a| (a.at, a.headline.as_str(), a.key.as_str())).collect::<Vec<_>>(), [(7, "Merge it?", "at:7")]);
        assert_eq!((bots[1].standing, bots[1].stands.as_str()), (Status::Stopped, "No session · 2 messages wait"));
        assert_eq!(bots[3].stands, "Its schedules paused: what you write still starts a session");
        // A working bot's session is listed in a row under the faces; an idle one's isn't, its face
        // standing for it.
        assert!(!band_has(&bots, &working));
        let mut idle = working.clone();
        idle.status = Status::Idle;
        idle.mark = crate::Mark::Quiet;
        let still = bot_rows(&feeds, &[idle.clone()]);
        assert!(band_has(&still, &idle));
        // One hearing a meeting stays in a row between its turns, with a recording light on its
        // face, which its question to you and a turn you marked unread go ahead of.
        let hearing = |status: Status| SessionRow { status, mark: Mark::Hearing, listening: true, ..idle.clone() };
        let face = |r: SessionRow| bot_rows(&feeds, &[r])[4].clone();
        for status in [Status::Idle, Status::Working] {
            let b = face(hearing(status));
            assert_eq!((b.badge, b.stands.as_str()), (Some(Mark::Hearing), "Listening \u{b7} session 2"));
            assert!(!band_has(&[b], &hearing(status)));
        }
        assert_eq!(face(hearing(Status::Unread)).badge, Some(Mark::Unread));
        assert_eq!(face(SessionRow { mark: Mark::Needs, ..hearing(Status::Needs) }).badge, Some(Mark::Needs));
        assert_eq!((watch.badge, asks.badge, still[4].badge, bots[1].badge), (Some(Mark::Working), Some(Mark::Needs), None, None));
        // A helper of its that asks you something, or whose reply is yours to read, goes ahead of
        // the light, and one at work of an idle bot's keeps it in a row, as the Mac's faces go by
        // the helpers under them; a finished one says nothing.
        let helped = |of: SessionRow, status: Status, unattended: bool| {
            let h = SessionRow { unattended, helper_of: Some(of.key.clone()), bot: None, ..crate::quick::tests::row("h", "h", status, of.last_activity) };
            let under = SessionRow { helper_of: Some("h".into()), ..crate::quick::tests::row("i", "i", Status::Idle, of.last_activity) };
            let b = bot_rows(&feeds, &[of, h, under])[4].clone();
            (b.standing, b.badge)
        };
        assert_eq!(helped(hearing(Status::Idle), Status::Needs, true), (Status::Needs, Some(Mark::Needs)));
        assert_eq!(helped(hearing(Status::Idle), Status::Unread, false), (Status::Unread, Some(Mark::Unread)));
        assert_eq!(helped(hearing(Status::Idle), Status::Unread, true), (Status::Working, Some(Mark::Hearing)));
        assert_eq!(helped(hearing(Status::Idle), Status::Working, true), (Status::Working, Some(Mark::Hearing)));
        assert_eq!(helped(idle.clone(), Status::Working, true), (Status::Working, Some(Mark::Working)));
        assert_eq!(helped(idle.clone(), Status::Idle, true), (Status::Idle, None));
        // So does a run it started that asks for an approval, though it's listed on its own.
        let origin = crate::SessionOrigin { key: idle.key.clone(), title: None, words: String::new() };
        let run = SessionRow { headless: true, origin: Some(origin), ..crate::quick::tests::row("r", "r", Status::Needs, 1) };
        assert_eq!(bot_rows(&feeds, &[hearing(Status::Idle), run])[4].badge, Some(Mark::Needs));
        // Between sessions, its helpers are under the bot itself.
        let carried = |status: Status| SessionRow { unattended: true, helper_of: Some(bots[1].key.clone()), ..crate::quick::tests::row("c", "c", status, 1) };
        for (status, stands, says) in [(Status::Working, Status::Working, "No session · a helper is working"), (Status::Needs, Status::Needs, "No session · a helper needs you"), (Status::Idle, Status::Stopped, "No session · 2 messages wait")] {
            let b = bot_rows(&feeds, &[carried(status)])[1].clone();
            assert_eq!((b.standing, b.stands.as_str()), (stands, says));
        }
        // That goes before a schedule's time and a pause, which is said apart then, and before a
        // session starting where it waits on you.
        let mut between = one.clone();
        (between.bots[2].waiting, between.bots[2].next_at) = (0, Some(9));
        let of = |between: &Replica, rows: &[SessionRow]| {
            let b = bot_rows(&[(device("m1", "Studio"), between)], rows)[1].clone();
            (b.stands, b.wakes_at, b.paused_apart.is_some())
        };
        assert_eq!(of(&between, &[]), ("No session · its schedules wake it".into(), Some(9), false));
        assert_eq!(of(&between, &[carried(Status::Needs)]), ("No session · a helper needs you".into(), None, false));
        between.bots[2].paused = true;
        assert_eq!(of(&between, &[]), ("Its schedules paused: what you write still starts a session".into(), None, false));
        assert_eq!(of(&between, &[carried(Status::Working)]), ("No session · a helper is working".into(), None, true));
        (between.bots[2].paused, between.bots[2].starting) = (false, true);
        assert_eq!(of(&between, &[carried(Status::Working)]).0, "Its session is starting");
        assert_eq!(of(&between, &[carried(Status::Needs)]).0, "No session · a helper needs you");
        // One taking over from a session that's still there, too.
        between.bots[2].session = Some("claude:atlas:s3".into());
        let still_there = |status: Status| crate::quick::tests::row("@m1:claude:atlas:s3", "Kestrel", status, 1);
        assert_eq!(of(&between, &[SessionRow { mark: Mark::Unread, ..still_there(Status::Unread) }]).0, "Your turn");
        assert_eq!(of(&between, &[SessionRow { mark: Mark::Quiet, ..still_there(Status::Idle) }]).0, "Its session is starting");
        // One on a Mac that shares no bots isn't the band's.
        idle.device = "key-m3".into();
        assert!(!band_has(&still, &idle));
        // Paused on a Mac that holds what others send it, it says so: what waits until it's resumed, and
        // what writing to it does. One before pauses only its schedules, and says that.
        let paused = |app: &str, waiting: u32, row: Option<SessionRow>| {
            let mut bots = one.clone();
            let card = bots.bots.iter_mut().find(|b| b.id == "b-1").unwrap();
            (card.paused, card.waiting) = (true, waiting);
            let at = [(codealong_peer::client::Device { app: app.into(), ..device("m1", "Studio") }, &bots)];
            let b = bot_rows(&at, row.as_slice()).into_iter().find(|b| b.key == "@m1:b-1").unwrap();
            (b.stands, b.waits, b.paused_apart, b.pause)
        };
        let (held, skipped) = ("Paused: only what you write wakes it. Its schedules are skipped, and what others send it waits until it\u{2019}s resumed.", "Its schedules are paused: each run is skipped.");
        assert_eq!(paused("0.71.0", 0, None), ("Paused · writing to it starts a session".into(), None, None, "Resume bot".into()));
        assert_eq!(paused("0.71.0", 2, None), ("Paused · 2 messages wait".into(), Some("2 messages wait until it\u{2019}s resumed".into()), None, "Resume bot".into()));
        assert_eq!(paused("0.71.0", 1, Some(working.clone())), ("Working · session 2".into(), Some("Paused · 1 message waits".into()), Some(held.into()), "Resume bot".into()));
        // One starting for what you wrote takes it paused or not, so that isn't said to wait for more.
        let mut starting = one.clone();
        let card = starting.bots.iter_mut().find(|b| b.id == "b-1").unwrap();
        (card.paused, card.starting, card.waiting) = (true, true, 1);
        assert_eq!((waits_words(card, None, true), waits_words(card, None, false)), (Some("Paused · 1 message waits".into()), Some("1 message waits for its next session".into())));
        assert_eq!(paused("0.70.0", 1, Some(working.clone())), ("Working · session 2".into(), Some("1 message waits for its turn to end".into()), Some(skipped.into()), "Resume its schedules".into()));
        assert_eq!(paused("0.70.0", 0, None), ("Its schedules paused: what you write still starts a session".into(), None, None, "Resume its schedules".into()));
        let of_app = |app: &str| bot_rows(&[(codealong_peer::client::Device { app: app.into(), ..device("m1", "Studio") }, &one)], &[]).into_iter().find(|b| b.key == "@m1:b-1").unwrap().pause;
        assert_eq!((of_app("0.71.0"), of_app("0.70.0")), ("Pause bot".to_string(), "Pause its schedules".to_string()));
        // What you write goes straight to its session while that runs and sits at no prompt, from a Mac of
        // 0.50 or later; else to the bot, which says what waits with it, and what for.
        let takes = |app: &str, starting: bool, waiting: u32, row: Option<SessionRow>| {
            let mut bots = one.clone();
            let card = bots.bots.iter_mut().find(|b| b.id == "b-1").unwrap();
            (card.starting, card.waiting) = (starting, waiting);
            let at = [(codealong_peer::client::Device { app: app.into(), ..device("m1", "Studio") }, &bots)];
            let b = bot_rows(&at, row.as_slice()).into_iter().find(|b| b.key == "@m1:b-1").unwrap();
            (b.writes_to, b.waits)
        };
        let own = working.key.clone();
        let runs = |status: Status, at_a_prompt: bool| Some(SessionRow { live: true, at_a_prompt, ..crate::quick::tests::row(&own, "Watch", status, 1) });
        assert_eq!(takes("0.68.0", false, 7, runs(Status::Working, false)), (Some(own.clone()), Some("7 messages wait for its turn to end".into())));
        assert_eq!(takes("0.68.0", false, 0, runs(Status::Needs, false)), (Some(own.clone()), None));
        assert_eq!(takes("0.68.0", false, 1, runs(Status::Needs, true)), (None, Some("1 message waits for your answer in its session".into())));
        assert_eq!(takes("0.68.0", true, 1, runs(Status::Idle, false)), (None, Some("1 message waits for its next session".into())));
        assert_eq!(takes("0.68.0", false, 0, runs(Status::Idle, false).map(|r| SessionRow { live: false, ..r })).0, None);
        assert_eq!(takes("0.68.0", false, 0, None).0, None);
        assert_eq!(takes("0.49.0", false, 0, runs(Status::Working, false)).0, None);
        // What you wrote that its session holds shows on its page only from a Mac of 0.50 or
        // later, which keeps it out of the conversation till it goes (`yours_queued` leaves out
        // what isn't yours).
        let held = |id: &str| crate::HeldMessage { id: id.into(), at: 1, text: "And the logs".into(), words: None, not_yours: None };
        let mut holding = working.clone();
        holding.queued = vec![held("q1")];
        assert!(bot_rows(&feeds, &[holding.clone()])[4].queued.is_empty());
        let mut newer = device("m1", "Studio");
        newer.app = "0.50.0".into();
        let feeds = [(newer, &one), (device("m2", "Air"), &other)];
        assert_eq!(bot_rows(&feeds, &[holding])[4].queued.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["q1"]);
    }

    /// As the Mac's lineage.ts `botStarters`: a full session a bot started names the bot, found by
    /// the bot its starter's record names, the bot whose session that is now, or one that lists it
    /// among its earlier sessions; never a helper, a headless run, nor one of yours.
    #[test]
    fn a_full_session_a_bot_started_names_the_bot() {
        use codealong_peer::model::{Harness, Helper, OriginHow, Session, SessionBot, SessionOrigin};
        let from = |key: &str| Some(SessionOrigin { key: key.into(), how: OriginHow::Started });
        let session = |id: &str| Session::new(Harness::Claude, "claude", id);
        let cards = vec![
            BotCard { id: "b-1".into(), slug: "kestrel".into(), name: "Kestrel".into(), emoji: Some("🪶".into()), session: Some("claude:claude:now".into()), past: vec![codealong_peer::api::BotPast { key: "claude:claude:before".into(), n: 1, from: 1, to: 2, ended: BotEnded::Fresh }], ..BotCard::default() },
            BotCard { id: "b-2".into(), slug: "atlas".into(), ..BotCard::default() },
        ];
        let named = Session { bot: Some(SessionBot { id: "b-2".into(), slug: "atlas".into(), name: "Atlas".into(), current: false, n: 3, emoji: None, paused: false, asks_first: false, ..Default::default() }), ..session("named") };
        let yours = session("yours");
        let by_key: HashMap<&str, &Session> = [("claude:claude:named", &named), ("claude:claude:yours", &yours)].into_iter().collect();
        let of = |s: Session| started_by(&s, &by_key, &cards, "m1");
        // By the bot its starter's record names, whose name is its slug where it has none.
        let atlas = of(Session { origin: from("claude:claude:named"), ..session("a") }).expect("atlas");
        assert_eq!((atlas.bot.as_str(), atlas.name.as_str(), atlas.words.as_str(), atlas.face.is_none()), ("@m1:b-2", "atlas", "Started by atlas", true));
        // By the bot whose session it is now, though the board doesn't list that session here.
        let kestrel = of(Session { origin: from("claude:claude:now"), ..session("b") }).expect("kestrel");
        assert_eq!((kestrel.bot.as_str(), kestrel.words.as_str()), ("@m1:b-1", "Started by Kestrel"));
        assert_eq!(kestrel.face.and_then(|f| f.emoji), Some("🪶".into()));
        // By an earlier session of the bot's, which is archived and not always read.
        assert_eq!(of(Session { origin: from("claude:claude:before"), ..session("c") }).map(|b| b.bot), Some("@m1:b-1".into()));
        // Not a helper of the bot's, a headless run, a fork, one you started, nor one naming itself.
        assert_eq!(of(Session { origin: from("claude:claude:now"), helper: Some(Helper::default()), ..session("d") }), None);
        assert_eq!(of(Session { origin: from("claude:claude:now"), headless: true, ..session("e") }), None);
        assert_eq!(of(Session { origin: Some(SessionOrigin { key: "claude:claude:now".into(), how: OriginHow::Fork }), ..session("f") }), None);
        assert_eq!(of(Session { origin: from("claude:claude:yours"), ..session("g") }), None);
        assert_eq!(of(Session { origin: from("claude:claude:now"), ..session("now") }), None);
        // A Mac that shares no bots names none.
        assert_eq!(started_by(&Session { origin: from("claude:claude:named"), ..session("h") }, &by_key, &[], "m1"), None);
    }

    #[test]
    fn a_bots_address_names_it_and_a_sessions_key_none() {
        let address = bot_address("@mini:b-1".into());
        assert_eq!((address.as_str(), bot_at(address.clone()).as_deref()), ("@mini:bot:b-1", Some("@mini:b-1")));
        assert_eq!((bot_at("@mini:claude:claude:s1".into()), bot_at("claude:claude:s1".into())), (None, None));
    }

    #[test]
    fn a_bot_is_named_by_its_key_link_handle_or_name() {
        use codealong_peer::feed::Replica;
        let card = |id: &str, slug: &str, name: &str| BotCard { id: id.into(), slug: slug.into(), name: name.into(), ..BotCard::default() };
        let one = Replica { bots: vec![card("b-0a1b2c3d", "ops-watch", "Ops watch"), card("b-2", "triage", "Triage")], ..Replica::default() };
        let other = Replica { bots: vec![card("b-3", "triage", "Triage")], ..Replica::default() };
        let feeds = [(device("m1", "Studio"), &one), (device("m2", "Air"), &other)];
        let bots = bot_rows(&feeds, &[]);
        let named = |key: &str, on: Option<&str>| bot_named(&bots, key, on).map(|b| b.key.clone());
        assert_eq!(named("@m1:b-2", None).as_deref(), Some("@m1:b-2"));
        assert_eq!(named("codealong://bot/ops-watch", None).as_deref(), Some("@m1:b-0a1b2c3d"));
        assert_eq!(named("codealong://bot/b-0a1b2c3d/", None).as_deref(), Some("@m1:b-0a1b2c3d"));
        assert_eq!(named("bot:Ops-Watch", None).as_deref(), Some("@m1:b-0a1b2c3d"));
        assert_eq!(named("ops watch", None).as_deref(), Some("@m1:b-0a1b2c3d"));
        // A prefix of its slug or id, as the Mac reads one, when only it fits.
        assert_eq!(named("codealong://bot/ops", None).as_deref(), Some("@m1:b-0a1b2c3d"));
        assert_eq!(named("b-0a1b", None).as_deref(), Some("@m1:b-0a1b2c3d"));
        assert_eq!(named("bot:tri", None), None);
        assert_eq!(named("bot:tri", Some("key-m2")).as_deref(), Some("@m2:b-3"));
        // Two Macs' bots of one name: by the Mac whose conversation names it, else none.
        assert_eq!(named("bot:triage", None), None);
        assert_eq!(named("bot:triage", Some("key-m2")).as_deref(), Some("@m2:b-3"));
        assert_eq!(named("codealong://bot/ops-watch", Some("key-m2")), None);
        assert_eq!(named("bot:nobody", None), None);
    }

    /// What you wrote, as its Mac wrote it, shows once whichever comes first, it or a read that has
    /// it; a read that set out before it keeps it after what it brings, and the first read, with
    /// nothing read yet, has it after what it brings too.
    #[test]
    fn what_you_wrote_shows_once_whatever_the_order() {
        let page = |es: Vec<BotEntry>| BotConversation { start: 0, entries: es };
        let a = entry(BotEntryKind::Reply, 1, "Hello");
        let post = entry(BotEntryKind::Post, 3, "PR #7 waits on you.");
        let e = entry(BotEntryKind::You, 2, "Go on");
        let ats = |st: &Shown| st.shown().map(|r| r.entries.iter().map(|x| x.at).collect::<Vec<_>>()).unwrap_or_default();
        // Written while the first read is on its way, which doesn't have it yet.
        let mut st = Shown::default();
        let first = st.ask();
        st.wrote(e.clone());
        assert!(st.shown().is_none());
        st.take(first, page(vec![a.clone()]));
        assert_eq!(ats(&st), [1, 2]);
        // A read that has it, and a post after it, answers before it's acknowledged.
        let mut st = Shown::default();
        let n = st.ask();
        st.take(n, page(vec![a.clone()]));
        let n = st.ask();
        st.take(n, page(vec![a.clone(), e.clone(), post.clone()]));
        st.wrote(e.clone());
        assert_eq!(ats(&st), [1, 2, 3]);
        // Acknowledged before a read that set out before it answers: what that read brings stays,
        // with it after, until a read that set out after it has it.
        let mut st = Shown::default();
        let n = st.ask();
        st.take(n, page(vec![a.clone()]));
        let late = st.ask();
        st.wrote(e.clone());
        st.take(late, page(vec![a.clone(), post.clone()]));
        assert_eq!(ats(&st), [1, 3, 2]);
        let n = st.ask();
        st.take(n, page(vec![a.clone(), e.clone(), post.clone()]));
        assert_eq!(ats(&st), [1, 2, 3]);
        assert!(st.written.is_empty());
        // A merge's answer, read as its Mac kept it before its tap here is told: once, as kept.
        let picked = |at: i64, text: &str| BotEntry { reply_to: Some("ask-1".into()), answers: [("Merge #12?".to_string(), vec!["Merge now".to_string()])].into(), ..entry(BotEntryKind::You, at, text) };
        let mut st = Shown::default();
        let n = st.ask();
        st.take(n, page(vec![a.clone(), picked(2, "Codealong merged northwind/web#12 as 9f8e7d6, at your tap.")]));
        st.wrote(picked(5, "Merged #12 as 9f8e7d6."));
        assert_eq!(ats(&st), [1, 2]);
        // One to another ask is another.
        st.wrote(BotEntry { reply_to: Some("ask-2".into()), ..picked(6, "Merged #13 as 1a2b3c4.") });
        assert_eq!(ats(&st), [1, 2, 6]);
        // One its Mac's log doesn't have once a later read answers isn't kept on.
        let mut st = Shown::default();
        let n = st.ask();
        st.take(n, page(vec![a.clone()]));
        st.wrote(e.clone());
        let n = st.ask();
        st.take(n, page(vec![a.clone()]));
        assert_eq!(ats(&st), [1]);
        // What's shown of what was written isn't counted where a page starts: with entries 0 and 1
        // read and what you wrote (3) shown after them, a tail from 3 leaves its Mac's 2 unread, so
        // it's read alone, from 3, and 2 is the page before, not lost between them.
        let mut st = Shown::default();
        let n = st.ask();
        st.take(n, BotConversation { start: 0, entries: vec![entry(BotEntryKind::Reply, 0, ""), entry(BotEntryKind::Reply, 1, "")] });
        let you = entry(BotEntryKind::You, 3, "Go on");
        st.wrote(you.clone());
        assert_eq!(ats(&st), [0, 1, 3]);
        let n = st.ask();
        st.take(n, BotConversation { start: 3, entries: vec![you.clone(), entry(BotEntryKind::Reply, 4, "Done.")] });
        assert_eq!(ats(&st), [3, 4]);
        assert_eq!(st.read.as_ref().map(|r| r.start), Some(3));
        // A tail from right after what was read joins it.
        let mut st = Shown::default();
        let n = st.ask();
        st.take(n, BotConversation { start: 0, entries: vec![entry(BotEntryKind::Reply, 0, ""), entry(BotEntryKind::Reply, 1, "")] });
        st.wrote(you.clone());
        let n = st.ask();
        st.take(n, BotConversation { start: 2, entries: vec![entry(BotEntryKind::Post, 2, "Saw it."), you.clone()] });
        assert_eq!(ats(&st), [0, 1, 2, 3]);
    }

    /// A turn of the numbered session its bot keeps going opens that session as it is now, a copy
    /// moved or resumed under another key going on as the same session.
    #[test]
    fn a_turn_of_its_session_now_opens_it_under_its_key_now() {
        let turn = |n: u32, key: &str| BotEntry { kind: BotEntryKind::Reply, at: n as i64, text: "Done.".into(), session: key.into(), n, ..BotEntry::default() };
        let lines = bot_lines(&[turn(1, "claude:atlas:first"), turn(2, "claude:atlas:old")], "m1", Some((2, "claude:atlas:moved")), SaidFiles::default());
        let sessions: Vec<Option<String>> = lines.iter().map(|l| match &l.kind { BotLineKind::Said { session, .. } => session.clone(), _ => None }).collect();
        assert_eq!(sessions, [Some("@m1:claude:atlas:first".into()), Some("@m1:claude:atlas:moved".into())]);
        // One from before its bot moved to this Mac opens on the Mac it was on.
        let lines = bot_lines(&[turn(1, "@m2:claude:atlas:first")], "m1", Some((2, "claude:atlas:now")), SaidFiles::default());
        let BotLineKind::Said { session, .. } = &lines[0].kind else { panic!() };
        assert_eq!(session.as_deref(), Some("@m2:claude:atlas:first"));
        let card = BotCard { id: "b-1".into(), name: "Watch".into(), past: vec![codealong_peer::api::BotPast { key: "@m2:claude:atlas:first".into(), n: 1, from: 1, to: 2, ended: BotEnded::Done }], ..BotCard::default() };
        let replica = codealong_peer::feed::Replica { bots: vec![card], ..Default::default() };
        assert_eq!(bot_rows(&[(device("m1", "Studio"), &replica)], &[])[0].past[0].key, "@m2:claude:atlas:first");
    }

    /// A bot's question over its session's box is its card's, found by the bot's id on that
    /// session's Mac, whatever key the session has (one moved or archived too); none without a
    /// question, or for another Mac's bot.
    #[test]
    fn a_bots_question_over_its_box_is_its_cards() {
        use codealong_peer::feed::Replica;
        let asks = BotCard { id: "b-1".into(), name: "Watch".into(), ask: Some(BotAsk { at: 7, question: "Merge it?".into(), choices: vec!["Yes".into(), "Not yet".into()], ..BotAsk::default() }), ..BotCard::default() };
        let one = Replica { bots: vec![asks, BotCard { id: "b-2".into(), name: "Quiet".into(), ..BotCard::default() }], ..Replica::default() };
        let other = Replica::default();
        let feeds = [(device("m1", "Studio"), &one), (device("m2", "Air"), &other)];
        let over = ask_over(&feeds, "@m1:claude:atlas:moved", "b-1", None, &[]).unwrap();
        assert_eq!((over.key.as_str(), over.name.as_str(), over.device.as_str()), ("@m1:b-1", "Watch", "key-m1"));
        // The same on its own page, by the bot's key, which has no session here.
        assert_eq!(ask_over(&feeds, "@m1:b-1", "b-1", None, &[]).as_ref(), Some(&over));
        assert_eq!((over.asks[0].at, over.asks[0].headline.as_str(), over.asks[0].questions[0].options.len()), (7, "Merge it?", 2));
        // All its open asks, the oldest first, from a Mac that sends them all.
        let two = Replica { bots: vec![BotCard { id: "b-3".into(), asks: vec![BotAsk { id: "ask-1".into(), at: 1, question: "One?".into(), ..BotAsk::default() }, BotAsk { id: "ask-2".into(), at: 2, question: "Two?".into(), ..BotAsk::default() }], ask: Some(BotAsk { id: "ask-1".into(), at: 1, question: "One?".into(), ..BotAsk::default() }), ..BotCard::default() }], ..Replica::default() };
        let both = [(device("m1", "Studio"), &two)];
        assert_eq!(ask_over(&both, "@m1:k", "b-3", None, &[]).unwrap().asks.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["ask-1", "ask-2"]);
        // Less one its conversation, read since, has your answer to, and one it has dismissed.
        let asked = |id: &str, at: i64| BotEntry { id: id.into(), ..entry(BotEntryKind::Ask, at, "One?") };
        let reply = |kind: BotEntryKind, to: &str, at: i64| BotEntry { reply_to: Some(to.into()), ..entry(kind, at, "Yes") };
        let left = |read: &[BotEntry]| ask_over(&both, "@m1:k", "b-3", None, read).map(|o| o.asks.iter().map(|a| a.key.clone()).collect::<Vec<_>>());
        let mut read = vec![asked("ask-1", 1), asked("ask-2", 2), entry(BotEntryKind::You, 3, "How's it going?")];
        assert_eq!(left(&read), Some(vec!["ask-1".to_string(), "ask-2".to_string()]));
        read.push(reply(BotEntryKind::You, "ask-1", 4));
        assert_eq!(left(&read), Some(vec!["ask-2".to_string()]));
        // By the reply alone, where the ask is further back than what's read.
        assert_eq!(left(&read[3..]), Some(vec!["ask-2".to_string()]));
        read.push(reply(BotEntryKind::Dismiss, "ask-2", 5));
        assert_eq!(left(&read), None);
        assert_eq!(left(&read[4..]), Some(vec!["ask-1".to_string()]));
        assert_eq!(bot_rows(&both, &[])[0].stands, "Asks you 2 things");
        assert_eq!(open_ask_refs(&both), [BotAskRef { bot: "@m1:b-3".into(), ask: "ask-1".into() }, BotAskRef { bot: "@m1:b-3".into(), ask: "ask-2".into() }]);
        assert_eq!(ask_over(&feeds, "@m1:claude:atlas:s", "b-2", None, &[]), None);
        assert_eq!(ask_over(&feeds, "@m2:claude:atlas:s", "b-1", None, &[]), None);
        assert_eq!(ask_over(&feeds, "not-a-key", "b-1", None, &[]), None);
    }

    /// Its face says what its session's row draws (bots.ts `botBadge`), its question to you and its
    /// helpers waiting on you first.
    #[test]
    fn its_face_says_what_its_sessions_mark_says() {
        use crate::Mark;
        let b = BotCard { id: "b".into(), session: Some("k".into()), n: 2, ..BotCard::default() };
        let mut r = crate::quick::tests::row("@m1:k", "k", Status::Needs, 0);
        let marked = |r: &SessionRow, mark: Mark, helpers: bool| standing(&b, Some(&SessionRow { mark, ..r.clone() }), helpers, &[]);
        assert_eq!(marked(&r, Mark::Needs, false), Status::Needs);
        assert_eq!(marked(&r, Mark::Unread, false), Status::Unread);
        // Set aside on its side conversation, or waiting on what it left running: listed working.
        assert_eq!(marked(&r, Mark::Waiting, false), Status::Working);
        assert_eq!(marked(&r, Mark::Quiet, false), Status::Idle);
        // A reporting helper of its waits on you, though its own turn is over.
        assert_eq!(marked(&r, Mark::Quiet, true), Status::Needs);
        r.mark = Mark::Error;
        assert_eq!(stands(&b, standing(&b, Some(&r), false, &[]), Some(&r), true), "Stopped with an error · session 2");
        // Snoozed, it waits on nobody, its helpers neither, at work or not.
        r.snoozed = true;
        r.snoozed_until = Some(1);
        assert_eq!(marked(&r, Mark::Quiet, true), Status::Idle);
        let working = SessionRow { snoozed_until: None, ..r.clone() };
        assert_eq!(marked(&working, Mark::Working, true), Status::Working);
        r.status = Status::Stopped;
        assert_eq!(marked(&r, Mark::Quiet, false), Status::Stopped);
        assert_eq!(standing(&BotCard { starting: true, ..BotCard::default() }, None, false, &[]), Status::Working);
        assert_eq!(standing(&BotCard { ask: Some(BotAsk::default()), ..b.clone() }, Some(&r), false, &[]), Status::Needs);
    }

    #[test]
    fn bots_page_lists_each_bot_once_and_keeps_an_older_macs_session() {
        let replica = codealong_peer::feed::Replica { bots: vec![BotCard { id: "b-1".into(), name: "Watch".into(), ..BotCard::default() }], ..Default::default() };
        let bots = bot_rows(&[(device("m1", "Studio"), &replica)], &[]);
        let mut row = crate::quick::tests::row("@m1:claude:atlas:s1", "Watch", Status::Working, 0);
        row.device = "key-m1".into();
        let plain = row.clone();
        row.bot = Some(crate::BotOf { id: "b-1".into(), handle: "bot:watch".into(), name: "Watch".into(), current: true, session: "session 1".into(), asks_first: false, paused: None });
        let older = SessionRow { key: "@m2:claude:atlas:s1".into(), device: "key-m2".into(), ..row.clone() };
        let page = bots_page(bots.clone(), &[row, plain, older.clone()], "");
        assert_eq!(page.bots, bots);
        assert_eq!(page.rows, [older]);
    }

    /// An orchestrator's session lives among the chats while it keeps watch over a project: its face
    /// is listed under that project, where its session leads, and stands for its session there.
    #[test]
    fn a_bot_is_listed_where_its_session_leads() {
        use codealong_peer::feed::Replica;
        let one = Replica { bots: vec![BotCard { id: "b-1".into(), slug: "watch".into(), name: "Watch".into(), session: Some("claude:atlas:o1".into()), ..BotCard::default() }, BotCard { id: "b-2".into(), name: "Kestrel".into(), project: Some("Atlas".into()), ..BotCard::default() }], ..Replica::default() };
        let feeds = [(device("m1", "Studio"), &one)];
        let mut lead = crate::quick::tests::row("@m1:claude:atlas:o1", "Watch", Status::Idle, 0);
        lead.device = "key-m1".into();
        lead.project = "Elsewhere".into();
        let bots = bot_rows(&feeds, std::slice::from_ref(&lead));
        let page = bots_page(bots.clone(), &[], "Atlas");
        assert_eq!(page.projects, ["Atlas"]);
        assert_eq!(page.bots[0].id, "b-2");
        let keys = |bs: Vec<BotRow>| bs.into_iter().map(|b| b.key).collect::<Vec<_>>();
        assert_eq!(keys(bots_in(bots.clone(), std::slice::from_ref(&lead), "Northwind")), ["@m1:b-1"]);
        assert_eq!(keys(bots_in(bots.clone(), &[], "Northwind")), Vec::<String>::new());
        assert_eq!(keys(bots_in(bots.clone(), &[], "atlas")), ["@m1:b-2"]);
        assert_eq!(keys(bots_in(bots.clone(), &[], "")), ["@m1:b-2", "@m1:b-1"]);
        assert!(band_has(&bots, &lead));
    }
}
