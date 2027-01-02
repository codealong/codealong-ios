//! Forks that open a copy, as the Mac's windows have them since 0.58 (the main repo's 9c4517965):
//! Fork on a session, and Fork from here on a reply or a prompt of yours in its conversation
//! (SessionThread.tsx `messageFork`, EditFrom.tsx `useMessageFork`, menus.ts `forkActions`). The
//! copy runs In Codealong on its Mac and waits for your next message: through a reply it has that
//! reply, before a prompt of yours that prompt goes in the copy's box, and at the first message,
//! which has nothing before it, it starts anew on your edit of it. The session itself carries on as
//! it was, and the files stay as they are: only the conversation goes back.

use crate::{builds_since, mac_name, older_mac, remote_key, split_remote, Core, CoreError, StartedSession, ACT_WAIT};
use codealong_peer::api::{self, params};
use codealong_peer::client::Client;
use codealong_peer::model::{Harness, Session, Status as PeerStatus};

/// The first build that opens a copy at a point (`params::Fork::point`, `proto::FORK_POINT`).
/// One before would read the point as nothing and fork the whole conversation in the
/// background, so it's never sent one.
pub(crate) const FORK_POINT_SINCE: (u32, u32, u32) = (0, 58, 0);

/// Where a copy stops (`api::ForkPoint`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForkAt {
    /// The conversation as far as it's written: the session's own Fork.
    Latest,
    /// Your first message, which has nothing before it: the copy starts anew on your edit of it.
    First { cursor: u64 },
    /// Just before a prompt of yours, which goes in the copy's box.
    Before { cursor: u64 },
    /// Through a reply of the agent's; for Codex, which copies whole turns, through its turn.
    Through { cursor: u64 },
}

impl From<ForkAt> for api::ForkPoint {
    fn from(at: ForkAt) -> api::ForkPoint {
        match at {
            ForkAt::Latest => api::ForkPoint::Latest,
            ForkAt::First { cursor } => api::ForkPoint::First { cursor },
            ForkAt::Before { cursor } => api::ForkPoint::Before { cursor },
            ForkAt::Through { cursor } => api::ForkPoint::Through { cursor },
        }
    }
}

/// Fork from here on a message (SessionThread.tsx `messageFork`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MessageFork {
    /// "Fork from here"; "Fork from here…" where it asks for the prompt first; "Fork after this
    /// turn" on a Codex update, whose copy has the rest of its turn.
    pub label: String,
    pub at: ForkAt,
    /// It asks for the prompt first (`EditFromSheet`): at the first message, whose copy starts on
    /// it, and on one that carries a page's context (a comment on an artifact), which goes again
    /// only with the prompt sent.
    pub asks: bool,
    /// Its prompt goes in the copy's box once the copy is made.
    pub drafts: bool,
    /// It can go now: a fork after a turn that's still going waits for the turn to end.
    pub enabled: bool,
}

/// What a session's Fork does (menus.ts `forkActions`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionFork {
    /// Opens a copy that waits for your next message (`Core::fork_at` at `Latest`), and the copy
    /// is shown: its Mac builds 0.58 or later and its harness copies from a message.
    Opens,
    /// Forks it in the background on its Mac (`Core::fork`), as Macs before 0.58 do.
    InBackground,
    /// None, as its Mac's windows have none for a harness that can't copy from a message (`/fork`
    /// in its box still forks it in the background).
    NotOffered,
}

/// Whether a session's harness copies from a message (harness.ts `EDITS`).
pub(crate) fn copies(h: Harness) -> bool {
    matches!(h, Harness::Claude | Harness::Codex | Harness::Opencode)
}

/// What a session's Fork does on a Mac of `app`.
pub(crate) fn session_fork(app: &str, s: &Session) -> SessionFork {
    if !builds_since(app, FORK_POINT_SINCE) {
        SessionFork::InBackground
    } else if copies(s.harness) {
        SessionFork::Opens
    } else {
        SessionFork::NotOffered
    }
}

/// What of a session says whether a fork after a turn can go now: whether its turn goes on, and
/// since when.
pub(crate) struct TurnNow {
    live: bool,
    since: i64,
}

impl TurnNow {
    pub(crate) fn of(s: &Session) -> TurnNow {
        // A question can leave its turn running while the session waits for you.
        let live = s.status == PeerStatus::Working || (s.status == PeerStatus::Needs && !s.asks && !crate::scheduled::only_schedule_asks(s));
        let prompted = if s.last_prompt_at > 0 { s.last_prompt_at } else { i64::MAX };
        TurnNow { live, since: s.status_since.unwrap_or(s.last_prompt_at).min(prompted) }
    }
}

/// Fork from here on `i`, where the session's Mac and harness have it (`session_fork` is
/// `Opens`): `first` where it's the conversation's first message, read from its start. Not on what
/// was said in the session this one was copied from (`earlier`), whose place is in that one's
/// record, nor on a command you ran or a prompt the session took back.
pub(crate) fn message_fork(i: &api::Item, first: bool, turn: &TurnNow) -> Option<MessageFork> {
    if i.earlier || i.withdrawn || i.input.is_some() || i.text.trim().is_empty() {
        return None;
    }
    let fork = |label: &str, at: ForkAt| MessageFork { label: label.into(), at, asks: false, drafts: false, enabled: true };
    match i.kind.as_str() {
        "you" if first || i.link.is_some() => {
            let at = if first { ForkAt::First { cursor: i.cursor } } else { ForkAt::Before { cursor: i.cursor } };
            Some(MessageFork { asks: true, ..fork("Fork from here…", at) })
        }
        "you" => Some(MessageFork { drafts: true, ..fork("Fork from here", ForkAt::Before { cursor: i.cursor }) }),
        "agent" if !i.fork_after_turn => Some(fork("Fork from here", ForkAt::Through { cursor: i.cursor })),
        // A copy through a whole turn goes by the update's id in the record, which older records
        // don't have. While the turn goes on, only an update from before it began can go now; its
        // Mac checks again as it forks.
        "agent" if i.id.is_some() => Some(MessageFork { enabled: !turn.live || (i.at > 0 && i.at < turn.since), ..fork("Fork after this turn", ForkAt::Through { cursor: i.cursor }) }),
        _ => None,
    }
}

/// Stops a fork at a point from going to a Mac that would fork the whole conversation instead:
/// it may have gone back to an older Codealong since it was offered.
fn knows(client: &Client, device: &str) -> Result<(), CoreError> {
    if client.devices().iter().any(|d| (d.key == device || d.short == device) && builds_since(&d.app, FORK_POINT_SINCE)) {
        return Ok(());
    }
    Err(CoreError::Failed(format!("Update Codealong on {} to fork from here.", mac_name(client, device))))
}

/// What a fork at `at` asks its Mac, and with what: an edit of a prompt you're asked for goes as
/// Edit from here did (`session-edit`), since a fork at a point starts on a prompt only at the
/// first message (lifecycle.rs `fork`).
fn request(own: &str, at: ForkAt, prompt: String) -> (&'static str, serde_json::Value) {
    match at {
        ForkAt::Before { cursor } if !prompt.trim().is_empty() => (api::SESSION_EDIT, serde_json::to_value(params::Edit { key: own.into(), cursor, prompt }).unwrap_or_default()),
        _ => {
            let prompt = if matches!(at, ForkAt::First { .. }) { prompt } else { String::new() };
            (api::SESSION_FORK, serde_json::to_value(params::Fork { key: own.into(), prompt, side: None, point: Some(at.into()) }).unwrap_or_default())
        }
    }
}

#[uniffi::export]
impl Core {
    /// Opens a copy of a session at `at` on its Mac, as its windows' Fork and Fork from here do: it
    /// runs In Codealong there and waits for your next message, or with `prompt` (your edit of the
    /// first message, or of a prompt that carries a page's context) goes on from that. Says the
    /// copy's key here, where its Mac does. Needs a Mac of 0.58 or later, and remote control on
    /// there.
    pub fn fork_at(&self, key: String, at: ForkAt, prompt: String) -> Result<StartedSession, CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        knows(&self.client, device)?;
        let (method, params) = request(own, at, prompt);
        let said = self.client.ask(device, method, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, device, "fork from here"))?;
        let started: api::Started = serde_json::from_value(said).map_err(|e| CoreError::Failed(format!("The other device's answer didn't read: {e}")))?;
        Ok(StartedSession { key: started.key.map(|k| remote_key(device, &k)), message: started.message })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(kind: &str, cursor: u64, text: &str) -> api::Item {
        serde_json::from_value(json!({ "at": cursor as i64, "kind": kind, "text": text, "cursor": cursor, "n": 0 })).unwrap()
    }

    fn session(status: PeerStatus, since: Option<i64>, prompted: i64) -> Session {
        Session { status, status_since: since, last_prompt_at: prompted, ..Session::new(Harness::Codex, "work", "abc") }
    }

    /// As the Mac's SessionThread.test.ts has it: a prompt forks before itself with it in the
    /// copy's box, the first asks for an edit, a reply forks through itself, and what can't be
    /// gone back to has none.
    #[test]
    fn a_message_forks_from_where_it_is() {
        let idle = TurnNow::of(&session(PeerStatus::Idle, Some(500), 400));
        let first = message_fork(&item("you", 10, "Fix the build"), true, &idle).unwrap();
        assert_eq!((first.label.as_str(), first.at, first.asks, first.drafts), ("Fork from here…", ForkAt::First { cursor: 10 }, true, false));
        let later = message_fork(&item("you", 40, "Now the tests"), false, &idle).unwrap();
        assert_eq!((later.label.as_str(), later.at, later.asks, later.drafts), ("Fork from here", ForkAt::Before { cursor: 40 }, false, true));
        let reply = message_fork(&item("agent", 30, "Fixed."), false, &idle).unwrap();
        assert_eq!((reply.label.as_str(), reply.at, reply.drafts, reply.enabled), ("Fork from here", ForkAt::Through { cursor: 30 }, false, true));

        // One carrying a page's context asks for the prompt, though it isn't the first.
        let mut comment = item("you", 50, "Make the chart blue");
        comment.link = Some(api::Link { url: "https://claude.ai/artifact/x".into(), title: "Chart".into(), note: None });
        let commented = message_fork(&comment, false, &idle).unwrap();
        assert_eq!((commented.label.as_str(), commented.at, commented.asks), ("Fork from here…", ForkAt::Before { cursor: 50 }, true));

        for none in [
            api::Item { earlier: true, ..item("you", 5, "Before the copy") },
            api::Item { withdrawn: true, ..item("you", 60, "Taken back") },
            api::Item { input: Some("ls".into()), ..item("you", 70, "! ls") },
            item("you", 80, "  "),
            item("tool", 90, "Bash · `ls`"),
            item("note", 95, "Stopped"),
        ] {
            assert_eq!(message_fork(&none, false, &idle), None, "{}", none.text);
        }
    }

    /// A Codex update forks after its turn: never without its id in the record, and while the turn
    /// goes on only one from before it began.
    #[test]
    fn an_update_forks_after_its_turn_once_that_ends() {
        let update = |at: i64, id: Option<&str>| api::Item { fork_after_turn: true, id: id.map(String::from), at, ..item("agent", at as u64, "Running the tests.") };
        let idle = TurnNow::of(&session(PeerStatus::Idle, Some(500), 400));
        let ended = message_fork(&update(450, Some("u1")), false, &idle).unwrap();
        assert_eq!((ended.label.as_str(), ended.at, ended.enabled), ("Fork after this turn", ForkAt::Through { cursor: 450 }, true));
        assert_eq!(message_fork(&update(450, None), false, &idle), None);

        let working = TurnNow::of(&session(PeerStatus::Working, Some(420), 400));
        assert!(!message_fork(&update(450, Some("u1")), false, &working).unwrap().enabled, "this turn's, still going");
        assert!(message_fork(&update(300, Some("u0")), false, &working).unwrap().enabled, "an earlier turn's");
        // A question that leaves the turn running holds it too; one asked of you as a card doesn't.
        let asking = TurnNow::of(&session(PeerStatus::Needs, Some(460), 400));
        assert!(!message_fork(&update(450, Some("u1")), false, &asking).unwrap().enabled);
        let carded = TurnNow::of(&Session { asks: true, ..session(PeerStatus::Needs, Some(460), 400) });
        assert!(message_fork(&update(450, Some("u1")), false, &carded).unwrap().enabled);
    }

    /// A Mac before 0.58 forks in the background, as it did; one since opens a copy of a harness
    /// that copies from a message, and has no Fork for one that can't.
    #[test]
    fn fork_opens_a_copy_on_a_mac_that_knows_points() {
        let codex = session(PeerStatus::Idle, None, 0);
        assert_eq!(session_fork("0.57.0", &codex), SessionFork::InBackground);
        assert_eq!(session_fork("0.58.0", &codex), SessionFork::Opens);
        let cursor = Session { harness: Harness::Cursor, ..codex };
        assert_eq!(session_fork("0.58.1", &cursor), SessionFork::NotOffered);
    }

    /// What each fork asks: a point, with a prompt only at the first message, and an edit of a
    /// later prompt as Edit from here asked it.
    #[test]
    fn each_fork_asks_its_mac_as_its_windows_do() {
        assert_eq!(request("claude:claude:abc", ForkAt::Latest, String::new()), (api::SESSION_FORK, json!({ "key": "claude:claude:abc", "prompt": "", "point": { "kind": "latest" } })));
        assert_eq!(request("k", ForkAt::Through { cursor: 30 }, "ignored".into()).1["prompt"], "");
        assert_eq!(request("k", ForkAt::Before { cursor: 40 }, String::new()), (api::SESSION_FORK, json!({ "key": "k", "prompt": "", "point": { "kind": "before", "cursor": 40 } })));
        assert_eq!(request("k", ForkAt::First { cursor: 10 }, "Fix it".into()), (api::SESSION_FORK, json!({ "key": "k", "prompt": "Fix it", "point": { "kind": "first", "cursor": 10 } })));
        assert_eq!(request("k", ForkAt::Before { cursor: 50 }, "Make it blue".into()), (api::SESSION_EDIT, json!({ "key": "k", "cursor": 50, "prompt": "Make it blue" })));
    }
}
