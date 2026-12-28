//! What the lock screen, the Dynamic Island and the widgets show of your sessions: how much waits
//! in Queue, by kind, and how many sessions work, over the first of them in Queue's own order,
//! then the longest at work. It's small on purpose: iOS takes 4 KB at most for the lock screen,
//! and draws it in a corner of a glance.

use std::collections::{HashMap, HashSet};

use crate::queue::{left_after, queue_sections, QueueOrder, QueuePlace, Waits};
use crate::todos::DueRow;
use crate::working::Working;
use crate::{helpers, status_at, Core, Emblem, InboxSection, PrRow, QuickGroup, SessionRow, Status};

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
    /// Whether the line on the lock screen has a reason to be there, where it's kept to that: a
    /// session needs you, or one you made Loud works or waits on you.
    pub wanted: bool,
    pub needs: u32,
    /// PRs waiting on your review.
    pub reviews: u32,
    /// PRs of yours ready to merge.
    pub merges: u32,
    /// Todos that are due.
    pub due: u32,
    pub turns: u32,
    pub working: u32,
    pub rows: Vec<GlanceRow>,
    /// What waits as the lock screen draws it, in a line: Queue's headings in its order, so the
    /// first in the first of them is what Queue opens on.
    pub line: Vec<GlanceGroup>,
}

/// One of Queue's headings in the line: how many are under it, and the first few to draw.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct GlanceGroup {
    pub group: QuickGroup,
    pub count: u32,
    pub first: Vec<GlanceBead>,
}

/// A session or a PR in the line, which has no room for its name.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct GlanceBead {
    /// Tells it from the others from one glance to the next, in far less room than its key.
    pub id: String,
    /// The Mac it's on, which keeps its emblem's picture.
    pub device: String,
    pub emblem: Option<Emblem>,
    /// The first letter of its title, for a session with no emblem, or with only a picture, which
    /// isn't there until its Mac sends it.
    pub letter: Option<String>,
    pub state: GlanceState,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct GlanceRow {
    /// Its key in the app's Queue: a session's, `pr:` and a PR's, or `todo:` and a todo's.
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
    Merge,
    Due,
    Turn,
    Working,
}

/// How many of a heading's the line is handed emblems for: what it has room for at its widest.
fn drawn(group: QuickGroup) -> usize {
    match group {
        QuickGroup::Top | QuickGroup::FirstReviews | QuickGroup::Reviews | QuickGroup::Merges | QuickGroup::Due => 3,
        QuickGroup::NeedsYou => 4,
        _ => 5,
    }
}

/// FNV-1a: the same for a key on every launch, which Rust's own hasher doesn't promise.
fn short(key: &str) -> String {
    format!("{:08x}", key.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)))
}

fn bead(row: &GlanceRow) -> GlanceBead {
    let drawn = row.emblem.as_ref().is_some_and(|e| e.emoji.is_some());
    let letter = (!drawn && !matches!(row.state, GlanceState::Review | GlanceState::Merge | GlanceState::Due)).then(|| row.title.chars().find(|c| c.is_alphanumeric())).flatten();
    GlanceBead { id: short(&row.key), device: row.device.clone(), emblem: row.emblem.clone(), letter: letter.map(|c| c.to_uppercase().collect()), state: row.state }
}

/// The line, from what waits in Queue's order: the places Queue makes its headings of, each with
/// its row.
fn line_of(waiting: &[(QueuePlace, GlanceRow)]) -> Vec<GlanceGroup> {
    queue_sections(waiting.iter().map(|(place, _)| place.clone()).collect())
        .into_iter()
        .map(|s| GlanceGroup { group: s.group, count: s.indices.len() as u32, first: s.indices.iter().take(drawn(s.group)).map(|i| bead(&waiting[*i as usize].1)).collect() })
        .collect()
}

fn cut(title: &str) -> String {
    title.chars().take(TITLE_CHARS).collect()
}

fn session(row: &SessionRow, state: GlanceState, since: i64) -> GlanceRow {
    GlanceRow { key: row.key.clone(), device: row.device.clone(), title: cut(&row.title), project: row.project.clone(), emblem: row.emblem.clone(), state, since }
}

/// What waits among `queue` (the rows Queue goes through, which leave out a finished turn in a
/// worktree off the Mac's board), `prs` and `due` (the PRs and todos in Queue), and what works
/// among `rows` (the ones Sessions lists, as Queue counts them), in `projects` (none for all of
/// them): without what was dealt with in the app (`handled`), as Queue does (`left_after`), and
/// those working by when each came under Working (`held`).
#[allow(clippy::too_many_arguments)]
fn glance_of(queue: &[SessionRow], rows: &[SessionRow], prs: &[PrRow], due: &[DueRow], order: QueueOrder, projects: &[String], handled: HashMap<String, i64>, held: &Working, now: i64) -> SessionsGlance {
    let listed = |project: &String| projects.is_empty() || projects.contains(project);
    let mut waiting: HashMap<String, (QueuePlace, GlanceRow)> = HashMap::new();
    // A helper's question waits by itself, as Queue has it.
    for r in queue.iter().filter(|r| !r.archived && !r.unattended && listed(&r.project)) {
        let (waits, state) = match r.section {
            InboxSection::NeedsYou if r.status == Status::Error => (Waits::Needs, GlanceState::Error),
            InboxSection::NeedsYou => (Waits::Needs, GlanceState::Needs),
            InboxSection::YourTurn => (Waits::Unread, GlanceState::Turn),
            _ => continue,
        };
        let since = status_at(r);
        let place = QueuePlace { key: r.key.clone(), waits, since, raised: r.raised.clone(), finished: r.waits_finished, first: false };
        waiting.insert(r.key.clone(), (place, session(r, state, since)));
    }
    for pr in prs.iter().filter(|pr| !pr.slug.is_empty() && listed(&pr.project)) {
        let Some(waits) = pr.queued else { continue };
        let (state, since) = (if waits == Waits::Merges { GlanceState::Merge } else { GlanceState::Review }, pr.queued_since);
        let key = format!("{PR_PAGE}{}", pr.key);
        let place = QueuePlace { key: key.clone(), waits, since, raised: None, finished: false, first: pr.review_first };
        waiting.insert(key.clone(), (place, GlanceRow { key, device: pr.device.clone(), title: cut(&pr.title), project: pr.project.clone(), emblem: None, state, since }));
    }
    for t in due.iter().filter(|t| listed(&t.project)) {
        let place = QueuePlace { key: t.key.clone(), waits: Waits::Due, since: t.since, raised: None, finished: false, first: false };
        waiting.insert(t.key.clone(), (place, GlanceRow { key: t.key.clone(), device: t.device.clone(), title: cut(&t.title), project: t.project.clone(), emblem: None, state: GlanceState::Due, since: t.since }));
    }
    let mut out = SessionsGlance::default();
    let loud: HashSet<&str> = rows.iter().chain(queue).filter(|r| r.loud).map(|r| r.key.as_str()).collect();
    let places = waiting.values().map(|(place, _)| place.clone()).collect();
    let waiting: Vec<_> = left_after(places, String::new(), handled, None, None, order, vec![]).iter().filter_map(|key| waiting.remove(key)).collect();
    out.line = line_of(&waiting);
    for (_, row) in waiting {
        *match row.state {
            GlanceState::Needs | GlanceState::Error => &mut out.needs,
            GlanceState::Review => &mut out.reviews,
            GlanceState::Merge => &mut out.merges,
            GlanceState::Due => &mut out.due,
            GlanceState::Turn => &mut out.turns,
            GlanceState::Working => &mut out.working,
        } += 1;
        out.rows.push(row);
    }
    let rows: Vec<&SessionRow> = rows.iter().filter(|r| !r.archived && listed(&r.project)).collect();
    let families = helpers::families(&rows, |r| crate::in_inbox(r, now));
    let mut working: Vec<(&SessionRow, &SessionRow)> = families.iter().map(|r| (r.as_ref(), helpers::lead(r))).filter(|(_, lead)| lead.section == InboxSection::Working).collect();
    working.sort_by(|a, b| held.order(*a, *b));
    // A Loud one at work is followed by itself, wherever its family is placed: under a session that
    // isn't Loud, or with what a helper of its asks, answered here or not.
    let mut followed: Vec<&SessionRow> = rows.iter().copied().filter(|r| r.loud && r.section == InboxSection::Working).collect();
    followed.sort_by(|a, b| held.order((*a, *a), (*b, *b)));
    working.retain(|(row, lead)| !followed.iter().any(|f| f.key == row.key || f.key == lead.key));
    out.working = (followed.len() + working.len()) as u32;
    out.wanted = out.needs > 0 || !followed.is_empty() || out.rows.iter().any(|r| loud.contains(r.key.as_str()));
    // It's named before what only waits its turn, since that's why you'd look, and after all that needs
    // you, wherever Queue's order has that.
    let first = out.rows.iter().rposition(|r| matches!(r.state, GlanceState::Needs | GlanceState::Error) || loud.contains(r.key.as_str())).map_or(0, |last| last + 1);
    out.rows.splice(first..first, followed.iter().map(|r| session(r, GlanceState::Working, held.at(r, r))));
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
        let prs = self.pr_queue();
        self.client.with_feeds(|feeds| {
            let (queue, rows) = (crate::session_rows(feeds, false), crate::unarchived_rows(feeds));
            glance_of(&queue, &rows, &prs, &crate::todos::due_rows(feeds), crate::queue::queue_order(feeds), &projects, handled, &self.working.lock().unwrap_or_else(|e| e.into_inner()), crate::now_ms())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::tests::{pr_row, row};
    use crate::Raised;

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;

    fn glance(rows: &[SessionRow]) -> SessionsGlance {
        glance_of(rows, rows, &[], &[], QueueOrder::default(), &[], HashMap::new(), &Working::default(), NOW)
    }

    fn review(key: &str, project: &str, at: i64) -> PrRow {
        PrRow { slug: "o/app".into(), project: project.into(), queued_since: at, ..pr_row(key, "Add map tiles", true) }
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
        let got = glance_of(&rows, &rows, &[review("o/app#4", "App", NOW - 5000)], &[], QueueOrder::default(), &[], HashMap::new(), &Working::default(), NOW);
        assert_eq!((got.needs, got.reviews, got.turns, got.working), (2, 1, 1, 1));
        assert_eq!(keys(&got), [("e", GlanceState::Error), ("n2", GlanceState::Needs), ("pr:o/app#4", GlanceState::Review), ("t", GlanceState::Turn), ("w", GlanceState::Working)]);
        assert_eq!(got.rows.iter().map(|r| r.since).collect::<Vec<_>>(), [NOW - 300, NOW - 100, NOW - 5000, NOW - 800, NOW - 900]);
    }

    fn line(g: &SessionsGlance) -> Vec<(QuickGroup, u32, usize)> {
        g.line.iter().map(|l| (l.group, l.count, l.first.len())).collect()
    }

    #[test]
    fn the_line_has_queues_headings_in_its_order_with_what_queue_opens_on_first() {
        let up = Raised::moved(NOW - 10, false);
        let rows = [
            row("t", "Saved routes", Status::Unread, NOW - 800),
            row("n", "Trip sharing", Status::Needs, NOW - 100),
            row("e", "Search index", Status::Error, NOW - 300),
            SessionRow { raised: Some(up), ..row("top", "Offline maps", Status::Unread, NOW - 50) },
            row("w", "Icons", Status::Working, NOW - 900),
        ];
        let got = glance_of(&rows, &rows, &[review("o/app#4", "App", NOW - 5000)], &[], QueueOrder::default(), &[], HashMap::new(), &Working::default(), NOW);
        assert_eq!(line(&got), [(QuickGroup::Top, 1, 1), (QuickGroup::NeedsYou, 2, 2), (QuickGroup::Reviews, 1, 1), (QuickGroup::YourTurn, 1, 1)]);
        assert_eq!(got.line[0].first[0].id, short(&got.rows[0].key));
        assert_eq!(got.line[1].first.iter().map(|s| s.state).collect::<Vec<_>>(), [GlanceState::Error, GlanceState::Needs]);
        // Counted by what they wait as all the same.
        assert_eq!((got.needs, got.reviews, got.turns), (2, 1, 2));
        assert_eq!(glance(&[row("w", "Icons", Status::Working, NOW - 900)]).line, []);
    }

    #[test]
    fn the_line_draws_the_first_of_each_and_counts_the_rest() {
        let many = |status: Status| (0..9).map(move |i| row(&format!("{status:?}{i}"), "N", status, NOW - 100 + i));
        let rows: Vec<_> = many(Status::Needs).chain(many(Status::Unread)).collect();
        let reviews: Vec<_> = (0..9).map(|i| review(&format!("o/app#{i}"), "App", NOW - i)).collect();
        let got = glance_of(&rows, &rows, &reviews, &[], QueueOrder::default(), &[], HashMap::new(), &Working::default(), NOW);
        assert_eq!(line(&got), [(QuickGroup::NeedsYou, 9, 4), (QuickGroup::Reviews, 9, 3), (QuickGroup::YourTurn, 9, 5)]);
        // Past the ones named too, and each told from the rest.
        let ids: std::collections::HashSet<_> = got.line.iter().flat_map(|l| &l.first).map(|s| &s.id).collect();
        assert_eq!(ids.len(), 12);
    }

    #[test]
    fn prs_to_merge_and_todos_due_wait_where_your_queue_puts_them() {
        let rows = [row("n", "Export to PDF", Status::Needs, NOW - 100), row("t", "Search index", Status::Unread, NOW - 90)];
        let merge = PrRow { queued: Some(Waits::Merges), ..review("o/app#4", "App", NOW - 50) };
        let left_out = PrRow { queued: None, ..review("o/app#5", "App", NOW) };
        let due = [DueRow { key: "todo:@d:t-1".into(), also: vec![], device: "d".into(), device_name: "Mac".into(), id: "t-1".into(), title: "Renew the certificate".into(), project: "App".into(), due: Some("2026-10-03".into()), since: NOW - 10 }];
        let by = |kinds: &[Waits], projects: &[String]| glance_of(&rows, &rows, &[merge.clone(), left_out.clone()], &due, QueueOrder { kinds: kinds.to_vec(), ..Default::default() }, projects, HashMap::new(), &Working::default(), NOW);
        let got = by(&[Waits::Needs, Waits::Unread, Waits::Merges, Waits::Due], &[]);
        assert_eq!(keys(&got), [("n", GlanceState::Needs), ("t", GlanceState::Turn), ("pr:o/app#4", GlanceState::Merge), ("todo:@d:t-1", GlanceState::Due)]);
        assert_eq!((got.needs, got.reviews, got.merges, got.due, got.turns), (1, 0, 1, 1, 1));
        assert_eq!(got.rows[2].since, NOW - 50);
        assert_eq!(line(&got), [(QuickGroup::NeedsYou, 1, 1), (QuickGroup::YourTurn, 1, 1), (QuickGroup::Merges, 1, 1), (QuickGroup::Due, 1, 1)]);
        assert_eq!(keys(&by(&[Waits::Due, Waits::Merges, Waits::Needs, Waits::Unread], &[]))[0].0, "todo:@d:t-1");
        // A Focus on another project leaves them out too.
        assert_eq!(by(&[], &["Atlas".into()]), SessionsGlance::default());
    }

    #[test]
    fn a_session_without_an_emblem_goes_by_its_first_letter_in_the_line() {
        let emblem = Emblem { emoji: Some("🗺️".into()), picture: None, name: "map".into() };
        let picture = Emblem { emoji: None, picture: Some("images/0123456789abcdef.png".into()), name: "bag".into() };
        let rows = [
            row("a", "“élan” vital", Status::Needs, NOW - 50),
            SessionRow { emblem: Some(emblem.clone()), ..row("b", "Offline maps", Status::Needs, NOW - 40) },
            row("c", "…", Status::Needs, NOW - 30),
            SessionRow { emblem: Some(picture.clone()), ..row("d", "Trip sharing", Status::Needs, NOW - 20) },
        ];
        let got = glance_of(&rows, &rows, &[review("o/app#4", "App", NOW - 5)], &[], QueueOrder::default(), &[], HashMap::new(), &Working::default(), NOW);
        let of = |g: usize| got.line[g].first.iter().map(|s| (s.letter.as_deref(), s.emblem.as_ref())).collect::<Vec<_>>();
        assert_eq!(of(0), [(Some("É"), None), (None, Some(&emblem)), (None, None), (Some("T"), Some(&picture))]);
        // A PR has a sign of its own.
        assert_eq!(of(1), [(None, None)]);
        // The same from one launch to the next.
        assert_eq!(got.line[0].first[0].id, "e40c292c");
    }

    #[test]
    fn whats_working_is_named_when_nothing_waits_and_nothing_is_with_none() {
        let got = glance(&[row("b", "B", Status::Working, NOW - 10), row("a", "A", Status::Working, NOW - 20)]);
        assert_eq!((got.needs, got.turns, got.working), (0, 0, 2));
        assert_eq!(keys(&got), [("a", GlanceState::Working), ("b", GlanceState::Working)]);
        assert_eq!(glance(&[row("i", "I", Status::Idle, NOW - 10)]), SessionsGlance::default());
    }

    #[test]
    fn the_line_is_wanted_only_while_a_session_needs_you() {
        let wanted = |status: Status| glance(&[row("s", "S", status, NOW - 10)]).wanted;
        assert!(wanted(Status::Needs) && wanted(Status::Error));
        assert!(!wanted(Status::Unread) && !wanted(Status::Working) && !wanted(Status::Idle));
        // A page asks for you while its turn goes on, and is listed under Needs you.
        let paged = SessionRow { paged_midturn: true, section: InboxSection::NeedsYou, ..row("p", "P", Status::Working, NOW - 10) };
        assert!(glance(&[paged]).wanted);
        // A PR waits in Queue without a session needing you.
        let reviews = [review("o/app#4", "App", NOW - 5)];
        let with = |rows: &[SessionRow], handled: HashMap<String, i64>| glance_of(rows, rows, &reviews, &[], QueueOrder::default(), &[], handled, &Working::default(), NOW);
        let asks = [row("a", "A", Status::Needs, NOW - 40)];
        assert!(!with(&[], HashMap::new()).wanted && with(&asks, HashMap::new()).wanted);
        // Dealt with here, it's gone before its Mac says so.
        assert!(!with(&asks, HashMap::from([("a".to_string(), NOW - 40)])).wanted);
    }

    #[test]
    fn a_loud_session_keeps_the_line_there_and_is_named_before_what_waits_its_turn() {
        let loud = |r: SessionRow| SessionRow { loud: true, raised: Some(Raised::moved(1, false).as_a(crate::RaisedAs::Loud)), ..r };
        let works = loud(row("maps", "Offline maps", Status::Working, NOW - 100));
        assert!(glance(std::slice::from_ref(&works)).wanted && glance(&[loud(row("t", "T", Status::Unread, NOW))]).wanted);
        assert!(!glance(&[loud(row("i", "I", Status::Idle, NOW))]).wanted);
        // One you dealt with here is no reason, nor a review.
        let turn = [loud(row("t", "T", Status::Unread, NOW))];
        let with = |rows: &[SessionRow], handled| glance_of(rows, rows, &[review("o/app#4", "App", NOW)], &[], QueueOrder::default(), &[], handled, &Working::default(), NOW).wanted;
        assert!(with(&turn, HashMap::new()) && !with(&turn, HashMap::from([("t".to_string(), NOW)])));
        // One at work is, and is named, whatever its helpers ask, dealt with here or not.
        let helper = |key: &str, of: &str, r: SessionRow| SessionRow { helper_of: Some(of.into()), key: key.into(), ..r };
        let asks = |key: &str| helper(key, "maps", row(key, "Tiles", Status::Needs, NOW - 40));
        let helped = [works.clone(), asks("h1"), asks("h2")];
        let all = |rows: &[SessionRow], handled: &[&str]| glance_of(rows, rows, &[], &[], QueueOrder::default(), &[], handled.iter().map(|k| (k.to_string(), NOW)).collect(), &Working::default(), NOW);
        for dealt in [&[][..], &["h1"], &["h2"], &["h1", "h2"]] {
            let got = all(&helped, dealt);
            assert_eq!((got.wanted, got.working, got.rows.len(), keys(&got).last().copied()), (true, 1, 3 - dealt.len(), Some(("maps", GlanceState::Working))), "{dealt:?}");
        }
        // So is one listed under a session that isn't Loud, and a run of a script's, by its own name.
        let nested = [row("p", "Map build", Status::Idle, NOW - 900), helper("maps", "p", works.clone())];
        // Two of a family are two, with another of it asking or not.
        let two = [loud(row("p", "Map build", Status::Working, NOW - 900)), nested[1].clone(), helper("h", "p", row("h", "Tiles", Status::Needs, NOW - 40))];
        for rows in [&two[..2], &two] {
            assert_eq!((all(rows, &[]).working, all(rows, &[]).rows.len()), (2, rows.len()));
        }
        let run = [SessionRow { unattended: true, ..works.clone() }];
        for rows in [&nested[..], &run] {
            assert_eq!((all(rows, &[]).wanted, all(rows, &[]).working, keys(&all(rows, &[]))), (true, 1, vec![("maps", GlanceState::Working)]));
        }
        let rows = [
            row("n", "Trip sharing", Status::Needs, NOW - 100),
            row("t", "Saved routes", Status::Unread, NOW - 800),
            row("w", "Icons", Status::Working, NOW - 900),
            works.clone(),
        ];
        let got = glance(&rows);
        assert_eq!(keys(&got), [("n", GlanceState::Needs), ("maps", GlanceState::Working), ("t", GlanceState::Turn), ("w", GlanceState::Working)]);
        // The line itself is as it was: what works is a light for each.
        assert_eq!((line(&got), got.working), (vec![(QuickGroup::NeedsYou, 1, 1), (QuickGroup::YourTurn, 1, 1)], 2));
        assert_eq!(keys(&glance(&rows[1..]))[0], ("maps", GlanceState::Working));
        // Its turn over, it leads Queue, and so the line.
        let over = [row("t", "Saved routes", Status::Unread, NOW - 800), loud(row("maps", "Offline maps", Status::Unread, NOW))];
        assert_eq!(keys(&glance(&over)), [("maps", GlanceState::Turn), ("t", GlanceState::Turn)]);
        // What needs you is before it in whatever order Queue has them.
        let reviews = QueueOrder { kinds: vec![Waits::Reviews, Waits::Needs], ..QueueOrder::default() };
        let ordered = glance_of(&rows, &rows, &[review("o/app#4", "App", NOW)], &[], reviews, &[], HashMap::new(), &Working::default(), NOW);
        assert_eq!(keys(&ordered)[..3], [("pr:o/app#4", GlanceState::Review), ("n", GlanceState::Needs), ("maps", GlanceState::Working)]);
        // A Focus on another project leaves it out.
        assert!(!glance_of(&rows[3..], &rows[3..], &[], &[], QueueOrder::default(), &["Atlas".into()], HashMap::new(), &Working::default(), NOW).wanted);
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
        assert_eq!(glance_of(&[], &rows, &[], &[], QueueOrder::default(), &[], HashMap::new(), &Working::default(), NOW), SessionsGlance::default());
    }

    #[test]
    fn what_was_dealt_with_is_left_out_until_it_waits_anew() {
        let rows = [row("a", "A", Status::Needs, NOW - 40), row("b", "B", Status::Unread, NOW - 30)];
        let with = |at: i64| glance_of(&rows, &rows, &[], &[], QueueOrder::default(), &[], HashMap::from([("a".to_string(), at)]), &Working::default(), NOW);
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
        let got = glance_of(&rows, &rows, &reviews, &[], QueueOrder::default(), &["Atlas".into()], HashMap::new(), &Working::default(), NOW);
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
