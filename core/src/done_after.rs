//! Done after turn: a session armed to be marked done by its Mac once the turn it's taking, or the
//! one a prompt starts, finishes with nothing left for you (the main repo's agentdone.rs, 0.57).
//! Where the turn leaves something, its Mac keeps it open and says why. The Mac decides both; here
//! is what the phone says of it, where it offers it, and how it asks.

use crate::{builds_since, mac_name, older_mac, split_remote, Conversation, Core, CoreError, SendOutcome, SessionRow, ACT_WAIT};
use codealong_peer::api::{self, params};
use codealong_peer::client::Client;
use codealong_peer::model::{Session, Status as PeerStatus};

/// The first build that can be asked to mark a session done once its turn ends
/// (`api::SESSION_DONE_AFTER`, `params::Send::done_after`; 69af6f95). One before refuses the first
/// and, worse, sends the second as any prompt without a word of it, so it's asked neither.
const DONE_AFTER_SINCE: (u32, u32, u32) = (0, 57, 0);

/// What a session's row and page say of Done after turn (the Mac's InsightBits.tsx
/// `DoneAfterChip`): that it's armed, or that it was and its turn left something.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct DoneAfterNote {
    /// It's armed, so it can be called off; false for one left open, which only says why.
    pub armed: bool,
    /// Its row's chip: "Done after", "Not marked done".
    pub chip: String,
    /// The whole of it, for its page, and the chip as it's spoken.
    pub says: String,
}

/// What `/done` typed in a session's box does (the Mac's slash.ts `done`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum DoneCommand {
    /// Sends `prompt`, and marks the session done once that turn finishes.
    Send { prompt: String },
    /// Arms it for the turn it's taking, or calls that off.
    Arm { armed: bool },
    /// It can't be done now, for this reason.
    Refused { why: String },
}

/// What's said of a session armed, or left open after it was; none for an archived one.
pub(crate) fn note(s: &Session) -> Option<DoneAfterNote> {
    if s.archived {
        return None;
    }
    if let Some(armed) = &s.done_after {
        let says = if armed.archive {
            "Marked done once this turn finishes cleanly: no questions, next steps, errors or unsaved worktree changes."
        } else {
            "Its terminal closes once this turn ends, and its reply stays in Your turn."
        };
        return Some(DoneAfterNote { armed: true, chip: "Done after".into(), says: says.into() });
    }
    let kept = s.done_after_kept.as_ref()?;
    let why = kept.why.trim().trim_end_matches('.');
    let says = if why.is_empty() { "Not marked done.".to_string() } else { format!("Not marked done: {why}.") };
    Some(DoneAfterNote { armed: false, chip: "Not marked done".into(), says })
}

/// Whether a prompt to it can mark it done after (slash.ts `doneCommandRefused`): on a Mac that
/// knows how, and not archived, nor a bot's session or an orchestrator's, which stay open across
/// turns.
pub(crate) fn sends_done(s: &Session, app: &str) -> bool {
    builds_since(app, DONE_AFTER_SINCE) && takes(s)
}

fn takes(s: &Session) -> bool {
    !s.archived && s.visitor.is_none() && !s.bot.as_ref().is_some_and(|b| b.current) && s.orchestrator.is_none()
}

/// Whether its menu offers Done after this turn, or calling it off (menus.ts `doneAfterAction`):
/// while it's at work, at a prompt partway through a turn, or has something running or queued, as
/// its Mac refuses an idle one; and while it's armed, whatever it's doing.
pub(crate) fn offered(s: &Session, app: &str) -> bool {
    let busy = s.status == PeerStatus::Working
        || s.waits_at_a_prompt()
        || s.background.is_some()
        || s.running.is_some()
        || !s.agents.is_empty()
        || s.waiting_helpers.is_some()
        || !s.queued.is_empty()
        || s.queued_at.is_some();
    takes(s) && (s.done_after.is_some() || (busy && builds_since(app, DONE_AFTER_SINCE)))
}

/// What's in a session's box as `/done`, with whether images go with it (`attached`) and whether it
/// waits on you to answer something (`waiting`): none when it isn't that, or its Mac doesn't know
/// it, where it goes as the words it is, as in that Mac's own box.
#[uniffi::export]
pub fn done_command(row: SessionRow, text: String, attached: bool, waiting: bool) -> Option<DoneCommand> {
    let text = text.trim();
    let rest = text.strip_prefix("/done").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))?;
    if !row.sends_done {
        return None;
    }
    let prompt = rest.trim();
    Some(if prompt.is_empty() && !attached {
        DoneCommand::Arm { armed: !row.done_after.is_some_and(|n| n.armed) }
    } else if waiting {
        DoneCommand::Refused { why: "Answer what it\u{2019}s waiting on first, or send /done alone to mark it done after this turn.".into() }
    } else {
        DoneCommand::Send { prompt: prompt.to_string() }
    })
}

/// How a prompt sent to be marked done after went: what its Mac said, and that (SessionReply.tsx
/// `send`). Not where the session's bot took it, or it was only opened there for you to send,
/// since its Mac arms nothing then.
fn said(sent: api::Sent) -> SendOutcome {
    let armed = !sent.opened && !sent.to_bot;
    let mut out = SendOutcome::from(sent);
    if armed {
        out.message = format!("{} Marks done when finished.", out.message.trim()).trim_start().to_string();
    }
    out
}

/// Stops a prompt that would be marked done after from going to a Mac that would only send it: it
/// may have gone back to an older Codealong since it was offered.
fn known(client: &Client, device: &str) -> Result<(), CoreError> {
    if client.devices().iter().any(|d| (d.key == device || d.short == device) && builds_since(&d.app, DONE_AFTER_SINCE)) {
        return Ok(());
    }
    Err(CoreError::Failed(format!("Update Codealong on {} to mark a session done after its turn from here.", mac_name(client, device))))
}

impl Conversation {
    /// `Conversation::send` and `resume` with `done_after`, as `method` takes `params`.
    pub(crate) fn send_done(&self, method: &str, params: impl serde::Serialize) -> Result<SendOutcome, CoreError> {
        known(&self.client, &self.device)?;
        let params = serde_json::to_value(params).map_err(|e| CoreError::Failed(e.to_string()))?;
        let sent = self.client.ask(&self.device, method, params, ACT_WAIT)?;
        Ok(said(serde_json::from_value(sent).map_err(|e| CoreError::Failed(format!("The other device's answer didn't read: {e}")))?))
    }
}

#[uniffi::export]
impl Core {
    /// Has a session marked done by its Mac once the turn it's taking finishes with nothing left
    /// for you, or with `armed` false calls that off. Says what its Mac said. Needs remote control
    /// there.
    pub fn done_after(&self, key: String, armed: bool) -> Result<String, CoreError> {
        let (device, own) = split_remote(&key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))?;
        let params = serde_json::to_value(params::DoneAfter { key: own.into(), armed }).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(device, api::SESSION_DONE_AFTER, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, device, "mark a session done after its turn from here"))?;
        Ok(said.as_str().unwrap_or_default().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::tests::row;
    use crate::Status;
    use codealong_peer::model::{DoneAfter, DoneAfterKept, Harness};

    const NOW: &str = "0.57.0";

    fn session(status: PeerStatus) -> Session {
        Session { status, ..Session::new(Harness::Claude, "claude", "a") }
    }

    fn armed(s: Session) -> Session {
        Session { done_after: Some(DoneAfter { at: 1, archive: true, by_user: true }), ..s }
    }

    #[test]
    fn its_offered_while_theres_a_turn_to_wait_for_or_to_call_off() {
        let working = session(PeerStatus::Working);
        assert!(offered(&working, NOW));
        assert!(!offered(&session(PeerStatus::Idle), NOW), "its Mac refuses an idle one");
        assert!(!offered(&session(PeerStatus::Unread), NOW));
        assert!(offered(&Session { queued_at: Some(1), ..session(PeerStatus::Idle) }, NOW), "a message it holds starts a turn");
        // A call to allow is partway through a turn; a reply that asks you something ended one.
        assert!(offered(&session(PeerStatus::Needs), NOW));
        assert!(!offered(&Session { asks: true, ..session(PeerStatus::Needs) }, NOW));
        // Armed, it can be called off whatever it's doing.
        assert!(offered(&armed(session(PeerStatus::Idle)), NOW));
        assert!(!offered(&Session { archived: true, ..armed(session(PeerStatus::Idle)) }, NOW));
    }

    #[test]
    fn a_mac_from_before_is_offered_neither() {
        let working = session(PeerStatus::Working);
        for app in ["0.56.0", "", "dev"] {
            assert!(!offered(&working, app) && !sends_done(&working, app), "{app}");
        }
        assert!(sends_done(&working, "v0.57.1-dev"));
        // Sent to one that isn't running, it's marked done after the turn that starts.
        assert!(sends_done(&session(PeerStatus::Stopped), NOW));
        assert!(!sends_done(&Session { archived: true, ..working }, NOW));
    }

    #[test]
    fn its_row_and_page_say_that_its_armed_or_why_it_stayed_open() {
        assert_eq!(note(&session(PeerStatus::Working)), None);
        let on = note(&armed(session(PeerStatus::Working))).unwrap();
        assert!(on.armed && on.chip == "Done after" && on.says.starts_with("Marked done once this turn finishes cleanly"), "{on:?}");
        // Its own agent asked only to be closed (`session done me --keep-unread`).
        let closes = Session { done_after: Some(DoneAfter { at: 1, archive: false, by_user: false }), ..session(PeerStatus::Working) };
        assert!(note(&closes).unwrap().says.contains("stays in Your turn"));
        let kept = |why: &str| Session { done_after_kept: Some(DoneAfterKept { at: 1, why: why.into() }), ..session(PeerStatus::Unread) };
        let open = note(&kept("Its reply left you a next step.")).unwrap();
        assert_eq!((open.armed, open.chip.as_str(), open.says.as_str()), (false, "Not marked done", "Not marked done: Its reply left you a next step."));
        assert_eq!(note(&kept(" ")).unwrap().says, "Not marked done.");
        // Armed again, that's what's said of it.
        assert!(note(&armed(kept("It looks stuck"))).unwrap().armed);
        assert_eq!(note(&Session { archived: true, ..kept("It looks stuck") }), None);
    }

    #[test]
    fn done_typed_in_the_box_sends_its_prompt_or_arms_the_turn() {
        let r = SessionRow { sends_done: true, ..row("a", "Map", Status::Working, 0) };
        let typed = |r: &SessionRow, text: &str| done_command(r.clone(), text.into(), false, false);
        let send = |prompt: &str| Some(DoneCommand::Send { prompt: prompt.into() });
        assert_eq!(typed(&r, " /done merge it\nthen tidy up "), send("merge it\nthen tidy up"));
        assert_eq!(typed(&r, "/done\nmerge it"), send("merge it"));
        assert_eq!(typed(&r, "/done"), Some(DoneCommand::Arm { armed: true }));
        let on = SessionRow { done_after: note(&armed(session(PeerStatus::Working))), ..r.clone() };
        assert_eq!(typed(&on, "/done "), Some(DoneCommand::Arm { armed: false }));
        // One left open after it was armed isn't armed now.
        let open = SessionRow { done_after: Some(DoneAfterNote { armed: false, chip: String::new(), says: String::new() }), ..r.clone() };
        assert_eq!(typed(&open, "/done"), Some(DoneCommand::Arm { armed: true }));
        // An image alone is a prompt.
        assert_eq!(done_command(r.clone(), "/done".into(), true, false), send(""));
        // What's typed would answer what it waits on, so only `/done` alone goes then.
        assert!(matches!(done_command(r.clone(), "/done merge it".into(), false, true), Some(DoneCommand::Refused { .. })));
        assert_eq!(done_command(r.clone(), "/done".into(), false, true), Some(DoneCommand::Arm { armed: true }));
        for other in ["/donewith it", "done", "is it /done", ""] {
            assert_eq!(typed(&r, other), None, "{other}");
        }
        assert_eq!(typed(&SessionRow { sends_done: false, ..r }, "/done merge it"), None, "a Mac from before takes it as words");
    }

    #[test]
    fn a_prompt_to_be_marked_done_after_says_so_unless_its_bot_took_it() {
        let sent = |message: &str, to_bot: bool| said(api::Sent { message: message.into(), opened: false, fell_back: false, uncertain: false, queued: None, to_bot }).message;
        assert_eq!(sent("Sent.", false), "Sent. Marks done when finished.");
        assert_eq!(sent("", false), "Marks done when finished.");
        assert_eq!(sent("Its bot took it.", true), "Its bot took it.");
    }
}
