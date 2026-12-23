//! What the lock screen, the Dynamic Island and the widgets show of your sessions: how much waits
//! in Queue, by kind, and how many sessions work, over the first of them in Queue's own order,
//! then the longest at work. It's small on purpose: iOS takes 4 KB at most for the lock screen,
//! and draws it in a corner of a glance.

use std::collections::HashMap;

use crate::queue::{left_after, QueuePlace, Waits};
use crate::working::Working;
use crate::{helpers, status_at, Core, Emblem, InboxSection, PrRow, SessionRow, Status};

/// How many are named: what the largest widget has room for. The lock screen shows the first few.
const ROWS: usize = 8;
/// The longest title sent, well past what a line there shows.
const TITLE_CHARS: usize = 60;
/// What a PR's page goes by in the app's path, and in what's dealt with there (`PrView.prefix`).
const PR_PAGE: &str = "pr:";

/// Your sessions at a glance: what waits in Queue, counted as it counts them, and what's working,
/// where a session counts once with its helpers.
#[derive(uniffi::Record, Clone, Debug, Default, PartialEq)]
pub struct SessionsGlance {
    pub needs: u32,
    /// PRs waiting on your review.
    pub reviews: u32,
    pub turns: u32,
    pub working: u32,
    pub rows: Vec<GlanceRow>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct GlanceRow {
    /// Its page's key in the app: a session's, or `pr:` and a PR's.
    pub key: String,
    /// The Mac it's on, which keeps its emblem's picture.
    pub device: String,
    pub title: String,
    pub project: String,
    pub emblem: Option<Emblem>,
    pub state: GlanceState,
    /// When it began to wait, or to work.
    pub since: i64,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceState {
    Needs,
    Error,
    Review,
    Turn,
    Working,
}

fn cut(title: &str) -> String {
    title.chars().take(TITLE_CHARS).collect()
}

fn session(row: &SessionRow, state: GlanceState, since: i64) -> GlanceRow {
    GlanceRow { key: row.key.clone(), device: row.device.clone(), title: cut(&row.title), project: row.project.clone(), emblem: row.emblem.clone(), state, since }
}

/// What waits among `queue` (the rows Queue goes through, which leave out a finished turn in a
/// worktree off the Mac's board) and `reviews` (the PRs waiting on your review), and what works
/// among `rows` (the ones Sessions lists, as Queue counts them), in `projects` (none for all of
/// them): without what was dealt with in the app (`handled`), as Queue does (`left_after`), and
/// those working by when each came under Working (`held`).
fn glance_of(queue: &[SessionRow], rows: &[SessionRow], reviews: &[PrRow], projects: &[String], handled: HashMap<String, i64>, held: &Working, now: i64) -> SessionsGlance {
    let listed = |project: &String| projects.is_empty() || projects.contains(project);
    let mut waiting: HashMap<String, GlanceRow> = HashMap::new();
    let mut places = Vec::new();
    // A helper's question waits by itself, as Queue has it.
    for r in queue.iter().filter(|r| !r.archived && !r.unattended && listed(&r.project)) {
        let (waits, state) = match r.section {
            InboxSection::NeedsYou if r.status == Status::Error => (Waits::Needs, GlanceState::Error),
            InboxSection::NeedsYou => (Waits::Needs, GlanceState::Needs),
            InboxSection::YourTurn => (Waits::Unread, GlanceState::Turn),
            _ => continue,
        };
        let since = status_at(r);
        places.push(QueuePlace { key: r.key.clone(), waits, since, raised: r.raised.clone(), finished: r.waits_finished });
        waiting.insert(r.key.clone(), session(r, state, since));
    }
    for pr in reviews.iter().filter(|pr| !pr.slug.is_empty() && listed(&pr.project)) {
        let (key, since) = (format!("{PR_PAGE}{}", pr.key), pr.requested_at.unwrap_or(pr.updated_at));
        places.push(QueuePlace { key: key.clone(), waits: Waits::Reviews, since, raised: None, finished: false });
        waiting.insert(key.clone(), GlanceRow { key, device: pr.device.clone(), title: cut(&pr.title), project: pr.project.clone(), emblem: None, state: GlanceState::Review, since });
    }
    let mut out = SessionsGlance::default();
    for key in left_after(places, String::new(), handled, None, None) {
        let Some(row) = waiting.remove(&key) else { continue };
        *match row.state {
            GlanceState::Needs | GlanceState::Error => &mut out.needs,
            GlanceState::Review => &mut out.reviews,
            GlanceState::Turn => &mut out.turns,
            GlanceState::Working => &mut out.working,
        } += 1;
        out.rows.push(row);
    }
    let rows: Vec<&SessionRow> = rows.iter().filter(|r| !r.archived && listed(&r.project)).collect();
    let families = helpers::families(&rows, |r| crate::in_inbox(r, now));
    let mut working: Vec<(&SessionRow, &SessionRow)> = families.iter().map(|r| (r.as_ref(), helpers::lead(r))).filter(|(_, lead)| lead.section == InboxSection::Working).collect();
    working.sort_by(|a, b| held.order(*a, *b));
    out.working = working.len() as u32;
    out.rows.extend(working.into_iter().map(|(row, lead)| session(row, GlanceState::Working, held.at(row, lead))));
    out.rows.truncate(ROWS);
    out
}

#[uniffi::export]
impl Core {
    /// What waits in Queue and what's working at a glance (`SessionsGlance`), in `projects` (none
    /// for all of them), for the lock screen and the widgets; `handled` is what was dealt with in
    /// the app, as `left_after` takes it.
    pub fn glance(&self, projects: Vec<String>, handled: HashMap<String, i64>) -> SessionsGlance {
        let reviews = self.review_queue();
        self.client.with_feeds(|feeds| {
            let (queue, rows) = (crate::session_rows(feeds, false), crate::unarchived_rows(feeds));
            glance_of(&queue, &rows, &reviews, &projects, handled, &self.working.lock().unwrap_or_else(|e| e.into_inner()), crate::now_ms())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::tests::{pr_row, row};

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;

    fn glance(rows: &[SessionRow]) -> SessionsGlance {
        glance_of(rows, rows, &[], &[], HashMap::new(), &Working::default(), NOW)
    }

    fn review(key: &str, project: &str, at: i64) -> PrRow {
        PrRow { slug: "o/app".into(), project: project.into(), requested_at: Some(at), ..pr_row(key, "Add map tiles", true) }
    }

    fn keys(g: &SessionsGlance) -> Vec<(&str, GlanceState)> {
        g.rows.iter().map(|r| (r.key.as_str(), r.state)).collect()
    }

    #[test]
    fn counts_each_kind_and_names_the_first_in_queues_order() {
        let rows = [
            row("w", "Offline maps", Status::Working, NOW - 900),
            row("t", "Saved routes", Status::Unread, NOW - 800),
            row("n2", "Trip sharing", Status::Needs, NOW - 100),
            row("e", "Search index", Status::Error, NOW - 300),
            row("idle", "Icons", Status::Idle, NOW - 50),
        ];
        let got = glance_of(&rows, &rows, &[review("o/app#4", "App", NOW - 5000)], &[], HashMap::new(), &Working::default(), NOW);
        assert_eq!((got.needs, got.reviews, got.turns, got.working), (2, 1, 1, 1));
        assert_eq!(keys(&got), [("e", GlanceState::Error), ("n2", GlanceState::Needs), ("pr:o/app#4", GlanceState::Review), ("t", GlanceState::Turn), ("w", GlanceState::Working)]);
        assert_eq!(got.rows.iter().map(|r| r.since).collect::<Vec<_>>(), [NOW - 300, NOW - 100, NOW - 5000, NOW - 800, NOW - 900]);
    }

    #[test]
    fn whats_working_is_named_when_nothing_waits_and_nothing_is_with_none() {
        let got = glance(&[row("b", "B", Status::Working, NOW - 10), row("a", "A", Status::Working, NOW - 20)]);
        assert_eq!((got.needs, got.turns, got.working), (0, 0, 2));
        assert_eq!(keys(&got), [("a", GlanceState::Working), ("b", GlanceState::Working)]);
        assert_eq!(glance(&[row("i", "I", Status::Idle, NOW - 10)]), SessionsGlance::default());
    }

    #[test]
    fn a_helpers_question_waits_by_itself_as_queue_lists_it() {
        let helper = SessionRow { helper_of: Some("maps".into()), ..row("h", "Tiles", Status::Needs, NOW - 40) };
        let got = glance(&[row("maps", "Offline maps", Status::Working, NOW - 500), helper.clone()]);
        assert_eq!((got.needs, got.rows[0].key.as_str()), (1, "h"));
        // A run nobody's at waits on nobody.
        assert_eq!(glance(&[SessionRow { unattended: true, ..helper }]).needs, 0);
    }

    #[test]
    fn a_finished_turn_queue_leaves_out_isnt_counted() {
        let rows = [row("off", "Off the board", Status::Unread, NOW - 40)];
        assert_eq!(glance_of(&[], &rows, &[], &[], HashMap::new(), &Working::default(), NOW), SessionsGlance::default());
    }

    #[test]
    fn what_was_dealt_with_is_left_out_until_it_waits_anew() {
        let rows = [row("a", "A", Status::Needs, NOW - 40), row("b", "B", Status::Unread, NOW - 30)];
        let with = |at: i64| glance_of(&rows, &rows, &[], &[], HashMap::from([("a".to_string(), at)]), &Working::default(), NOW);
        assert_eq!((with(NOW - 40).needs, with(NOW - 40).turns), (0, 1));
        assert_eq!(with(NOW - 50).needs, 1);
    }

    #[test]
    fn a_focus_on_some_projects_leaves_out_the_rest() {
        let rows = [
            SessionRow { project: "Atlas".into(), ..row("a", "A", Status::Needs, NOW - 40) },
            SessionRow { project: "Kestrel".into(), ..row("k", "K", Status::Needs, NOW - 30) },
            SessionRow { project: "Kestrel".into(), ..row("w", "W", Status::Working, NOW - 30) },
        ];
        let reviews = [review("o/app#4", "Atlas", NOW - 5), review("o/app#5", "Kestrel", NOW - 5)];
        let got = glance_of(&rows, &rows, &reviews, &["Atlas".into()], HashMap::new(), &Working::default(), NOW);
        assert_eq!((got.needs, got.reviews, got.working), (1, 1, 0));
        assert_eq!(keys(&got), [("a", GlanceState::Needs), ("pr:o/app#4", GlanceState::Review)]);
    }

    #[test]
    fn archived_ones_are_left_out_and_long_titles_cut_beside_their_emblem() {
        let archived = SessionRow { archived: true, ..row("x", "X", Status::Needs, NOW) };
        let emblem = Emblem { emoji: Some("🗺️".into()), picture: Some("images/0123456789abcdef.png".into()), name: "map".into() };
        let long = SessionRow { emblem: Some(emblem.clone()), device: "mini".into(), ..row("l", &"é".repeat(200), Status::Needs, NOW) };
        let got = glance(&[archived, long]);
        assert_eq!(got.needs, 1);
        assert_eq!((got.rows[0].title.chars().count(), got.rows[0].device.as_str(), &got.rows[0].emblem), (TITLE_CHARS, "mini", &Some(emblem)));
    }

    #[test]
    fn names_no_more_than_the_largest_widget_has_room_for_and_counts_them_all() {
        let rows: Vec<_> = (0..20).map(|i| row(&format!("n{i:02}"), "N", Status::Needs, NOW - 100 + i)).collect();
        let got = glance(&rows);
        assert_eq!((got.needs, got.rows.len(), got.rows[0].key.as_str()), (20, ROWS, "n00"));
    }
}
