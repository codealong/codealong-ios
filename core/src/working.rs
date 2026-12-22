//! A row under Working keeps its place while it stays there, as the Mac's Sessions has it
//! (SessionsView.tsx `WorkingHeld`, since 0.59). They're listed the longest at work first, and the
//! time that goes by moves under a session that never left: as its helpers start and report (it's
//! waited on them since), as it goes from waiting on them to working itself, or as a turn starts
//! on the heels of the last. So the list goes by when each row came under Working.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::{helpers, inbox_order, raised_order, status_at, InboxSection, SessionRow};

/// When each row under Working came there, by its key, as the list last had it.
#[derive(Default)]
pub(crate) struct Working(HashMap<String, i64>);

impl Working {
    /// Takes `rows` as the list has them now, every project's: which project it's narrowed to
    /// moves nothing. A row still under Working keeps the time it had, and one that came there goes
    /// by when its status began: a new turn's at the end, and one its helper's question took to
    /// Needs you where it was, since it never stopped working. The rest are let go.
    pub(crate) fn listed(&mut self, rows: &[SessionRow], now: i64) {
        let rows: Vec<&SessionRow> = rows.iter().filter(|r| !r.archived).collect();
        let heads = helpers::families(&rows, |r| crate::quick::within_a_day(r, now));
        self.0 = heads
            .iter()
            .map(|r| (r, helpers::lead(r)))
            .filter(|(_, lead)| lead.section == InboxSection::Working)
            .map(|(r, lead)| (r.key.clone(), self.at(r, lead)))
            .collect();
    }

    fn at(&self, row: &SessionRow, lead: &SessionRow) -> i64 {
        self.0.get(&row.key).copied().unwrap_or_else(|| status_at(lead))
    }

    /// The inbox's order (`inbox_order`) of two rows, each with the session of its family it goes
    /// by (`helpers::lead`), those under Working by when they came there.
    pub(crate) fn order(&self, (a, a_lead): (&SessionRow, &SessionRow), (b, b_lead): (&SessionRow, &SessionRow)) -> Ordering {
        if a_lead.section != InboxSection::Working || b_lead.section != InboxSection::Working {
            return inbox_order(a_lead, b_lead);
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
        held.listed(rows, NOW);
        let list = quick_list_served(rows, &[], project, "", &[], &[], false, NOW, None, held);
        let keys = |rows: &[QuickRow]| rows.iter().map(|r| match r { QuickRow::Session { row, .. } => row.key.clone(), QuickRow::Pr { pr } => pr.key.clone() }).collect();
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
    fn one_moved_to_the_top_leads_and_goes_back_to_its_place() {
        let up = |r: SessionRow| SessionRow { raised: Some(crate::Raised { at: 9, agent: false, says: String::new() }), ..r };
        let mut held = Working::default();
        assert_eq!(list(&mut held, &[working("a", 1), up(working("b", 2)), working("c", 3)]), ["b", "a", "c"]);
        assert_eq!(list(&mut held, &[working("a", 1), working("b", 6), working("c", 3)]), ["a", "b", "c"]);
    }
}
