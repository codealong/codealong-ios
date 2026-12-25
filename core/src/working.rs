//! A row under Working keeps its place while it stays there, as the Mac's Sessions has it
//! (SessionsView.tsx `WorkingHeld`, since 0.59). They're listed the longest at work first, and the
//! time that goes by moves under a session that never left: as its helpers start and report (it's
//! waited on them since), as it goes from waiting on them to working itself, or as a turn starts
//! on the heels of the last. So the list goes by when each row came under Working.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::{helpers, inbox_order_by, raised_order, status_at, InboxSection, SessionRow};

/// When each row under Working came there, by its key, as the list last had it: under each
/// project, and under all of them (empty). A family can be under Working in one and not in
/// another, whose helper's question, or work, isn't listed there.
#[derive(Default)]
pub(crate) struct Working {
    held: HashMap<String, HashMap<String, i64>>,
    /// The project the list is narrowed to, whose places `order` and `at` go by.
    project: String,
    /// What waits on you is listed the latest first, as the queue goes (`QueueOrder::newest_first`).
    pub(crate) newest_first: bool,
}

impl Working {
    /// Takes `rows`, every project's, as the list has them now, narrowed to `project` (empty for
    /// all): every project's places are kept up with, so narrowing it moves nothing. A row still under Working keeps the
    /// time it had, and one that came there goes by when its status began: a new turn's at the end,
    /// and one its helper's question took to Needs you where it was, since it never stopped
    /// working. The rest are let go, those listed apart as pinned or hearing a meeting too.
    pub(crate) fn listed(&mut self, rows: &[SessionRow], project: &str, now: i64) {
        let mut under: HashMap<&str, Vec<&SessionRow>> = HashMap::new();
        for r in rows.iter().filter(|r| !r.archived) {
            under.entry("").or_default().push(r);
            if !r.project.is_empty() {
                under.entry(&r.project).or_default().push(r);
            }
        }
        let mut next = HashMap::new();
        for (scope, rows) in under {
            self.project = scope.to_string();
            let mut held = HashMap::new();
            for r in helpers::families(&rows, |r| crate::in_inbox(r, now)) {
                let lead = helpers::lead(&r);
                if lead.section == InboxSection::Working && !r.listening && r.pinned.is_none() {
                    held.insert(r.key.clone(), self.at(&r, lead));
                }
            }
            next.insert(scope.to_string(), held);
        }
        (self.held, self.project) = (next, project.to_string());
    }

    /// When `row`, whose family goes by `lead`, came under Working.
    pub(crate) fn at(&self, row: &SessionRow, lead: &SessionRow) -> i64 {
        self.held.get(&self.project).and_then(|h| h.get(&row.key)).copied().unwrap_or_else(|| status_at(lead))
    }

    /// The inbox's order (`inbox_order_by`) of two rows, each with the session of its family it goes
    /// by (`helpers::lead_by`), those under Working by when they came there.
    pub(crate) fn order(&self, (a, a_lead): (&SessionRow, &SessionRow), (b, b_lead): (&SessionRow, &SessionRow)) -> Ordering {
        if a_lead.section != InboxSection::Working || b_lead.section != InboxSection::Working {
            return inbox_order_by(a_lead, b_lead, self.newest_first);
        }
        raised_order(a_lead.raised.as_ref(), b_lead.raised.as_ref()).then_with(|| self.at(a, a_lead).cmp(&self.at(b, b_lead))).then_with(|| a.key.cmp(&b.key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::tests::row;
    use crate::quick::{quick_list_served, QuickGroup, QuickRow};
    use crate::Status;

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;
    const HOUR: i64 = 60 * 60 * 1000;

    fn working(key: &str, hours: i64) -> SessionRow {
        row(key, key, Status::Working, NOW - 10 * HOUR + hours * HOUR)
    }

    /// Its own turn over, waiting on helpers since `hours`.
    fn on_helpers(key: &str, hours: i64) -> SessionRow {
        let at = NOW - 10 * HOUR + hours * HOUR;
        SessionRow { status: Status::Idle, waits_on_helpers: true, section: InboxSection::Working, since: at, ..row(key, key, Status::Idle, at) }
    }

    /// What the list has under Working as it takes `rows`, in `project` (empty for all).
    fn list_in(held: &mut Working, rows: &[SessionRow], project: &str) -> Vec<String> {
        held.listed(rows, project, NOW);
        let list = quick_list_served(rows, &[], project, "", &[], &[], false, NOW, None, held);
        let keys = |rows: &[QuickRow]| rows.iter().map(|r| match r { QuickRow::Session { row, .. } => row.key.clone(), QuickRow::Pr { pr } => pr.key.clone(), QuickRow::Todo { todo } => todo.key.clone() }).collect();
        list.sections.iter().find(|s| s.group == QuickGroup::Working).map(|s| keys(&s.rows)).unwrap_or_default()
    }

    fn list(held: &mut Working, rows: &[SessionRow]) -> Vec<String> {
        list_in(held, rows, "")
    }

    #[test]
    fn a_row_keeps_its_place_as_its_helpers_start_and_report_and_as_it_works_itself_again() {
        let mut held = Working::default();
        assert_eq!(list(&mut held, &[working("a", 1), on_helpers("b", 2), working("c", 3)]), ["a", "b", "c"]);
        // A helper of b's reports and another starts: its wait began later.
        let later = [working("a", 1), on_helpers("b", 4), working("c", 3)];
        assert_eq!(list(&mut Working::default(), &later), ["a", "c", "b"]);
        assert_eq!(list(&mut held, &later), ["a", "b", "c"]);
        assert_eq!(list(&mut held, &[working("a", 1), working("b", 5), working("c", 3)]), ["a", "b", "c"]);
    }

    #[test]
    fn a_turn_on_the_heels_of_the_last_moves_nothing_and_one_that_left_joins_the_end() {
        let mut held = Working::default();
        list(&mut held, &[working("a", 1), working("b", 2), working("c", 3)]);
        // a starts another turn without the list seeing its last end; b's ends, and it waits on you.
        let ended = row("b", "b", Status::Unread, NOW - 6 * HOUR);
        assert!(list(&mut held, &[working("a", 5), ended, working("c", 3)]).is_empty());
        assert_eq!(list(&mut held, &[working("a", 5), working("b", 6), working("c", 3)]), ["a", "c", "b"]);
    }

    #[test]
    fn one_back_from_its_helpers_question_is_where_it_was() {
        let helper = |status: Status, hours: i64| SessionRow { helper_of: Some("a".into()), unattended: true, ..row("h", "h", status, NOW - 10 * HOUR + hours * HOUR) };
        let mut held = Working::default();
        assert_eq!(list(&mut held, &[working("a", 1), working("b", 2), helper(Status::Working, 1)]), ["a", "b"]);
        assert!(list(&mut held, &[working("a", 1), working("b", 2), helper(Status::Needs, 4)]).is_empty());
        assert_eq!(list(&mut held, &[working("a", 1), working("b", 2), helper(Status::Working, 5)]), ["a", "b"]);
    }

    #[test]
    fn narrowing_to_a_project_and_back_moves_nothing_and_what_left_meanwhile_is_let_go() {
        let elsewhere = |hours: i64| SessionRow { project: "Kestrel".into(), ..working("b", hours) };
        let mut held = Working::default();
        list(&mut held, &[working("a", 1), elsewhere(2), working("c", 3)]);
        assert_eq!(list_in(&mut held, &[working("a", 1), elsewhere(4), working("c", 3)], "App"), ["a", "c"]);
        assert_eq!(list(&mut held, &[working("a", 1), elsewhere(5), working("c", 3)]), ["a", "b", "c"]);
        // b's turn ends and another starts while the list shows only App.
        list_in(&mut held, &[working("a", 1), SessionRow { project: "Kestrel".into(), ..row("b", "b", Status::Idle, NOW - 4 * HOUR) }, working("c", 3)], "App");
        assert_eq!(list(&mut held, &[working("a", 1), elsewhere(7), working("c", 3)]), ["a", "c", "b"]);
    }

    #[test]
    fn a_helper_elsewhere_that_needs_you_leaves_its_family_where_it_was_here() {
        let helper = |status: Status| SessionRow { project: "Kestrel".into(), helper_of: Some("a".into()), unattended: true, ..row("h", "h", status, NOW - 6 * HOUR) };
        let mut held = Working::default();
        list_in(&mut held, &[working("a", 1), working("b", 2), helper(Status::Working)], "App");
        for (status, hours) in [(Status::Needs, 4), (Status::Working, 5)] {
            assert_eq!(list_in(&mut held, &[working("a", hours), working("b", 2), helper(status)], "App"), ["a", "b"]);
        }
    }

    #[test]
    fn one_whose_helper_elsewhere_works_on_joins_the_end_here_as_its_next_turn_starts() {
        let helper = SessionRow { project: "Kestrel".into(), helper_of: Some("a".into()), unattended: true, ..row("h", "h", Status::Working, NOW - 9 * HOUR) };
        let mut held = Working::default();
        list_in(&mut held, &[working("a", 1), working("b", 2), helper.clone()], "App");
        list_in(&mut held, &[row("a", "a", Status::Idle, NOW - 7 * HOUR), working("b", 2), helper.clone()], "App");
        let again = [working("a", 4), working("b", 2), helper];
        assert_eq!(list_in(&mut held, &again, "App"), ["b", "a"]);
        // Under all of them it never stopped.
        assert_eq!(list(&mut held, &again), ["a", "b"]);
    }

    #[test]
    fn one_pinned_and_back_goes_by_the_turn_its_on() {
        let pinned = |r: SessionRow| SessionRow { pinned: Some(0), ..r };
        let mut held = Working::default();
        list(&mut held, &[working("a", 1), working("b", 2)]);
        assert_eq!(list(&mut held, &[pinned(working("a", 1)), working("b", 2)]), ["b"]);
        assert_eq!(list(&mut held, &[working("a", 4), working("b", 2)]), ["b", "a"]);
    }

    /// With something waiting on you, what's working is listed with the other sessions, the
    /// newest first, where it keeps its place as well.
    #[test]
    fn among_the_other_sessions_they_keep_their_place_too() {
        let asks = row("n", "n", Status::Needs, NOW - HOUR);
        let mut held = Working::default();
        let mut recent = |rows: &[SessionRow]| {
            held.listed(rows, "", NOW);
            let list = quick_list_served(rows, &[], "", "", &[], &[], false, NOW, None, &held);
            let rows = &list.sections.iter().find(|s| s.group == QuickGroup::Recent).unwrap().rows;
            rows.iter().map(|r| match r { QuickRow::Session { row, .. } => row.key.clone(), QuickRow::Pr { pr } => pr.key.clone(), QuickRow::Todo { todo } => todo.key.clone() }).collect::<Vec<_>>()
        };
        let idle = row("i", "i", Status::Idle, NOW - 8 * HOUR);
        assert_eq!(recent(&[asks.clone(), on_helpers("a", 1), idle.clone(), working("b", 3)]), ["b", "i", "a"]);
        assert_eq!(recent(&[asks, on_helpers("a", 6), idle, working("b", 3)]), ["b", "i", "a"]);
    }

    #[test]
    fn one_moved_to_the_top_leads_and_goes_back_to_its_place() {
        let up = |r: SessionRow| SessionRow { raised: Some(crate::Raised { at: 9, agent: false, says: String::new(), by: None }), ..r };
        let mut held = Working::default();
        assert_eq!(list(&mut held, &[working("a", 1), up(working("b", 2)), working("c", 3)]), ["b", "a", "c"]);
        assert_eq!(list(&mut held, &[working("a", 1), working("b", 6), working("c", 3)]), ["a", "b", "c"]);
    }
}
