//! The shell commands an agent gave a schedule, which wait for you to allow them once
//! (`api::Pending::schedule`, Macs from 0.70; the main repo's schedules/asks.rs, ScheduleAsk.tsx):
//! what the schedule is, when it runs, and each command whole under what it's for. The session is
//! asked about once the turn it asked in is over, so nothing of it is held up meanwhile: what you
//! write to it goes as any message does, and the ask stays until you answer it.

use codealong_peer::api;
use codealong_peer::model::{Need, Session, SCHEDULE_ASKS};

/// What the card of a schedule's commands shows (`Pending::schedule`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ScheduleAsk {
    /// "Run on a schedule on MacBook Pro": its Mac's, as the Mac's windows head another's.
    pub head: String,
    pub name: String,
    /// When it runs, and what it does besides: "every weekday at 9:00 · Wakes the bot “Kestrel”".
    pub runs: String,
    /// Its commands, in the order they run.
    pub commands: Vec<ScheduleCommand>,
    /// Where they run, and as whom.
    pub says: String,
    /// What Deny and Allow do.
    pub denies: String,
    pub allows: String,
}

/// A shell command a schedule runs, whole.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ScheduleCommand {
    /// What it's for ("Watch", "Check before each run"); none for a schedule's only command of its
    /// own, which doesn't need it said.
    pub says: Option<String>,
    pub command: String,
}

/// The card for `a`, a schedule of the Mac named `mac`.
pub(crate) fn schedule_ask(a: &api::ScheduleAsk, mac: &str) -> ScheduleAsk {
    let plain = matches!(a.commands.as_slice(), [only] if only.says == "Run");
    let joined = |parts: [Option<&str>; 2], by: &str| parts.into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(by);
    ScheduleAsk {
        head: format!("Run on a schedule on {mac}"),
        name: a.name.clone(),
        runs: joined([Some(&a.when), a.does.as_deref()], " \u{b7} "),
        commands: a.commands.iter().map(|c| ScheduleCommand { says: (!plain).then(|| c.says.clone()), command: c.command.clone() }).collect(),
        says: format!("In {}, as you, outside any sandbox. Its runs don\u{2019}t ask again.", joined([Some(&a.cwd), a.machines.as_deref()], " ")),
        denies: "Keeps the schedule off: its agent is told".into(),
        allows: "Lets the schedule run by itself from now on".into(),
    }
}

/// Whether a schedule's commands are all `s` waits on you for (the Mac's board.rs
/// `only_schedule_asks`): its Mac lays that only over one that waits at no prompt.
pub(crate) fn only_schedule_asks(s: &Session) -> bool {
    s.need() == Some(Need::Approval) && s.excerpt.as_deref().is_some_and(|e| e.starts_with(SCHEDULE_ASKS))
}

/// Whether `s` waits on you at a prompt, where what's typed would answer it (board.rs
/// `waits_on_you`).
pub(crate) fn at_a_prompt(s: &Session) -> bool {
    s.waits_at_a_prompt() && !only_schedule_asks(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model::{Harness, Status};

    fn command(says: &str, command: &str) -> api::ScheduleCommand {
        api::ScheduleCommand { says: says.into(), command: command.into() }
    }

    #[test]
    fn a_schedules_card_has_each_command_whole_under_what_its_for() {
        let one = api::ScheduleAsk { id: "s-1".into(), name: "Nightly build".into(), when: "every day at 2:00".into(), cwd: "~/projects/northwind-app".into(), commands: vec![command("Run", "make nightly")], ..Default::default() };
        let card = schedule_ask(&one, "Studio");
        assert_eq!((card.head.as_str(), card.name.as_str(), card.runs.as_str()), ("Run on a schedule on Studio", "Nightly build", "every day at 2:00"));
        // A schedule's only command of its own needs no word of what it's for.
        assert_eq!(card.commands, [ScheduleCommand { says: None, command: "make nightly".into() }]);
        assert_eq!(card.says, "In ~/projects/northwind-app, as you, outside any sandbox. Its runs don\u{2019}t ask again.");
        // One that's no run of its own says so though it's alone, as do several.
        let watch = api::ScheduleAsk { does: Some("Wakes the bot \u{201c}Kestrel\u{201d}".into()), machines: Some("on each of your machines".into()), commands: vec![command("Watch", "git fetch\ngit log -1")], ..one.clone() };
        let card = schedule_ask(&watch, "Studio");
        assert_eq!(card.runs, "every day at 2:00 \u{b7} Wakes the bot \u{201c}Kestrel\u{201d}");
        assert_eq!(card.commands, [ScheduleCommand { says: Some("Watch".into()), command: "git fetch\ngit log -1".into() }]);
        assert_eq!(card.says, "In ~/projects/northwind-app on each of your machines, as you, outside any sandbox. Its runs don\u{2019}t ask again.");
        let both = api::ScheduleAsk { commands: vec![command("Check before each run", "test -f ready"), command("Run", "make nightly")], ..one };
        assert_eq!(schedule_ask(&both, "Studio").commands.iter().map(|c| c.says.as_deref()).collect::<Vec<_>>(), [Some("Check before each run"), Some("Run")]);
    }

    #[test]
    fn a_session_whose_schedule_asks_is_at_no_prompt() {
        let s = |excerpt: &str| Session { status: Status::Needs, excerpt: Some(excerpt.into()), ..Session::new(Harness::Claude, "claude", "s") };
        let asks = s(&format!("{SCHEDULE_ASKS}`make nightly` \u{b7} every day at 2:00, in ~/projects/northwind-app"));
        assert!(only_schedule_asks(&asks) && !at_a_prompt(&asks));
        let call = s("Bash \u{b7} `make nightly`");
        assert!(!only_schedule_asks(&call) && at_a_prompt(&call));
        // What a finished turn last said is no ask, whatever its words.
        assert!(!only_schedule_asks(&Session { status: Status::Unread, ..asks }));
    }
}
