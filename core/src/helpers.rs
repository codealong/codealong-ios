//! Sessions lists a helper under the session it works for, as the Mac's boardLists.ts
//! `placeHelpers` and SessionsView.tsx do. The session's own status, and which session the
//! queue takes you to, stay independent of where the family is listed.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::{inbox_order, inbox_order_by, raised_order, InboxSection, SessionRow};

/// A child in the list, with the same actions as a session on its own. The list is flat so
/// SwiftUI can give each helper its own row, even a helper of a helper.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct HelperLine {
    pub row: SessionRow,
    pub depth: u32,
    /// Out of sight until Show finished helpers. An idle session with a working helper stays.
    pub folded: bool,
    /// It's kept apart from your other sessions with the one it's listed under (`SessionRow::incognito`),
    /// whose row says so for both: one an ordinary session started incognito says it itself.
    pub with_it: bool,
}

pub(crate) fn active(row: &SessionRow) -> bool {
    matches!(row.section, InboxSection::NeedsYou | InboxSection::Working) || (row.section == InboxSection::YourTurn && !row.unattended)
}

/// Expanding finished helpers should not change where the family appears.
pub(crate) fn visible(row: &SessionRow) -> impl Iterator<Item = &SessionRow> {
    std::iter::once(row).chain(row.helpers.iter().filter(|h| !h.folded).map(|h| &h.row))
}

pub(crate) fn last_activity(row: &SessionRow) -> i64 {
    visible(row).map(|r| r.last_activity).max().unwrap_or(row.last_activity)
}

/// Which session gives this family its place. A raised question goes first, then what needs
/// you, your turns, and work in progress. An old Mac can still call a helper's own report unread.
pub(crate) fn lead(row: &SessionRow) -> &SessionRow {
    lead_by(row, false)
}

/// `lead`, by the latest of what waits rather than the longest wait with `newest_first`, as the
/// list then goes. Either is under the same heading.
pub(crate) fn lead_by(row: &SessionRow, newest_first: bool) -> &SessionRow {
    fn raised(r: &SessionRow) -> Option<&crate::Raised> {
        r.raised.as_ref().filter(|_| matches!(r.section, InboxSection::NeedsYou | InboxSection::YourTurn))
    }
    // Only something that waits on you can bring a snoozed session back up.
    let promotes = |h: &&SessionRow| active(h) && (row.section != InboxSection::Snoozed || h.section != InboxSection::Working);
    visible(row).skip(1).filter(promotes).fold(row, |best, h| {
        if !active(best) || raised_order(raised(h), raised(best)).then_with(|| inbox_order_by(h, best, newest_first)).is_lt() { h } else { best }
    })
}

/// The session a helper is listed under, unless it's listed on its own.
fn parent_of(r: &SessionRow) -> Option<&str> {
    r.helper_of.as_deref().filter(|_| !r.headless && !r.listening && r.pinned.is_none() && r.snoozed_until.is_none())
}

/// The helpers listed under the session `key`, or under a bot's own key while it's between
/// sessions, theirs under them too, and the runs one of them started that need you: the Mac lists
/// those under it, though here a run is listed on its own (boardLists.ts `placeHelpers`).
pub(crate) fn under<'a>(rows: &'a [SessionRow], key: &str) -> Vec<&'a SessionRow> {
    let mut out: Vec<&SessionRow> = Vec::new();
    let mut parents = vec![key.to_string()];
    while let Some(parent) = parents.pop() {
        let run = |r: &SessionRow| r.headless && r.section == InboxSection::NeedsYou && r.origin.as_ref().is_some_and(|o| o.key == parent);
        for r in rows.iter().filter(|r| !r.archived && r.key != key && (parent_of(r) == Some(parent.as_str()) || run(r))) {
            if !out.iter().any(|o| o.key == r.key) {
                parents.push(r.key.clone());
                out.push(r);
            }
        }
    }
    out
}

/// Group within the selected project, before applying any age or status cutoff. A pin or a
/// session hearing a meeting heads its own family. A search skips this altogether.
pub(crate) fn families<'a>(rows: &[&'a SessionRow], recent: impl Fn(&SessionRow) -> bool) -> Vec<Cow<'a, SessionRow>> {
    let mut under: HashMap<&str, Vec<&SessionRow>> = HashMap::new();
    for r in rows {
        if let Some(parent) = parent_of(r) {
            under.entry(parent).or_default().push(r);
        }
    }
    let listed = |r: &&SessionRow| !r.unattended || r.listening || r.pinned.is_some();
    if under.is_empty() {
        return rows.iter().copied().filter(listed).map(Cow::Borrowed).collect();
    }
    let by_key: HashMap<_, _> = rows.iter().map(|&r| (r.key.as_str(), r)).collect();
    for kids in under.values_mut() {
        kids.sort_by(|a, b| inbox_order(a, b));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    // Find the highest listed ancestor even if the Mac sent the leaf first and the session
    // above the family is archived or filtered out. Stop at a pin, a meeting, or a loop.
    for row in rows.iter().copied().filter(listed) {
        if seen.contains(row.key.as_str()) {
            continue;
        }
        let mut head = row;
        let mut at = row;
        let mut path = HashSet::new();
        while let Some(&parent) = parent_of(at).and_then(|key| by_key.get(key)) {
            if !path.insert(at.key.as_str()) || seen.contains(parent.key.as_str()) {
                break;
            }
            if listed(&parent) {
                head = parent;
            }
            at = parent;
        }
        seen.insert(head.key.as_str());
        let Some(kids) = under.get(head.key.as_str()) else {
            out.push(Cow::Borrowed(head));
            continue;
        };
        let mut family = head.clone();
        let mut stack: Vec<_> = kids.iter().rev().map(|&r| (r, 1)).collect();
        let mut ancestors: Vec<usize> = Vec::new();
        while let Some((row, depth)) = stack.pop() {
            if !seen.insert(row.key.as_str()) {
                continue;
            }
            ancestors.truncate(depth - 1);
            // A helper you've talked to stays after you've read its reply, for as long
            // as this list would keep it on its own.
            let folded = !active(row) && (row.unattended || !recent(row));
            if !folded {
                for &i in ancestors.iter().rev() {
                    if !family.helpers[i].folded {
                        break;
                    }
                    family.helpers[i].folded = false;
                }
            }
            ancestors.push(family.helpers.len());
            family.helpers.push(HelperLine { with_it: row.incognito && family.incognito, row: row.clone(), depth: depth as u32, folded });
            if let Some(next) = under.get(row.key.as_str()) {
                stack.extend(next.iter().rev().map(|&r| (r, depth + 1)));
            }
        }
        out.push(Cow::Owned(family));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::{quick_list, tests::row, QuickGroup, QuickList, QuickRow};
    use crate::{asleep_pins, lists, Status};

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;

    fn helper(key: &str, parent: &str, status: Status) -> SessionRow {
        SessionRow {
            helper_of: Some(parent.into()),
            unattended: !matches!(status, Status::Needs | Status::Error),
            ..row(key, key, status, NOW - 100)
        }
    }

    fn quick(rows: &[SessionRow]) -> QuickList {
        quick_list(rows, &[], "", "", &[], &[], false, NOW)
    }

    fn first(list: &QuickList) -> &SessionRow {
        let QuickRow::Session { row, .. } = &list.sections[0].rows[0] else { panic!() };
        row
    }

    #[test]
    fn a_question_brings_its_whole_family_to_needs_you_once() {
        let rows = [
            helper("working", "maps", Status::Working),
            helper("finished", "maps", Status::Stopped),
            row("maps", "Offline maps", Status::Working, 0),
            helper("asking", "maps", Status::Needs),
            row("routes", "Saved routes", Status::Needs, NOW - 50),
        ];
        let list = quick(&rows);
        assert_eq!(list.sections.len(), 1);
        let section = &list.sections[0];
        assert_eq!((section.group, section.count, section.rows.len()), (QuickGroup::NeedsYou, 2, 2));
        assert!(!list.nothing_waits);
        let parent = first(&list);
        assert_eq!((parent.key.as_str(), parent.section), ("maps", InboxSection::Working));
        assert_eq!(parent.helpers.iter().map(|h| (h.row.key.as_str(), h.depth, h.folded)).collect::<Vec<_>>(),
            [("asking", 1, false), ("working", 1, false), ("finished", 1, true)]);
        // The helper owns the question. A search can open even a folded helper on its own.
        assert_eq!(parent.helpers[0].row, rows[3]);
        let search = quick_list(&rows, &[], "", "finished", &[], &[], false, NOW);
        assert_eq!(first(&search), &rows[1]);
        let working = quick(&rows[..3]);
        assert!(working.nothing_waits);
        assert_eq!((working.sections[0].group, working.working), (QuickGroup::Working, 1));
    }

    /// An incognito session's helpers are in it with it, which its own row says; one an ordinary session
    /// started incognito is on its own, and says so itself.
    #[test]
    fn a_helper_kept_apart_without_its_parent_says_so_itself() {
        let apart = |r: SessionRow, incognito: bool| SessionRow { incognito, ..r };
        let with = |parent: bool, child: bool| {
            let rows = [apart(row("a", "Map", Status::Working, 0), parent), apart(helper("b", "a", Status::Working), child)];
            first(&quick(&rows)).helpers[0].with_it
        };
        assert_eq!((with(true, true), with(false, true), with(false, false)), (true, false, false));
    }

    #[test]
    fn nested_questions_keep_the_path_open_even_on_a_snoozed_pin() {
        let parent = SessionRow { snoozed_until: Some(NOW + 500), section: InboxSection::Snoozed, pinned: Some(0), ..row("a", "Map", Status::Idle, 0) };
        let rows = [parent, helper("b", "a", Status::Idle), helper("c", "b", Status::Error), helper("d", "b", Status::Idle)];
        let list = quick(&rows);
        assert_eq!(list.sections.len(), 1);
        assert_eq!(list.sections[0].group, QuickGroup::Pinned);
        assert!(!list.nothing_waits);
        assert_eq!(first(&list).helpers.iter().map(|h| (h.depth, h.folded)).collect::<Vec<_>>(), [(1, false), (2, false), (2, true)]);
        let pins = lists::pinned_sessions(&rows, "", NOW);
        assert_eq!(pins, [first(&list).clone()]);
        assert!(asleep_pins(pins).is_empty());
        assert!(lists::recent_sessions(&rows, "", NOW).is_empty());
        assert_eq!(asleep_pins(lists::pinned_sessions(&rows[..2], "", NOW)), ["a"]);
    }

    #[test]
    fn a_pinned_helper_leads_its_own_family_and_a_raised_one_lifts_its_parent() {
        let mut rows = [
            row("a", "Map", Status::Unread, NOW),
            helper("b", "a", Status::Working),
            helper("c", "b", Status::Needs),
            helper("d", "a", Status::Needs),
        ];
        rows[1].pinned = Some(1);
        rows[3].raised = Some(crate::Raised::moved(NOW, false));
        let list = quick(&rows);
        assert_eq!(list.sections.iter().map(|s| (s.group, s.count)).collect::<Vec<_>>(), [(QuickGroup::Pinned, 1), (QuickGroup::Top, 1)]);
        assert_eq!(first(&list).key, "b");
        assert_eq!(first(&list).helpers[0].row.key, "c");
        let recent = lists::recent_sessions(&rows, "", NOW);
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].helpers.len(), 1);
        assert_eq!(recent[0].helpers[0].row.key, "d");
    }

    #[test]
    fn an_old_parent_is_listed_with_its_helper_across_worktrees_but_not_across_a_filter() {
        let mut rows = [row("a", "Map", Status::Idle, 0), helper("b", "a", Status::Needs)];
        rows[1].project = "Atlas".into();
        rows[1].worktree_id = "/src/other".into();
        let groups = lists::project_groups(&rows, &HashMap::new(), &HashMap::new(), "", NOW);
        assert_eq!(groups.len(), 1);
        let worktree = &groups[0].worktrees[0];
        assert_eq!(worktree.sessions.len(), 1);
        assert_eq!(worktree.sessions[0].helpers[0].row, rows[1]);
        assert_eq!(lists::recent_sessions(&rows, "Atlas", NOW), [rows[1].clone()]);
        assert_eq!(first(&quick_list(&rows, &[], "Atlas", "", &[], &[], false, NOW)), &rows[1]);
        rows[0].archived = true;
        assert_eq!(first(&quick(&rows)), &rows[1]);
    }

    #[test]
    fn cycles_cannot_hide_or_repeat_a_question_and_snoozed_helpers_do_not_promote() {
        let rows = [helper("a", "b", Status::Idle), helper("b", "a", Status::Needs)];
        let list = quick(&rows);
        assert_eq!(first(&list).key, "b");
        assert_eq!(first(&list).helpers.len(), 1);
        let mut asleep = helper("c", "a", Status::Needs);
        asleep.snoozed_until = Some(NOW + 500);
        asleep.section = InboxSection::Snoozed;
        assert!(quick(&[row("a", "Map", Status::Idle, NOW), asleep]).nothing_waits);
    }

    #[test]
    fn a_helper_youve_talked_to_stays_visible_after_you_read_its_reply_until_it_ages_out() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let mut mine = helper("mine", "parent", Status::Idle);
        mine.unattended = false;
        let rows = [row("parent", "Map", Status::Idle, NOW - 5 * DAY), mine, helper("done", "parent", Status::Idle)];
        let list = quick(&rows);
        assert_eq!(list.sections[0].group, QuickGroup::Recent);
        assert_eq!(first(&list).helpers.iter().map(|h| (h.row.key.as_str(), h.folded)).collect::<HashMap<_, _>>(), HashMap::from([("mine", false), ("done", true)]));
        assert_eq!(lists::recent_sessions(&rows, "", NOW), [first(&list).clone()]);
        // Older helpers fold, but the parent stays in Sessions in either order.
        let later = quick_list(&rows, &[], "", "", &[], &[], false, NOW + 3 * DAY);
        assert!(first(&later).helpers.iter().all(|h| h.folded));
        assert_eq!(lists::recent_sessions(&rows, "", NOW + 3 * DAY), [first(&later).clone()]);
    }

    #[test]
    fn a_new_prompt_to_the_parent_does_not_reset_an_idle_helpers_age() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let mine = |key, days| SessionRow { helper_of: Some("parent".into()), ..row(key, key, Status::Idle, NOW - days * DAY) };
        let rows = [row("parent", "Map", Status::Working, NOW), mine("two", 2), mine("four", 4)];
        let list = quick(&rows);
        let recent = lists::recent_sessions(&rows, "", NOW);
        assert_eq!(first(&list), &recent[0]);
        assert_eq!(recent[0].helpers.iter().map(|h| (h.row.key.as_str(), h.folded)).collect::<Vec<_>>(), [("two", false), ("four", true)]);
    }

    #[test]
    fn activity_under_a_session_counts_for_recent_worktrees_and_projects() {
        let mut other = row("other", "Routes", Status::Idle, NOW - 500);
        other.worktree_id = "/src/routes".into();
        let mut project = row("other-project", "Routes", Status::Idle, NOW - 400);
        project.project = "Atlas".into();
        project.worktree_id = "/src/atlas".into();
        let mut finished = helper("finished", "other", Status::Idle);
        finished.last_activity = NOW;
        let rows = [other, project, row("parent", "Map", Status::Idle, NOW - 2000), helper("asking", "parent", Status::Needs), finished];
        let recent = lists::recent_sessions(&rows, "", NOW);
        assert_eq!(recent.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["parent", "other-project", "other"]);
        let groups = lists::project_groups(&rows, &HashMap::new(), &HashMap::new(), "", NOW);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].worktrees.len(), 2);
        assert_eq!(groups[0].worktrees[0].sessions[0].key, "parent");
    }

    #[test]
    fn a_working_helper_does_not_wake_a_snoozed_parent_but_a_question_does() {
        let parent = SessionRow { section: InboxSection::Snoozed, snoozed_until: Some(NOW + 500), ..row("a", "Map", Status::Idle, NOW) };
        let rows = [parent, helper("b", "a", Status::Working), helper("c", "b", Status::Needs)];
        let asleep = quick(&rows[..2]);
        assert_eq!(asleep.working, 0);
        assert_eq!(asleep.sections[0].group, QuickGroup::Recent);
        assert_eq!(quick(&rows).sections[0].group, QuickGroup::NeedsYou);
    }

    #[test]
    fn helpers_with_a_missing_parent_group_in_either_feed_order() {
        let mut rows = [helper("inner", "outer", Status::Needs), helper("outer", "missing", Status::Needs)];
        let list = quick(&rows);
        assert_eq!(list.sections[0].count, 1);
        assert_eq!(first(&list).key, "outer");
        assert_eq!(first(&list).helpers[0].row.key, "inner");
        rows.reverse();
        assert_eq!(quick(&rows), list);
    }
}
