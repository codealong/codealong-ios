//! Auto snooze, as the Mac's Snooze offers it first (snooze.ts `autoSnooze` and `autoPrSnooze`,
//! which its engine's autosnooze.rs mirrors): a time, and sometimes an event that ends the snooze
//! sooner (`SnoozeWake`), picked from what's known of a session or a PR in three tiers. First what
//! can't be argued with (a usage limit, a day an agent tagged, checks still running, a turn under
//! way, a job left running); then Jev's read (a day its reply put the work off to, or how long to
//! leave it); and last a default by where it stands and the time of day.
//!
//! Times of day come from the phone's own calendar (`SnoozeClock`, which Swift fills in), so the
//! core picks which of them a snooze runs to and Swift's calendar says when that is.

use codealong_peer::model::{self, Pr, PrState, Session, Status as PeerStatus};

use crate::PrRow;

const MIN: i64 = 60 * 1000;
const HOUR: i64 = 60 * MIN;
/// A `15m` or `30m` read of a turn older than this is stale, and the default goes in its place
/// (snooze.ts `STALE_SHORT`).
const STALE_SHORT: i64 = 2 * HOUR;
/// How sure Jev's read of how long to leave it must be to stand (snooze.ts `SNOOZE_FOR_MIN_P`).
const SNOOZE_FOR_MIN_P: f64 = 0.45;
/// Before this hour it's still the small hours, and after five in the afternoon it's evening: a
/// snooze then runs to the next morning (snooze.ts `SMALL_HOURS`, `EVENING`).
const SMALL_HOURS: u32 = 5;
const EVENING: u32 = 17;
/// Three hours asked for at or after this hour runs to the next morning instead, rather than end
/// late at night (snooze.ts `LATE_THREE_HOUR`).
const LATE_THREE_HOUR: u32 = 18;

/// What ends a snooze before its time, which is then the latest it runs to (`model::SnoozeWake`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeWake {
    /// Its account has room again.
    Room,
    /// The checks running on its PR finished, passing or failing.
    ChecksDone,
    /// Something happened on its PR: commits, reviews, comments, or it merged or closed.
    PrActivity,
    /// The turn it was taking when it was snoozed ended.
    TurnDone,
}

impl From<model::SnoozeWake> for SnoozeWake {
    fn from(w: model::SnoozeWake) -> SnoozeWake {
        match w {
            model::SnoozeWake::Room => SnoozeWake::Room,
            model::SnoozeWake::ChecksDone => SnoozeWake::ChecksDone,
            model::SnoozeWake::PrActivity => SnoozeWake::PrActivity,
            model::SnoozeWake::TurnDone => SnoozeWake::TurnDone,
        }
    }
}

impl From<SnoozeWake> for model::SnoozeWake {
    fn from(w: SnoozeWake) -> model::SnoozeWake {
        match w {
            SnoozeWake::Room => model::SnoozeWake::Room,
            SnoozeWake::ChecksDone => model::SnoozeWake::ChecksDone,
            SnoozeWake::PrActivity => model::SnoozeWake::PrActivity,
            SnoozeWake::TurnDone => model::SnoozeWake::TurnDone,
        }
    }
}

/// Now, and the times of day a snooze can run to, by the phone's calendar and time zone (Swift's
/// `Snooze.clock`), the same ones its Snooze menus offer.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnoozeClock {
    pub now: i64,
    /// The hour now, 0 to 23.
    pub hour: u32,
    /// Five this afternoon, while that's an hour off or more and it isn't the small hours.
    pub evening: Option<i64>,
    /// Nine the next morning: this morning's in the small hours.
    pub morning: i64,
    /// Nine on the Monday after `morning`.
    pub week: i64,
}

/// What Auto snooze picks for a session or a PR, offered first in its Snooze menu.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct AutoSnooze {
    pub until: i64,
    /// What ends it sooner, where something does.
    pub wake: Option<SnoozeWake>,
    /// Its line in the menu, the time as `{at:<ms>}` where it says one, as the Mac's menu has it
    /// (snooze.ts `timesMenu`): "Auto · For 1 hour", "Auto · Until CI finishes", "Auto · Until
    /// {at:…}, as Jev read its reply".
    pub label: String,
    /// Why, in a few words, under it: "CI checks are running on PR #12 (30 minutes at most)".
    pub why: String,
}

/// A pick before its words go on: its time and what ends it sooner, its words after "Auto · ",
/// and why, as the Mac's tooltip says it (lower case, said after something).
struct Pick {
    until: i64,
    wake: Option<SnoozeWake>,
    label: String,
    why: String,
}

impl Pick {
    fn new(until: i64, label: impl Into<String>, why: impl Into<String>) -> Pick {
        Pick { until, wake: None, label: label.into(), why: why.into() }
    }

    fn waking(self, wake: SnoozeWake) -> Pick {
        Pick { wake: Some(wake), ..self }
    }

    fn until(at: i64, why: impl Into<String>) -> Pick {
        Pick::new(at, format!("Until {{at:{at}}}"), why)
    }

    /// As the menu says it: a reader's read or a limit's lift goes after the time, as the Mac's
    /// `timesMenu` puts it (`detail`); the rest only under it.
    fn said(self) -> AutoSnooze {
        let detail = if self.why.starts_with("as ") || self.why == "when its limit lifts" { format!(", {}", self.why) } else { String::new() };
        let mut why = self.why;
        if let Some(first) = why.get(..1) {
            why.replace_range(..1, &first.to_uppercase());
        }
        AutoSnooze { until: self.until, wake: self.wake, label: format!("Auto \u{b7} {}{detail}", self.label), why }
    }
}

/// Three hours from now, or the next morning from six in the evening on (snooze.ts
/// `threeHoursOrMorning`).
fn three_hours_or_morning(c: &SnoozeClock, why: impl Into<String>) -> Pick {
    if c.hour >= LATE_THREE_HOUR {
        Pick::until(c.morning, why)
    } else {
        Pick::new(c.now + 3 * HOUR, "For 3 hours", why)
    }
}

/// What a session's read says to leave it for (`SessionInsight::snooze_for`), by the clock
/// (snooze.ts `resolveBucket`); none for a word it doesn't know.
fn bucket(word: &str, c: &SnoozeClock, why: &str) -> Option<Pick> {
    Some(match word {
        "15m" => Pick::new(c.now + 15 * MIN, "For 15 minutes", why),
        "30m" => Pick::new(c.now + 30 * MIN, "For 30 minutes", why),
        "1h" => Pick::new(c.now + HOUR, "For 1 hour", why),
        "3h" => three_hours_or_morning(c, why),
        "evening" => Pick::until(c.evening.unwrap_or(c.morning), why),
        "tomorrow" => Pick::until(c.morning, why),
        "week" => Pick::until(c.week, why),
        _ => return None,
    })
}

/// Late in the day, or in the small hours, the next morning; else three hours (`unread` and a
/// large PR's, in snooze.ts).
fn later_today_or_morning(c: &SnoozeClock, today: &str, morning: &str) -> Pick {
    if c.hour >= EVENING || c.hour < SMALL_HOURS {
        Pick::until(c.morning, morning)
    } else {
        Pick::new(c.now + 3 * HOUR, "For 3 hours", today)
    }
}

/// Who read a reply as putting its work off (insights.ts `readerOf`): the agent that tagged it,
/// by its session's title, else Jev.
fn reader(insight: &model::SessionInsight) -> &str {
    match insight.by.as_ref().filter(|_| !insight.waits_by_jev) {
        None => "Jev",
        Some(_) => insight.by_title.as_deref().filter(|t| !t.is_empty()).unwrap_or("an agent"),
    }
}

/// Auto snooze for a session (snooze.ts `autoSnooze`), its worktree's PR `pr` where it has one.
pub(crate) fn for_session(s: &Session, pr: Option<&Pr>, c: &SnoozeClock) -> AutoSnooze {
    session_pick(s, pr, c).said()
}

fn session_pick(s: &Session, pr: Option<&Pr>, c: &SnoozeClock) -> Pick {
    let now = c.now;
    // A bot's open questions outlast its turn, even when you snooze it again.
    let status = if s.status == PeerStatus::Working && s.bot.as_ref().is_some_and(|b| b.current && b.asked_at.is_some()) { PeerStatus::Needs } else { s.status };
    let working = s.status == PeerStatus::Working;
    let worth = |t: i64| t - now >= crate::SNOOZE_WORTH_MS;
    // Until its usage limit lifts, or its account has room again where that can come sooner.
    if let Some(limit) = s.limit.as_ref().filter(|_| !working) {
        let latest = limit.resets_at.unwrap_or(limit.at + crate::ROOM_LONGEST_MS);
        if worth(latest) {
            if limit.spend_capped || limit.resets_at.is_none() {
                return Pick::new(latest, "Until it has room", "until its account has room again").waking(SnoozeWake::Room);
            }
            return Pick::until(latest, "when its limit lifts");
        }
    }
    let insight = s.insight.as_ref();
    // A day an agent tagged its reply with.
    if let Some(i) = insight.filter(|i| i.by.is_some() && !i.waits_by_jev) {
        if let Some(until) = i.waits_until.filter(|&t| worth(t)) {
            return Pick::until(until, format!("as {} read its reply", reader(i)));
        }
    }
    let open = pr.filter(|p| !matches!(p.state, PrState::Merged | PrState::Closed));
    if let Some(p) = open.filter(|p| p.checks.pending > 0) {
        return Pick::new(now + 30 * MIN, "Until CI finishes", format!("CI checks are running on PR #{} (30 minutes at most)", p.number)).waking(SnoozeWake::ChecksDone);
    }
    if status == PeerStatus::Working && s.agents.is_empty() && s.background.is_none() {
        return Pick::new(now + 30 * MIN, "Until turn ends", "it wakes when this turn ends (30 minutes at most)").waking(SnoozeWake::TurnDone);
    }
    if s.background.is_some() {
        match insight.and_then(|i| i.background.as_deref()) {
            Some("job") => return Pick::new(now + 30 * MIN, "For 30 minutes", "a background job is running"),
            Some("polling") => return Pick::new(now + 30 * MIN, "For 30 minutes", "a background command is polling"),
            _ => {}
        }
    }
    // A day Jev read its reply as putting the work off to.
    if let Some(until) = insight.and_then(|i| i.waits_until).filter(|&t| worth(t)) {
        return Pick::until(until, "as Jev read its reply");
    }
    // Its PR out for review, with nothing failing: something happening on it ends a longer snooze.
    let in_review = pr.filter(|p| p.state == PrState::Open && p.checks.failed == 0);
    if let Some((word, sure)) = insight.and_then(|i| Some((i.snooze_for.as_deref()?, i.snooze_for_p.unwrap_or(1.0)))) {
        let short = matches!(word, "15m" | "30m");
        let stale = short && s.background.is_none() && now - s.last_activity > STALE_SHORT;
        if sure >= SNOOZE_FOR_MIN_P && !stale {
            let wakes = in_review.filter(|_| matches!(word, "3h" | "evening" | "tomorrow"));
            let why = wakes.map_or_else(|| "from what the session says".to_string(), |p| format!("from what the session says; it wakes sooner on activity on PR #{}", p.number));
            if let Some(pick) = bucket(word, c, &why) {
                return match wakes {
                    Some(_) => pick.waking(SnoozeWake::PrActivity),
                    None => pick,
                };
            }
        }
    }
    if let Some(p) = in_review {
        return three_hours_or_morning(c, format!("waiting on review of PR #{}; it wakes sooner on activity", p.number)).waking(SnoozeWake::PrActivity);
    }
    match status {
        PeerStatus::Needs | PeerStatus::Error => Pick::new(now + HOUR, "For 1 hour", "the usual for a session that needs you"),
        PeerStatus::Working => Pick::new(now + 30 * MIN, "Until turn ends", "it wakes when this turn ends (30 minutes at most)").waking(SnoozeWake::TurnDone),
        PeerStatus::Unread => later_today_or_morning(c, "to come back to later today", "to come back to in the morning"),
        _ => Pick::until(c.morning, "to come back to in the morning"),
    }
}

/// Auto snooze for your review of an open PR (snooze.ts `autoPrSnooze`). The phone snoozes only a
/// review asked of you, so the Mac's hour for one of yours waiting to merge never comes up here.
pub(crate) fn for_pr(pr: &PrRow, c: &SnoozeClock) -> AutoSnooze {
    let number = pr.number;
    let now = c.now;
    let pick = if pr.pending > 0 {
        Pick::new(now + 30 * MIN, "Until CI finishes", format!("CI checks are running on #{number} (30 minutes at most)")).waking(SnoozeWake::ChecksDone)
    } else if pr.failing > 0 {
        three_hours_or_morning(c, format!("checks are failing on #{number}; it wakes sooner on new commits")).waking(SnoozeWake::PrActivity)
    } else if pr.state == "draft" {
        Pick::until(c.morning, format!("#{number} is a draft; it wakes sooner when it changes")).waking(SnoozeWake::PrActivity)
    } else if pr.additions + pr.deletions >= 500 || pr.changed_files >= 15 {
        let why = format!("#{number} is large; it wakes sooner when it changes");
        later_today_or_morning(c, &why, &why).waking(SnoozeWake::PrActivity)
    } else {
        Pick::new(now + HOUR, "For 1 hour", format!("your review of #{number} is asked for; it wakes sooner when it changes")).waking(SnoozeWake::PrActivity)
    };
    pick.said()
}

/// When a snooze ends, in words to go after "until", the time as `{at:<ms>}` (snooze.ts
/// `snoozedWords`): its time, "it has room", "CI finishes", "turn ends", or its time "or PR
/// activity".
#[uniffi::export]
pub fn snooze_ends(until: i64, wake: Option<SnoozeWake>) -> String {
    match wake {
        Some(SnoozeWake::Room) => "it has room".into(),
        Some(SnoozeWake::ChecksDone) => "CI finishes".into(),
        Some(SnoozeWake::TurnDone) => "turn ends".into(),
        Some(SnoozeWake::PrActivity) => format!("{{at:{until}}} or PR activity"),
        None => format!("{{at:{until}}}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model::{Checks, Harness, Merge, SessionInsight, SessionLimit};

    const NOW: i64 = 1_800_000_000_000;

    /// 2 PM, with 5 PM three hours off.
    fn afternoon() -> SnoozeClock {
        SnoozeClock { now: NOW, hour: 14, evening: Some(NOW + 3 * HOUR), morning: NOW + 19 * HOUR, week: NOW + 4 * 24 * HOUR }
    }

    fn session(status: PeerStatus) -> Session {
        Session { status, last_activity: NOW - MIN, ..Session::new(Harness::Claude, "claude", "a") }
    }

    fn pr(state: PrState, pending: u32, failed: u32) -> Pr {
        Pr { number: 12, title: "Fix it".into(), url: String::new(), state, checks: Checks { pending, failed, ..Checks::default() }, merge: Merge::default(), updated_at: NOW, merged_at: None, closed_at: None, stale_approval: None }
    }

    fn read(f: impl FnOnce(&mut SessionInsight)) -> Option<SessionInsight> {
        let mut i = SessionInsight::default();
        f(&mut i);
        Some(i)
    }

    #[test]
    fn a_limit_comes_first_then_a_tagged_day_then_checks_then_a_turn_under_way() {
        let c = afternoon();
        let limit = SessionLimit { resets_at: Some(NOW + 2 * HOUR), at: NOW - HOUR, ..SessionLimit::default() };
        let limited = Session { limit: Some(limit.clone()), ..session(PeerStatus::Idle) };
        let a = for_session(&limited, Some(&pr(PrState::Open, 2, 0)), &c);
        assert_eq!((a.until, a.wake, a.label.as_str()), (NOW + 2 * HOUR, None, format!("Auto \u{b7} Until {{at:{}}}, when its limit lifts", NOW + 2 * HOUR).as_str()));
        assert_eq!(a.why, "When its limit lifts");
        let capped = Session { limit: Some(SessionLimit { spend_capped: true, ..limit }), ..session(PeerStatus::Idle) };
        let a = for_session(&capped, None, &c);
        assert_eq!((a.wake, a.label.as_str()), (Some(SnoozeWake::Room), "Auto \u{b7} Until it has room"));

        let tagged = Session { insight: read(|i| (i.by, i.by_title, i.waits_until) = (Some("claude:claude:boss".into()), Some("Lead the docs".into()), Some(NOW + 20 * HOUR))), ..session(PeerStatus::Unread) };
        assert_eq!(for_session(&tagged, Some(&pr(PrState::Open, 2, 0)), &c).label, format!("Auto \u{b7} Until {{at:{}}}, as Lead the docs read its reply", NOW + 20 * HOUR));

        let a = for_session(&session(PeerStatus::Unread), Some(&pr(PrState::Open, 2, 0)), &c);
        assert_eq!((a.until, a.wake, a.label.as_str()), (NOW + 30 * MIN, Some(SnoozeWake::ChecksDone), "Auto \u{b7} Until CI finishes"));
        assert_eq!(a.why, "CI checks are running on PR #12 (30 minutes at most)");
        // A merged PR's checks are nothing to wait on.
        assert_ne!(for_session(&session(PeerStatus::Unread), Some(&pr(PrState::Merged, 2, 0)), &c).wake, Some(SnoozeWake::ChecksDone));

        let a = for_session(&session(PeerStatus::Working), None, &c);
        assert_eq!((a.wake, a.label.as_str()), (Some(SnoozeWake::TurnDone), "Auto \u{b7} Until turn ends"));
        // A bot's open question outlasts its turn, however often you snooze it.
        let bot = |current| Session { bot: Some(codealong_peer::model::SessionBot { id: "b-1".into(), current, asked_at: Some(NOW - MIN), ..Default::default() }), ..session(PeerStatus::Working) };
        let a = for_session(&bot(true), None, &c);
        assert_eq!((a.until, a.wake, a.label.as_str()), (NOW + HOUR, None, "Auto \u{b7} For 1 hour"));
        assert_eq!(for_session(&bot(false), None, &c).wake, Some(SnoozeWake::TurnDone), "a session it had before");
        // A limit while it works again is no reason.
        let working = Session { limit: Some(SessionLimit { resets_at: Some(NOW + 2 * HOUR), ..SessionLimit::default() }), ..session(PeerStatus::Working) };
        assert_eq!(for_session(&working, None, &c).wake, Some(SnoozeWake::TurnDone));
        // One working only on what it left running in the background is left for half an hour.
        let job = Session { background: Some("cargo build".into()), insight: read(|i| i.background = Some("job".into())), ..session(PeerStatus::Working) };
        let a = for_session(&job, None, &c);
        assert_eq!((a.until, a.wake, a.why.as_str()), (NOW + 30 * MIN, None, "A background job is running"));
    }

    #[test]
    fn jevs_read_goes_next_where_its_sure_and_fresh() {
        let c = afternoon();
        let day = Session { insight: read(|i| i.waits_until = Some(NOW + 20 * HOUR)), ..session(PeerStatus::Unread) };
        assert_eq!(for_session(&day, None, &c).label, format!("Auto \u{b7} Until {{at:{}}}, as Jev read its reply", NOW + 20 * HOUR));

        let leave = |word: &str, p: f64, last: i64| Session { last_activity: last, insight: read(|i| (i.snooze_for, i.snooze_for_p) = (Some(word.into()), Some(p))), ..session(PeerStatus::Unread) };
        let a = for_session(&leave("15m", 0.8, NOW - MIN), None, &c);
        assert_eq!((a.until, a.label.as_str(), a.why.as_str()), (NOW + 15 * MIN, "Auto \u{b7} For 15 minutes", "From what the session says"));
        // A short wait read of a turn hours ago, or a read it isn't sure of, gives way to the default.
        assert_eq!(for_session(&leave("15m", 0.8, NOW - 3 * HOUR), None, &c).until, NOW + 3 * HOUR);
        assert_eq!(for_session(&leave("1h", 0.3, NOW - MIN), None, &c).until, NOW + 3 * HOUR);
        // Its PR out for review wakes a longer one sooner.
        let a = for_session(&leave("3h", 0.75, NOW - MIN), Some(&pr(PrState::Open, 0, 0)), &c);
        assert_eq!((a.until, a.wake), (NOW + 3 * HOUR, Some(SnoozeWake::PrActivity)));
        assert_eq!(a.why, "From what the session says; it wakes sooner on activity on PR #12");
        assert_eq!(for_session(&leave("evening", 0.9, NOW - MIN), None, &c).until, NOW + 3 * HOUR);
        assert_eq!(for_session(&leave("week", 0.9, NOW - MIN), None, &c).until, c.week);
        // Three hours asked for late in the day runs to the morning.
        let late = SnoozeClock { hour: 19, evening: None, ..afternoon() };
        assert_eq!(for_session(&leave("3h", 0.9, NOW - MIN), None, &late).until, late.morning);
        assert_eq!(for_session(&leave("evening", 0.9, NOW - MIN), None, &late).until, late.morning);
    }

    #[test]
    fn otherwise_it_goes_by_where_it_stands_and_the_time_of_day() {
        let c = afternoon();
        let a = for_session(&session(PeerStatus::Unread), Some(&pr(PrState::Open, 0, 0)), &c);
        assert_eq!((a.until, a.wake), (NOW + 3 * HOUR, Some(SnoozeWake::PrActivity)));
        assert_eq!(for_session(&session(PeerStatus::Needs), None, &c).until, NOW + HOUR);
        assert_eq!(for_session(&session(PeerStatus::Error), Some(&pr(PrState::Open, 0, 1)), &c).until, NOW + HOUR);
        assert_eq!(for_session(&session(PeerStatus::Unread), None, &c).until, NOW + 3 * HOUR);
        let evening = SnoozeClock { hour: 20, evening: None, ..afternoon() };
        assert_eq!(for_session(&session(PeerStatus::Unread), None, &evening).until, evening.morning);
        let a = for_session(&session(PeerStatus::Idle), None, &c);
        assert_eq!((a.until, a.label.as_str()), (c.morning, format!("Auto \u{b7} Until {{at:{}}}", c.morning).as_str()));
    }

    #[test]
    fn a_reviews_snooze_goes_by_its_checks_draft_and_size() {
        let c = afternoon();
        let row = |state: &str, pending: u32, failing: u32, additions: u64| PrRow { state: state.into(), pending, failing, additions, review_requested: true, ..crate::quick::tests::pr_row("o/r#12", "Fix it", true) };
        let a = for_pr(&PrRow { number: 12, ..row("open", 1, 0, 10) }, &c);
        assert_eq!((a.until, a.wake, a.label.as_str()), (NOW + 30 * MIN, Some(SnoozeWake::ChecksDone), "Auto \u{b7} Until CI finishes"));
        let a = for_pr(&PrRow { number: 12, ..row("open", 0, 1, 10) }, &c);
        assert_eq!((a.until, a.wake), (NOW + 3 * HOUR, Some(SnoozeWake::PrActivity)));
        assert_eq!(for_pr(&row("draft", 0, 0, 10), &c).until, c.morning);
        assert_eq!(for_pr(&row("open", 0, 0, 600), &c).until, NOW + 3 * HOUR);
        let a = for_pr(&PrRow { number: 12, ..row("open", 0, 0, 10) }, &c);
        assert_eq!((a.until, a.wake, a.label.as_str()), (NOW + HOUR, Some(SnoozeWake::PrActivity), "Auto \u{b7} For 1 hour"));
        assert_eq!(a.why, "Your review of #12 is asked for; it wakes sooner when it changes");
    }

    #[test]
    fn a_snooze_says_what_ends_it() {
        assert_eq!(snooze_ends(5, None), "{at:5}");
        assert_eq!(snooze_ends(5, Some(SnoozeWake::Room)), "it has room");
        assert_eq!(snooze_ends(5, Some(SnoozeWake::ChecksDone)), "CI finishes");
        assert_eq!(snooze_ends(5, Some(SnoozeWake::TurnDone)), "turn ends");
        assert_eq!(snooze_ends(5, Some(SnoozeWake::PrActivity)), "{at:5} or PR activity");
    }
}
