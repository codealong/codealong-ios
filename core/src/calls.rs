//! Calls: talking with a session or a bot out loud, both ways at once (the main repo's call.rs). A
//! voice at a provider hears you and speaks for them, over a line of this phone's own (line.rs);
//! their Mac hands on the offer and the answer, tells them what you ask, has the voice say what they
//! reply, and says how the call stands. This phone asks that of it all along (`call_now`), which is
//! also how that Mac knows the phone is on the call still.

use codealong_peer::calls::{CallNow, CallPhase as PeerPhase};
use codealong_peer::feed::split_remote;

use crate::line::LineState;
use crate::listening::unanswered;
use crate::{Core, CoreError};

/// Who a call would be with and on whose voice, to say before the first.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CallWith {
    pub name: String,
    /// The account whose plan speaks, there.
    pub account: String,
    /// Whose servers what you say goes to.
    pub audio_goes_to: String,
}

/// Where whoever you called is with it.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallPhase {
    Connecting,
    Listening,
    Working,
    /// They wait on you at a prompt, which is answered on screen.
    ByHand,
}

/// Something said on it, as its caption shows it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CallCaption {
    pub mine: bool,
    pub text: String,
    /// Still being said.
    pub saying: bool,
}

/// A call as its Mac last said it stands.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CallRow {
    pub id: String,
    /// Who it's with.
    pub name: String,
    pub phase: CallPhase,
    /// What they wait on you for, on screen.
    pub waits_for: Option<String>,
    pub captions: Vec<CallCaption>,
    /// Which change of it this is, to ask on from.
    pub change: u64,
}

/// A call that's been answered.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Answered {
    /// The provider's answer, for the line (`VoiceLine::answered`).
    pub sdp: String,
    pub call: CallRow,
}

/// What came of asking how a call stands.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum CallAsked {
    Stands { call: CallRow },
    /// It's over, and why when it wasn't you who hung up.
    Over { why: Option<String> },
    /// Its Mac can't be asked for now: the call goes on, and it's to be asked again.
    Away,
}

fn row(now: CallNow, change: u64) -> CallRow {
    let phase = match now.phase {
        PeerPhase::Connecting => CallPhase::Connecting,
        PeerPhase::Listening => CallPhase::Listening,
        PeerPhase::Working => CallPhase::Working,
        PeerPhase::ByHand => CallPhase::ByHand,
    };
    let captions = now.lines.into_iter().map(|l| CallCaption { mine: l.mine, text: l.text, saying: l.saying }).collect();
    CallRow { id: now.id, name: now.plan.name, phase, waits_for: now.waits_for, captions, change }
}

/// What the call's Mac answered, or why it didn't.
fn asked(got: Result<codealong_peer::calls::CallStands, String>) -> CallAsked {
    match got {
        Ok(stands) if stands.call.ended => CallAsked::Over { why: stands.call.why_ended },
        Ok(stands) => CallAsked::Stands { call: row(stands.call, stands.change) },
        Err(e) if unanswered(&e) => CallAsked::Away,
        // It has started again since, say.
        Err(e) if e == "That call is over." => CallAsked::Over { why: Some("its Mac has it no more".into()) },
        Err(e) => CallAsked::Over { why: Some(e) },
    }
}

/// Where a call is with it, in a few words: a line that's down first, since nothing gets through.
#[uniffi::export]
pub fn call_says(phase: CallPhase, waits_for: Option<String>, line: LineState, muted: bool) -> String {
    match (line, phase) {
        (LineState::Connecting, _) | (_, CallPhase::Connecting) => "Connecting…".into(),
        (LineState::Lost, _) => "Reconnecting…".into(),
        (LineState::Over, _) => "Call ended".into(),
        _ if muted => "You’re muted".into(),
        (_, CallPhase::Listening) => "Listening".into(),
        (_, CallPhase::Working) => "Working on it".into(),
        (_, CallPhase::ByHand) => waits_for.unwrap_or_else(|| "Needs you on screen".into()),
    }
}

/// Why a call ended, in a sentence.
#[uniffi::export]
pub fn call_over_says(why: String) -> String {
    format!("Call ended: {}.", why.trim().trim_end_matches('.'))
}

fn there(key: &str) -> Result<(&str, &str), CoreError> {
    split_remote(key).ok_or_else(|| CoreError::Failed("That isn't a session on one of your Macs.".into()))
}

#[uniffi::export]
impl Core {
    /// Who a call to `key` would be with, a session's key here or a bot's address (`bot_address`),
    /// or why there can't be one.
    pub fn call_plan(&self, key: String) -> Result<CallWith, CoreError> {
        let (device, own) = there(&key)?;
        let plan = self.client.call_plan(device, own)?;
        Ok(CallWith { name: plan.name, account: plan.account, audio_goes_to: plan.audio_goes_to })
    }

    /// Calls `key` with the line's `offer`. It takes some seconds.
    pub fn call(&self, key: String, offer: String) -> Result<Answered, CoreError> {
        let (device, own) = there(&key)?;
        let answer = self.client.call(device, own, &offer)?;
        // The first asking on is answered with whatever has changed since.
        Ok(Answered { sdp: answer.sdp, call: row(answer.call, 0) })
    }

    /// How call `call` with `key` stands, once it's changed since `seen` or some seconds have gone by.
    pub fn call_now(&self, key: String, call: String, seen: u64) -> CallAsked {
        match there(&key) {
            Ok((device, _)) => asked(self.client.call_now(device, &call, seen)),
            Err(e) => CallAsked::Over { why: Some(e.to_string()) },
        }
    }

    /// Hangs up call `call` with `key`. Its Mac ends one it stops hearing of by itself, so one that's
    /// away isn't told.
    pub fn end_call(&self, key: String, call: String) {
        if let Ok((device, _)) = there(&key) {
            let _ = self.client.end_call(device, &call);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::calls::{CallLine, CallPlan, CallStands};

    #[test]
    fn how_a_call_stands_is_read_from_its_mac() {
        let call = CallNow {
            id: "c1".into(),
            plan: CallPlan { name: "Kestrel release".into(), ..Default::default() },
            phase: PeerPhase::Working,
            lines: vec![CallLine { mine: true, text: "Run the tests".into(), saying: true }],
            ..Default::default()
        };
        let CallAsked::Stands { call: stands } = asked(Ok(CallStands { change: 4, call: call.clone() })) else { panic!() };
        assert_eq!((stands.change, stands.phase, stands.name.as_str()), (4, CallPhase::Working, "Kestrel release"));
        assert_eq!(stands.captions, [CallCaption { mine: true, text: "Run the tests".into(), saying: true }]);
        let ended = CallNow { ended: true, why_ended: Some("voice was turned off".into()), ..call };
        assert_eq!(asked(Ok(CallStands { change: 5, call: ended })), CallAsked::Over { why: Some("voice was turned off".into()) });
        // A Mac that's away is asked again; one that doesn't know the call has none on.
        assert_eq!(asked(Err("Mini isn't connected.".into())), CallAsked::Away);
        assert_eq!(asked(Err("Mini didn't answer in time.".into())), CallAsked::Away);
        assert_eq!(asked(Err("That call is over.".into())), CallAsked::Over { why: Some("its Mac has it no more".into()) });
    }

    #[test]
    fn what_a_call_says_of_itself_is_what_you_need_to_know_first() {
        let says = |phase, line, muted| call_says(phase, Some("It needs your approval: npm publish".into()), line, muted);
        assert_eq!(says(CallPhase::Listening, LineState::Up, false), "Listening");
        assert_eq!(says(CallPhase::Working, LineState::Up, false), "Working on it");
        assert_eq!(says(CallPhase::ByHand, LineState::Up, false), "It needs your approval: npm publish");
        assert_eq!(says(CallPhase::ByHand, LineState::Up, true), "You’re muted");
        assert_eq!(says(CallPhase::Listening, LineState::Lost, true), "Reconnecting…");
        assert_eq!(says(CallPhase::Listening, LineState::Connecting, false), "Connecting…");
        assert_eq!(call_over_says("usage limit reached.".into()), "Call ended: usage limit reached.");
    }
}
