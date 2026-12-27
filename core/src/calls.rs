//! Calls, which people read as “Talk” everywhere: talking with a session or a bot out loud, both ways
//! at once (the main repo's call.rs). A voice at a provider hears you and speaks for them, over a line
//! of this phone's own (line.rs); their Mac hands on the offer and the answer, tells them what you
//! ask, has the voice say what they reply, and says how the call stands. This phone asks that of it all
//! along (`call_now`), which is also how that Mac knows the phone is on the call still.
//!
//! One can be with everything that waits on you, in place of a session (the main repo's
//! call/queue.rs): the Mac it's on goes through its queue, its other machines' sessions among it, and
//! says which it's on and what it's about to do as you, for as long as you have to stop it.

use codealong_peer::api::params;
use codealong_peer::calls::{CallAct, CallNow, CallPhase as PeerPhase, CallQueue, QUEUE};
use codealong_peer::client::Device;
use codealong_peer::feed::{remote_key, split_remote};

use crate::line::LineState;
use crate::listening::unanswered;
use crate::todos::due_key;
use crate::{project_names, Core, CoreError, Feeds};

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
    /// Where it is among what waits on you, for a talk with the queue.
    pub queue: Option<TalkQueue>,
    /// Which change of it this is, to ask on from.
    pub change: u64,
}

/// Where a talk with the queue is.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TalkQueue {
    /// The page of the one it's on, as the list's path has it: a session's key, `pr:` and a PR's, or a
    /// due todo's in Queue.
    pub at: Option<String>,
    pub title: String,
    /// How many still wait, the one it's on among them, and how many were dealt with on it.
    pub left: u32,
    pub dealt: u32,
    /// What it's about to do, the latest last.
    pub acts: Vec<TalkAct>,
    /// What it asked on the side and waits to hear, by title.
    pub asked: Vec<String>,
    /// How many times you've asked to see one, whose page (`open`, the last asked for) opens as this goes
    /// up.
    pub opened: u32,
    pub open: Option<String>,
}

/// Something it's about to do as you, unless you stop it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TalkAct {
    pub id: String,
    /// What, in words: "Merge #409, Retry webhooks once".
    pub label: String,
    /// How long you have to stop it, and what's left of that as its Mac answered: by that Mac's
    /// clock, so this phone's makes no difference.
    pub for_ms: i64,
    pub left_ms: i64,
    /// Its time stands still: you're speaking, or what you said is being worked out.
    pub held: bool,
}

/// Something asked of a talk with the queue by hand.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum TalkAsk {
    /// Don't do that, by the act's id.
    Cancel { act: String },
    /// Do it now, without waiting.
    Now { act: String },
}

/// A talk with the queue that can be had: what to call (`call`), and who with.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QueueWith {
    pub key: String,
    pub with: CallWith,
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

fn act(a: CallAct, now: i64) -> TalkAct {
    let gone = if a.held { 0 } else { (now - a.at).max(0) };
    TalkAct { id: a.id, label: a.label, for_ms: a.for_ms, left_ms: (a.left_ms - gone).clamp(0, a.for_ms.max(0)), held: a.held }
}

/// The page here of a row `mac` (its short id) names `key`: a session's key says which harness it's of,
/// a PR's is its repo and number alone, and one of another of your machines says which.
fn page(mac: &str, key: &str) -> String {
    match key.strip_prefix("todo:") {
        Some(id) => due_key(mac, id),
        None if split_remote(key).is_some() => key.to_string(),
        None if key.contains(':') => remote_key(mac, key),
        None => format!("pr:{key}"),
    }
}

fn queue(q: CallQueue, mac: &str, now: i64) -> TalkQueue {
    let at = q.at.map(|key| page(mac, &key));
    TalkQueue { at, title: q.title, left: q.left, dealt: q.dealt, acts: q.acts.into_iter().map(|a| act(a, now)).collect(), asked: q.asked, opened: q.opened, open: q.open.map(|key| page(mac, &key)) }
}

/// A call on `mac` (its short id) as it stood at `at`, by that Mac's clock.
fn row(now: CallNow, change: u64, mac: &str, at: i64) -> CallRow {
    let phase = match now.phase {
        PeerPhase::Connecting => CallPhase::Connecting,
        PeerPhase::Listening => CallPhase::Listening,
        PeerPhase::Working => CallPhase::Working,
        PeerPhase::ByHand => CallPhase::ByHand,
    };
    let captions = now.lines.into_iter().map(|l| CallCaption { mine: l.mine, text: l.text, saying: l.saying }).collect();
    CallRow { id: now.id, name: now.plan.name, phase, waits_for: now.waits_for, captions, queue: now.queue.map(|q| queue(q, mac, at)), change }
}

/// What the call's Mac answered, or why it didn't.
fn asked(got: Result<codealong_peer::calls::CallStands, String>, mac: &str) -> CallAsked {
    match got {
        Ok(stands) if stands.call.ended => CallAsked::Over { why: stands.call.why_ended },
        Ok(stands) => CallAsked::Stands { call: row(stands.call, stands.change, mac, stands.now) },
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
        (LineState::Over, _) => "Ended".into(),
        _ if muted => "You’re muted".into(),
        (_, CallPhase::Listening) => "Listening".into(),
        (_, CallPhase::Working) => "Working on it".into(),
        (_, CallPhase::ByHand) => waits_for.unwrap_or_else(|| "Needs you on screen".into()),
    }
}

/// Why a call ended, in a sentence.
#[uniffi::export]
pub fn call_over_says(why: String) -> String {
    format!("Talk ended: {}.", why.trim().trim_end_matches('.'))
}

/// What to say of a talk ended with something on its way, `told` being what its Mac said as it was asked.
fn ended_says(told: Option<CallAsked>) -> Option<String> {
    match told {
        Some(CallAsked::Over { why }) => why,
        _ => Some("its Mac didn't say what came of what was on its way".into()),
    }
}

/// Whether what's called by `key` is the queue (`Core::talk_with_queue`) rather than a session or a bot.
#[uniffi::export]
pub fn is_queue_talk(key: String) -> bool {
    split_remote(&key).is_some_and(|(_, own)| own.strip_prefix(QUEUE).is_some_and(|rest| rest.is_empty() || rest.starts_with(':')))
}

/// What a talk with the queue of the Mac `short` is called by, for `projects` as they're listed here:
/// each by every name that Mac has for it, as it goes through its queue by its own.
pub(crate) fn queue_of(feeds: &Feeds, short: &str, projects: &[String]) -> String {
    let mut names: Vec<String> = Vec::new();
    for name in projects.iter().flat_map(|p| project_names(feeds, short, p)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() { QUEUE.to_string() } else { format!("{QUEUE}:{}", names.join("\n")) }
}

/// Which of `macs` a talk with the queue can be had on, in the order you linked them, `knows` being
/// whether one's Codealong can; or why none can, of the one nearest to it.
fn queue_macs(macs: &[Device], knows: impl Fn(&Device) -> bool) -> Result<Vec<&Device>, String> {
    if macs.is_empty() {
        return Err("Link a Mac first: Talk goes through what waits there.".into());
    }
    let here: Vec<&Device> = macs.iter().filter(|d| d.online).collect();
    let Some(first) = here.first() else {
        return Err(if let [one] = macs { format!("{} isn't connected, and Talk goes through what waits there.", one.name) } else { "None of your Macs is connected, and Talk goes through what waits there.".into() });
    };
    let able: Vec<&Device> = here.iter().copied().filter(|d| knows(d)).collect();
    let Some(could) = able.first() else {
        return Err(format!("Update Codealong on {} to talk with your queue.", first.name));
    };
    let takes: Vec<&Device> = able.iter().copied().filter(|d| d.remote_control).collect();
    if takes.is_empty() { Err(format!("Remote control is off on {}: turn it on there, in Settings › Devices.", could.name)) } else { Ok(takes) }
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

    /// Who a talk with all that waits on you in `projects` (none: everywhere), as they're listed here,
    /// would be with, on the first of your Macs that can have one; or why there can't be one, as the
    /// first asked says it.
    pub fn talk_with_queue(&self, projects: Vec<String>) -> Result<QueueWith, CoreError> {
        let macs = self.client.devices();
        let mut why = None;
        for mac in queue_macs(&macs, |d| self.client.talks_queue(&d.key)).map_err(CoreError::Failed)? {
            let own = self.client.with_feeds(|feeds| queue_of(feeds, &mac.short, &projects));
            match self.client.call_plan(&mac.short, &own) {
                Ok(plan) => return Ok(QueueWith { key: remote_key(&mac.short, &own), with: CallWith { name: plan.name, account: plan.account, audio_goes_to: plan.audio_goes_to } }),
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(CoreError::Failed(why.unwrap_or_default()))
    }

    /// Asks something of call `call`, a talk with the queue by `key`, by hand.
    pub fn ask_talk(&self, key: String, call: String, ask: TalkAsk) -> Result<(), CoreError> {
        let (device, _) = there(&key)?;
        let ask = match ask {
            TalkAsk::Cancel { act } => params::CallQueue { call, cancel: Some(act), ..Default::default() },
            TalkAsk::Now { act } => params::CallQueue { call, now: Some(act), ..Default::default() },
        };
        Ok(self.client.call_queue(device, ask)?)
    }

    /// Calls `key` with the line's `offer`. It takes some seconds.
    pub fn call(&self, key: String, offer: String) -> Result<Answered, CoreError> {
        let (device, own) = there(&key)?;
        let answer = self.client.call(device, own, &offer)?;
        // The first asking on is answered with whatever has changed since.
        Ok(Answered { sdp: answer.sdp, call: row(answer.call, 0, device, 0) })
    }

    /// How call `call` with `key` stands, once it's changed since `seen` or some seconds have gone by.
    pub fn call_now(&self, key: String, call: String, seen: u64) -> CallAsked {
        match there(&key) {
            Ok((device, _)) => asked(self.client.call_now(device, &call, seen), device),
            Err(e) => CallAsked::Over { why: Some(e.to_string()) },
        }
    }

    /// Ends call `call` with `key`, a talk with something still on its way or being done: what its Mac says
    /// came of that, which it alone knows; none where there's nothing to say of it.
    pub fn end_talk(&self, key: String, call: String) -> Option<String> {
        let (device, _) = there(&key).ok()?;
        let ended = self.client.end_call(device, &call).is_ok();
        ended_says(ended.then(|| asked(self.client.call_now(device, &call, 0), device)))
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
        let CallAsked::Stands { call: stands } = asked(Ok(CallStands { change: 4, call: call.clone(), now: 0 }), "mini") else { panic!() };
        assert_eq!((stands.change, stands.phase, stands.name.as_str()), (4, CallPhase::Working, "Kestrel release"));
        assert_eq!(stands.captions, [CallCaption { mine: true, text: "Run the tests".into(), saying: true }]);
        let ended = CallNow { ended: true, why_ended: Some("voice was turned off".into()), ..call };
        assert_eq!(asked(Ok(CallStands { change: 5, call: ended, now: 0 }), "mini"), CallAsked::Over { why: Some("voice was turned off".into()) });
        // A Mac that's away is asked again; one that doesn't know the call has none on.
        assert_eq!(asked(Err("Mini isn't connected.".into()), "mini"), CallAsked::Away);
        assert_eq!(asked(Err("Mini didn't answer in time.".into()), "mini"), CallAsked::Away);
        assert_eq!(asked(Err("That call is over.".into()), "mini"), CallAsked::Over { why: Some("its Mac has it no more".into()) });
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
        assert_eq!(call_over_says("usage limit reached.".into()), "Talk ended: usage limit reached.");
    }

    #[test]
    fn a_talk_with_the_queue_names_its_rows_as_the_list_here_does() {
        let at = |key: &str| page("mini", key);
        assert_eq!(at("claude:claude:s1"), "@mini:claude:claude:s1");
        assert_eq!(at("@studio:codex:codex:s2"), "@studio:codex:codex:s2", "one of another of your machines");
        assert_eq!(at("northwind/shop#409"), "pr:northwind/shop#409");
        assert_eq!(at("todo:t1"), "todo:@mini:t1");
        assert!(is_queue_talk("@mini:queue".into()) && is_queue_talk("@mini:queue:Northwind".into()));
        assert!(!is_queue_talk("@mini:claude:claude:queue".into()) && !is_queue_talk("@mini:queued".into()));
    }

    #[test]
    fn what_came_of_what_was_on_its_way_is_its_macs_to_say() {
        let why = "“Merge #409” wasn’t done".to_string();
        assert_eq!(ended_says(Some(CallAsked::Over { why: Some(why.clone()) })), Some(why));
        assert_eq!(ended_says(Some(CallAsked::Over { why: None })), None);
        assert!(ended_says(Some(CallAsked::Away)).is_some() && ended_says(None).unwrap().starts_with("its Mac didn't say"));
    }

    #[test]
    fn what_is_left_of_an_acts_time_goes_by_its_macs_clock() {
        let told = CallAct { id: "a1".into(), label: "Merge #409".into(), for_ms: 8000, left_ms: 6000, at: 1_000_000, ..Default::default() };
        let left = |now: i64, held: bool| act(CallAct { held, ..told.clone() }, now).left_ms;
        assert_eq!((left(1_000_000, false), left(1_002_500, false), left(1_099_000, false)), (6000, 3500, 0));
        assert_eq!(left(1_099_000, true), 6000, "it stands still while you speak");
    }

    #[test]
    fn a_talk_with_the_queue_is_on_the_first_mac_that_can_or_says_why_none_can() {
        let mac = |name: &str, online: bool, remote_control: bool, app: &str| Device { key: name.to_lowercase(), short: name.to_lowercase(), name: name.into(), online, since: None, last_seen: None, remote_control, app: app.into(), loading: false, linked_back: true };
        let of = |macs: &[Device]| queue_macs(macs, |d| d.app == "new").map(|m| m.into_iter().map(|d| d.name.clone()).collect::<Vec<_>>());
        assert_eq!(of(&[mac("Air", false, true, "new"), mac("Mini", true, true, "old"), mac("Studio", true, true, "new"), mac("Pro", true, true, "new")]).unwrap(), ["Studio", "Pro"]);
        let why = |macs: &[Device]| of(macs).unwrap_err();
        assert!(why(&[]).starts_with("Link a Mac"));
        assert!(why(&[mac("Air", false, true, "new")]).starts_with("Air isn't connected"));
        assert!(why(&[mac("Air", false, true, "new"), mac("Mini", false, true, "new")]).starts_with("None of your Macs"));
        assert!(why(&[mac("Mini", true, true, "old")]).contains("Update Codealong on Mini"));
        assert!(why(&[mac("Mini", true, true, "old"), mac("Studio", true, false, "new")]).contains("off on Studio"));
    }
}
