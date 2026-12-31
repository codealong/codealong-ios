//! What a provider's safety filter blocking an agent's replies comes to, in words, as the Mac says
//! it since 0.68 (the main repo's blockedReplies.ts, SessionBlocker.tsx `BlockedBlocker`): the line
//! in the conversation where it happened (turns.rs), what's said of a session whose agent went on
//! after, and of one whose turn it ended.

use codealong_peer::api;
use codealong_peer::model::Session;

use crate::{model_name, Item, ItemKind, Status};

/// The first release whose Mac flags a session only for a turn its provider's safety filter ended:
/// one before flags one whose agent went on after a blocked reply too.
const ENDED_SINCE: (u32, u32, u32) = (0, 68, 0);

/// A reply its provider's safety filter blocked (`api::Item::blocked`).
#[derive(uniffi::Record, Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockedReply {
    /// The company whose filter it was ("Google"), where its Mac says.
    pub by: Option<String>,
    /// The model its harness switched it to after, by its id, where it did.
    pub switched_to: Option<String>,
}

impl From<&api::BlockedReply> for BlockedReply {
    fn from(b: &api::BlockedReply) -> BlockedReply {
        BlockedReply { by: b.by.clone(), switched_to: b.switched_to.clone() }
    }
}

/// That its provider's safety filter ended a session's last turn, and nothing has gone on since.
/// There's no Try again beside it: the same request would likely be blocked again.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BlockedTurn {
    /// Whose filter, and when, with a live time: "Blocked by Google’s safety filter · {ago:…}".
    pub title: String,
    /// All its provider said, as it said it.
    pub said: Option<String>,
    /// What to do instead, and what its Mac does no more.
    pub note: String,
}

/// That its provider's safety filter blocked replies since your last prompt which its agent went on
/// from by itself.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct BlockedReplies {
    /// "Reply blocked", "2 replies blocked".
    pub label: String,
    /// Whose filter, what its agent did then, and what that means for its answer.
    pub says: String,
}

/// How a blocked reply went: its agent tried again and went on, is still trying, or its turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    WentOn,
    Trying,
    Ended,
}

/// How the blocked reply at `at` went, by what came after it in its turn (`blockedEnd`). What's left
/// of a reply that was blocked too isn't its agent going on.
pub(crate) fn end_of(items: &[Item], at: usize, working: bool) -> End {
    for it in items.iter().skip(at + 1) {
        match it.kind {
            ItemKind::You | ItemKind::Brief | ItemKind::Codealong | ItemKind::Peer => return End::Ended,
            ItemKind::Agent | ItemKind::Tool if it.blocked.is_none() => return End::WentOn,
            ItemKind::Agent | ItemKind::Tool if it.failed => return End::Ended,
            _ => {}
        }
    }
    if working { End::Trying } else { End::Ended }
}

/// Whose filter it was, where that's known.
fn filter_of(by: Option<&str>, unknown: &str) -> String {
    match by.map(str::trim).filter(|b| !b.is_empty()) {
        Some(by) => format!("{by}\u{2019}s safety filter"),
        None => format!("{unknown} safety filter"),
    }
}

const THE_PROVIDERS: &str = "The provider\u{2019}s";

fn model(id: &str) -> String {
    model_name(id.to_string(), Vec::new())
}

/// The conversation's line for `times` replies blocked in a row, its agent switched to another model
/// after where its harness did that (`blockedWords`).
pub(crate) fn line(b: &BlockedReply, times: usize, end: End) -> String {
    let filter = filter_of(b.by.as_deref(), THE_PROVIDERS);
    let how = b.switched_to.as_deref().map(|to| format!("switched to {}", model(to)));
    let went = match (end, how) {
        // Its record leaves out the last of them, so they aren't counted.
        (End::Ended, _) if times > 1 => return format!("{filter} kept blocking its replies and ended the turn"),
        (End::Ended, _) => return format!("{filter} blocked a reply and ended the turn"),
        (End::Trying, Some(how)) => format!("{how}, trying again"),
        (End::Trying, None) => "trying again".into(),
        (End::WentOn, how) => format!("it {} and went on", how.as_deref().unwrap_or("tried again")),
    };
    let what = if times > 1 { format!("{times} replies") } else { "a reply".into() };
    format!("{filter} blocked {what} \u{b7} {went}")
}

/// That a safety filter ended its last turn, while it isn't working again (lanes.ts `endedBlocked`).
pub(crate) fn turn(s: &Session, status: Status) -> Option<BlockedTurn> {
    let b = s.blocked.as_ref().filter(|_| status != Status::Working)?;
    let when = if b.at > 0 { format!(" \u{b7} {{ago:{}}}", b.at) } else { String::new() };
    // One that went on as a copy takes nothing here, so there's nothing to ask in it.
    let instead = if s.moved_to.is_some() { "" } else { " Ask in other words, or start it on another provider." };
    Some(BlockedTurn {
        title: format!("Blocked by {}{when}", filter_of(b.by.as_deref(), "its provider\u{2019}s")),
        said: Some(b.said.trim().to_string()).filter(|w| !w.is_empty()),
        note: format!("Trying again would likely be blocked too.{instead} By default its Mac sends it nothing by itself now."),
    })
}

/// That replies were blocked in its latest turn and it went on (`blockedLabel`): not of one whose turn
/// a block ended, which is Flagged.
pub(crate) fn replies(s: &Session) -> Option<BlockedReplies> {
    let b = s.blocked_replies.as_ref().filter(|b| !s.flagged && b.times > 0)?;
    let what = if b.times > 1 { format!("{} replies", b.times) } else { "a reply".into() };
    let how = b.switched_to.as_deref().map_or_else(|| "tried again".to_string(), |to| format!("switched to {} to go on", model(to)));
    Some(BlockedReplies {
        label: if b.times > 1 { format!("{} replies blocked", b.times) } else { "Reply blocked".into() },
        says: format!("{} blocked {what} since your last prompt, and it {how}. Its answer may leave something out.", filter_of(b.by.as_deref(), THE_PROVIDERS)),
    })
}

/// What its being Flagged comes to, on a Mac of build `app`; none while what ended its last turn says
/// it (`turn`).
pub(crate) fn flagged(s: &Session, status: Status, app: &str) -> Option<String> {
    if !s.flagged || turn(s, status).is_some() {
        return None;
    }
    let what = if crate::builds_since(app, ENDED_SINCE) { "Its provider\u{2019}s safety filter ended a turn of this conversation" } else { "Its provider flagged a message in this conversation" };
    Some(format!("{what}, so by default its Mac sends it nothing by itself (Settings \u{203a} Automation there). You can still reply yourself."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model;

    fn by(by: &str, switched_to: Option<&str>) -> BlockedReply {
        BlockedReply { by: Some(by.into()), switched_to: switched_to.map(String::from) }
    }

    #[test]
    fn the_line_says_whose_filter_it_was_how_often_and_how_it_went() {
        let google = by("Google", None);
        assert_eq!(line(&google, 1, End::WentOn), "Google\u{2019}s safety filter blocked a reply \u{b7} it tried again and went on");
        assert_eq!(line(&google, 2, End::Trying), "Google\u{2019}s safety filter blocked 2 replies \u{b7} trying again");
        assert_eq!(line(&google, 1, End::Ended), "Google\u{2019}s safety filter blocked a reply and ended the turn");
        assert_eq!(line(&google, 4, End::Ended), "Google\u{2019}s safety filter kept blocking its replies and ended the turn");
        let switched = by("Anthropic", Some("claude-opus-4-8"));
        assert_eq!(line(&switched, 2, End::WentOn), "Anthropic\u{2019}s safety filter blocked 2 replies \u{b7} it switched to Opus 4.8 and went on");
        assert_eq!(line(&switched, 1, End::Trying), "Anthropic\u{2019}s safety filter blocked a reply \u{b7} switched to Opus 4.8, trying again");
        assert_eq!(line(&BlockedReply::default(), 1, End::WentOn), "The provider\u{2019}s safety filter blocked a reply \u{b7} it tried again and went on");
    }

    fn session(blocked: Option<model::Blocked>, times: u32, flagged: bool) -> Session {
        let blocked_replies = (times > 0).then(|| model::BlockedReplies { by: Some("Anthropic".into()), times, switched_to: Some("claude-opus-4-8".into()) });
        Session { blocked, blocked_replies, flagged, ..Session::new(model::Harness::Claude, "claude", "s1") }
    }

    /// A turn a block ended says so in its provider's words, once: its being Flagged says it from the
    /// next turn on, and a Mac before 0.68 flagged one that went on too.
    #[test]
    fn a_turn_a_filter_ended_says_so_till_the_next() {
        let said = "This request was blocked by Gemini's filters.";
        let s = session(Some(model::Blocked { at: 5, by: Some("Google".into()), said: format!(" {said}\n") }), 0, true);
        let t = turn(&s, Status::Error).unwrap();
        assert_eq!((t.title.as_str(), t.said.as_deref()), ("Blocked by Google\u{2019}s safety filter \u{b7} {ago:5}", Some(said)));
        assert_eq!(t.note, "Trying again would likely be blocked too. Ask in other words, or start it on another provider. By default its Mac sends it nothing by itself now.");
        assert_eq!((flagged(&s, Status::Error, "0.68.0"), replies(&s)), (None, None));
        assert_eq!(turn(&s, Status::Working), None);
        assert!(flagged(&s, Status::Working, "0.68.0").unwrap().starts_with("Its provider\u{2019}s safety filter ended a turn of this conversation, so"));
        assert!(flagged(&session(None, 0, true), Status::Idle, "0.67.0").unwrap().starts_with("Its provider flagged a message in this conversation, so"));
        assert_eq!(flagged(&session(None, 0, false), Status::Idle, "0.68.0"), None);
        let unnamed = session(Some(model::Blocked::default()), 0, true);
        assert_eq!(turn(&unnamed, Status::Error).map(|t| (t.title, t.said)), Some(("Blocked by its provider\u{2019}s safety filter".into(), None)));
        let copied = Session { moved_to: Some("s2".into()), ..s };
        assert!(!turn(&copied, Status::Error).unwrap().note.contains("Ask in other words"));
    }

    #[test]
    fn replies_blocked_that_it_went_on_from_are_said_quietly_until_flagged() {
        let r = replies(&session(None, 2, false)).unwrap();
        assert_eq!(r.label, "2 replies blocked");
        assert_eq!(r.says, "Anthropic\u{2019}s safety filter blocked 2 replies since your last prompt, and it switched to Opus 4.8 to go on. Its answer may leave something out.");
        assert_eq!(replies(&session(None, 1, false)).unwrap().label, "Reply blocked");
        assert_eq!((replies(&session(None, 1, true)), replies(&session(None, 0, false))), (None, None));
    }
}
