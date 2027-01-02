//! The mode a session that isn't running goes on in, and the others it can be asked to (the Mac's
//! start.ts `resumeMode`, Macs from 0.70): which it is depends on where it goes on as well as on the
//! one it last ran in, since a harness keeps some modes and not others.

use crate::{builds_since, BotOf, ModeChoice, StartPlace};
use codealong_peer::api;
use codealong_peer::client::Client;
use codealong_peer::model::{ModeKind, SessionMode};

/// The first release whose Mac has a session go on in a mode you pick (`ResumeIn::mode`,
/// `proto::RESUME_MODE`, 4912d691e): one before would go on in another without a word, so none is
/// offered for it, nor sent to it.
const RESUME_MODE_SINCE: (u32, u32, u32) = (0, 70, 0);

/// Whether `device` takes the mode a session goes on in.
pub(crate) fn takes(client: &Client, device: &str) -> bool {
    client.devices().iter().any(|d| (d.key == device || d.short == device) && builds_since(&d.app, RESUME_MODE_SINCE))
}

/// The modes a session can go on in at one of its account's places, as its Mac says
/// (`api::ResumeModes`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ResumeModes {
    /// In its harness's order, each with the id it's asked for by.
    pub offered: Vec<ModeChoice>,
    /// The ones, by id, that a session that last ran in one goes on in.
    pub kept: Vec<String>,
    /// The one, by id, that any other goes on in; none where nothing says.
    pub otherwise: Option<String>,
}

impl From<&api::ResumeModes> for ResumeModes {
    fn from(m: &api::ResumeModes) -> ResumeModes {
        ResumeModes { offered: m.offered.iter().map(ModeChoice::from).collect(), kept: m.kept.clone(), otherwise: m.otherwise.clone() }
    }
}

/// What a session that isn't running goes on in (`resume_mode_at`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ResumeMode {
    pub offered: Vec<ModeChoice>,
    /// The one it goes on in: the one picked, while its place offers it; none where nothing says.
    pub now: Option<ModeChoice>,
    /// The one to ask its Mac for, by its id: none unless you picked it.
    pub asked: Option<String>,
}

/// What a session that last ran in `ran` goes on in at `place`, with `picked` picked (a mode's id).
/// None where that place offers no modes, and for a session of a `bot` that asks before it changes
/// anything, which does so whatever mode it's in.
#[uniffi::export]
pub fn resume_mode_at(place: StartPlace, ran: Option<ModeChoice>, bot: Option<BotOf>, picked: Option<String>) -> Option<ResumeMode> {
    let modes = place.modes.filter(|m| !m.offered.is_empty() && !bot.is_some_and(|b| b.asks_first))?;
    let of = |id: &str| modes.offered.iter().find(|m| !m.id.is_empty() && m.id == id).cloned();
    let asked = picked.and_then(|id| of(&id));
    // By the rule its Mac goes by, which reads only a mode's id and name.
    let named = |m: &ModeChoice| SessionMode { kind: ModeKind::Other, label: m.label.clone(), detail: String::new(), id: m.id.clone(), expected: false };
    let by_itself = api::ResumeModes { offered: modes.offered.iter().map(named).collect(), kept: modes.kept.clone(), otherwise: modes.otherwise.clone() };
    let now = asked.clone().or_else(|| by_itself.goes_on_in(ran.as_ref().map(named).as_ref()).and_then(|m| of(&m.id)));
    Some(ResumeMode { offered: modes.offered, now, asked: asked.map(|m| m.id) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(id: &str, label: &str) -> ModeChoice {
        ModeChoice { id: id.into(), label: label.into(), detail: String::new(), kind: "other".into(), expected: false }
    }

    fn place(modes: Option<ResumeModes>) -> StartPlace {
        StartPlace { id: "terminal".into(), label: "Terminal".into(), behind: false, isolates_in: Vec::new(), new_worktree_by: None, takes_model: true, note: String::new(), modes }
    }

    #[test]
    fn a_session_goes_on_in_the_mode_its_place_keeps_unless_you_pick_one() {
        let offered = vec![mode("default", "Manual"), mode("acceptEdits", "Accept edits"), mode("plan", "Plan")];
        let at = |ran: Option<&str>, picked: Option<&str>| {
            let p = place(Some(ResumeModes { offered: offered.clone(), kept: vec!["plan".into()], otherwise: Some("default".into()) }));
            // A record names the mode it ran in with no id.
            let m = resume_mode_at(p, ran.map(|l| mode("", l)), None, picked.map(String::from)).unwrap();
            (m.now.map(|m| m.id).unwrap_or_default(), m.asked)
        };
        assert_eq!(at(Some("Plan"), None), ("plan".into(), None));
        // One this place doesn't keep, or that nothing says, goes on in the other.
        assert_eq!(at(Some("Accept edits"), None), ("default".into(), None));
        assert_eq!(at(None, None), ("default".into(), None));
        assert_eq!(at(Some("Plan"), Some("acceptEdits")), ("acceptEdits".into(), Some("acceptEdits".into())));
        // Picked for another place, it's dropped where this one doesn't offer it.
        assert_eq!(at(Some("Plan"), Some("bypassPermissions")), ("plan".into(), None));
    }

    #[test]
    fn no_mode_is_offered_where_a_place_has_none_or_a_bot_always_asks() {
        let modes = ResumeModes { offered: vec![mode("default", "Manual")], kept: vec![], otherwise: None };
        assert_eq!(resume_mode_at(place(None), None, None, Some("plan".into())), None);
        let bot = |asks_first: bool| Some(BotOf::from(&codealong_peer::model::SessionBot { asks_first, current: true, ..Default::default() }));
        assert_eq!(resume_mode_at(place(Some(modes.clone())), None, bot(true), None), None);
        // Nothing says which it goes on in by itself.
        assert_eq!(resume_mode_at(place(Some(modes)), Some(mode("", "Plan")), bot(false), None).unwrap().now, None);
    }
}
