//! The Todos page reads each Mac's list on demand. The Mac decides which section a todo
//! belongs to, including what its dependencies and PRs mean. Keep the names it uses for
//! editing separate from the ones that line up across Macs on the phone.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use codealong_peer::api::{self, params::TodoChange, TodoCard, TodoSection};
use codealong_peer::feed::remote_key;

use crate::{project_list, Core, CoreError, Feeds, Projects, SessionLabel, ELSEWHERE};

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum TodoStatus {
    Todo,
    InProgress,
    Done,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TodoRow {
    pub key: String,
    pub device: String,
    pub device_name: String,
    pub id: String,
    pub version: u64,
    pub title: String,
    pub description: String,
    /// Its description on one line, as it reads drawn as Markdown, for its row (the Mac's
    /// DescriptionEditor.tsx `descriptionLine`): no `##`, backticks or `**`, links as their words,
    /// lists without their markers, a code block's lines as written, its pictures left out.
    pub line: String,
    pub project: String,
    pub mac_project: String,
    pub status: TodoStatus,
    pub due: Option<String>,
    pub labels: Vec<SessionLabel>,
    pub sessions: Vec<String>,
    pub note: Option<String>,
    pub blocked_by: Vec<String>,
}

/// A todo that waits on you because it's due, as a Mac's feed says (`QueueSettings::due`): Queue
/// lists it without asking for every todo there.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct DueRow {
    /// Its key in Queue: `todo:` and its key here.
    pub key: String,
    /// And by each other Mac that has it too, which it's the one row for.
    pub also: Vec<String>,
    pub device: String,
    pub device_name: String,
    pub id: String,
    pub title: String,
    pub project: String,
    /// The day it's due, as `2026-10-03`.
    pub due: Option<String>,
    /// The start of that day there, since when it waits on you, a moment later for each after the
    /// first, so the ones due on one day keep their Mac's order.
    pub since: i64,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TodoGroup {
    pub title: String,
    pub rows: Vec<TodoRow>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TodoMac {
    pub key: String,
    pub name: String,
    pub writable: bool,
    pub projects: Vec<String>,
    /// The project picked on the phone as this Mac calls it.
    pub selected: String,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TodoPage {
    pub macs: Vec<TodoMac>,
    pub new_on: Option<String>,
    pub problems: Vec<String>,
    pub projects: Vec<String>,
    pub groups: Vec<TodoGroup>,
}

/// Keep each Mac's answer while refreshing the others or changing the project.
/// The cards stay in Rust until the page has filtered and grouped them.
#[derive(uniffi::Object)]
pub struct TodoAnswer {
    done: bool,
    cards: Option<Arc<Vec<TodoCard>>>,
    problem: Option<String>,
}

impl TodoAnswer {
    /// A timeout shouldn't take away the last good list. Keep just its cards,
    /// not a chain of every failed read.
    fn from_read(done: bool, result: Result<Vec<TodoCard>, String>, previous: Option<Arc<Self>>) -> Arc<Self> {
        let (cards, problem) = match result {
            Ok(cards) => (Some(Arc::new(cards)), None),
            Err(error) => (previous.filter(|a| a.done == done).and_then(|a| a.cards.clone()), Some(error)),
        };
        Arc::new(Self { done, cards, problem })
    }
}

/// The picker includes worktrees with no listed sessions. Track the inputs to
/// Projects::of_feeds and orchestrated in Mac and lane order, since the first match wins.
pub(crate) fn project_version(feeds: &Feeds) -> u64 {
    let mut version = DefaultHasher::new();
    for (device, feed) in feeds {
        device.key.hash(&mut version);
        feed.lanes.len().hash(&mut version);
        for lane in &feed.lanes {
            (&lane.project, &lane.repo_slug, &lane.repo_slug_now).hash(&mut version);
        }
    }
    version.finish()
}

/// A due todo's key in Queue, by the Mac `short` and its ID there.
pub(crate) fn due_key(short: &str, id: &str) -> String {
    format!("todo:{}", remote_key(short, id))
}

/// The todos that are due where a Mac's queue has them, once each. Your Macs share their todos, and
/// each has an ID of its own for one (the Mac's todos/sync.rs), so one another Mac has too is known
/// by what it says: the same words, due the same day, in the same project, one there for one here.
/// It's opened on a Mac that can change it, or failing that, one that can answer.
pub(crate) fn due_rows(feeds: &Feeds) -> Vec<DueRow> {
    let projects = Projects::of_feeds(feeds);
    let mut out: Vec<DueRow> = Vec::new();
    let mut macs: Vec<_> = feeds.iter().collect();
    macs.sort_by_key(|(d, _)| (!d.online, !d.remote_control));
    for (d, feed) in macs {
        let mut others: Vec<usize> = (0..out.len()).collect();
        for (i, t) in feed.device.queue.iter().flat_map(|q| &q.due).enumerate() {
            let project = if t.project.is_empty() { ELSEWHERE.into() } else { projects.orchestrated(&feed.lanes, &t.project) };
            if let Some(same) = others.iter().position(|o| (&out[*o].title, &out[*o].due, &out[*o].project) == (&t.title, &t.due, &project)) {
                let row = others.remove(same);
                out[row].also.push(due_key(&d.short, &t.id));
                continue;
            }
            out.push(DueRow { key: due_key(&d.short, &t.id), also: Vec::new(), device: d.key.clone(), device_name: d.name.clone(), id: t.id.clone(), title: t.title.clone(), project, due: t.due.clone(), since: t.since + i as i64 });
        }
    }
    out
}

fn page(feeds: &Feeds, answers: &HashMap<String, Arc<TodoAnswer>>, project: &str, done: bool) -> TodoPage {
    let projects = Projects::of_feeds(feeds);
    let mut macs = Vec::new();
    let mut problems = Vec::new();
    let mut names = Vec::new();
    let mut rows = Vec::new();
    let mut pending = false;
    // Keep the linked order regardless of which Mac answered first.
    for (d, feed) in feeds {
        // The header already offers to link a Mac again when it forgot this phone.
        if !d.linked_back { continue; }
        let answer = answers.get(&d.key).filter(|a| a.done == done);
        if !d.online {
            problems.push(format!("{} isn’t connected.", d.name));
        } else if let Some(e) = answer.and_then(|a| a.problem.as_ref()) {
            problems.push(if e.contains(&d.name) { e.clone() } else { format!("{}: {e}", d.name) });
        } else if answer.is_none() {
            pending = true;
        }
        let Some(answer) = answer else { continue };
        let Some(cards) = answer.cards.as_deref() else { continue };
        let here = |p: &str| if p.is_empty() { ELSEWHERE.into() } else { projects.orchestrated(&feed.lanes, p) };
        let choices = project_list(feed.lanes.iter().map(|l| l.project.as_str()).chain(cards.iter().map(|t| t.project.as_str())).filter(|p| !p.is_empty() && *p != ELSEWHERE));
        let selected = if project == ELSEWHERE { String::new() } else { choices.iter().find(|p| here(p) == project).cloned().unwrap_or_else(|| project.into()) };
        let writable = d.online && d.remote_control && answer.problem.is_none();
        macs.push(TodoMac { key: d.key.clone(), name: d.name.clone(), writable, projects: choices, selected });
        for t in cards {
            let name = here(&t.project);
            names.push(name.clone());
            if !project.is_empty() && name != project { continue; }
            let status = match t.status {
                api::TodoStatus::Todo => TodoStatus::Todo,
                api::TodoStatus::InProgress => TodoStatus::InProgress,
                api::TodoStatus::Done => TodoStatus::Done,
            };
            rows.push((t.section, t.done_at.unwrap_or_default(), TodoRow {
                key: remote_key(&d.short, &t.id), device: d.key.clone(), device_name: d.name.clone(),
                id: t.id.clone(), version: t.version, title: t.title.clone(), description: t.description.clone(),
                line: crate::md::description_line(&t.description), project: name, mac_project: t.project.clone(), status, due: t.due.clone(),
                labels: t.labels.iter().map(SessionLabel::from).collect(),
                sessions: t.sessions.iter().map(|k| remote_key(&d.short, k)).collect(),
                note: t.note.clone(), blocked_by: t.blocked_by.clone(),
            }));
        }
    }
    // Prefer a Mac with the selected project. Don't offer a different default while
    // the one that knows the project may still be answering.
    let mut writable = macs.iter().filter(|m| m.writable);
    let new_on = writable.clone().find(|m| m.selected.is_empty() || m.projects.contains(&m.selected))
        .or_else(|| if pending { None } else { writable.next() }).map(|m| m.key.clone());

    // The Mac's todoSections order. Within each section keep each Mac's order, except
    // Done, where the last completed comes first across all Macs.
    use TodoSection::*;
    let groups = [(InProgress, "In progress"), (Review, "In review"), (Ready, "Ready"), (Waiting, "Waiting"), (Done, "Done")].into_iter().filter_map(|(section, title)| {
        let mut group: Vec<_> = rows.extract_if(.., |(s, _, _)| *s == section).collect();
        if section == Done { group.sort_by_key(|(_, at, _)| std::cmp::Reverse(*at)); }
        (!group.is_empty()).then(|| TodoGroup { title: title.into(), rows: group.into_iter().map(|(_, _, r)| r).collect() })
    }).collect();
    TodoPage { macs, new_on, problems, projects: project_list(names.iter().map(String::as_str)), groups }
}

/// A new todo's id stays with the draft if its Mac took it but the answer didn't come.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TodoDraft {
    pub id: String,
    pub title: String,
    pub description: String,
    pub project: String,
    pub status: TodoStatus,
}

fn change(draft: TodoDraft, original: Option<TodoRow>) -> TodoChange {
    let TodoDraft { id, title, description, project, status } = draft;
    let Some(old) = original else { return TodoChange::Create { id, title, description, project } };
    TodoChange::Update {
        id: old.id,
        version: old.version,
        title: (title != old.title).then_some(title),
        description: (description != old.description).then_some(description),
        project: (project != old.mac_project).then_some(project),
        // Repeating In progress clears a review or a wait on the Mac.
        status: (status != old.status).then_some(match status {
            TodoStatus::Todo => api::TodoStatus::Todo,
            TodoStatus::InProgress => api::TodoStatus::InProgress,
            TodoStatus::Done => api::TodoStatus::Done,
        }),
    }
}

#[uniffi::export]
impl Core {
    pub fn read_todos(&self, device: String, done: bool, previous: Option<Arc<TodoAnswer>>) -> Arc<TodoAnswer> {
        TodoAnswer::from_read(done, self.client.todo_list(&device, done), previous)
    }

    pub fn todo_page(&self, answers: HashMap<String, Arc<TodoAnswer>>, project: String, done: bool) -> TodoPage {
        self.client.with_feeds(|feeds| page(feeds, &answers, &project, done))
    }

    pub fn save_todo(&self, device: String, draft: TodoDraft, original: Option<TodoRow>) -> Result<(), CoreError> {
        let mac = original.as_ref().map(|r| r.device.clone()).unwrap_or(device);
        self.client.todo_change(&mac, change(draft, original))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::{client::Device, feed::Replica, model::Lane};

    fn device(key: &str) -> Device {
        Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: key == "one", app: String::new(), loading: false, linked_back: true }
    }

    fn card(id: &str, section: TodoSection) -> TodoCard {
        TodoCard { id: id.into(), title: "Build".into(), description: "All packages".into(), project: "Atlas".into(), section, status: api::TodoStatus::InProgress, version: 7, done_at: None, due: None, labels: vec![], sessions: vec!["s1".into()], note: None, blocked_by: vec![] }
    }

    fn answer(cards: Vec<TodoCard>) -> Arc<TodoAnswer> {
        TodoAnswer::from_read(false, Ok(cards), None)
    }

    #[test]
    fn todo_lists_keep_macs_and_sessions_apart_and_their_order_within_sections() {
        use TodoSection::*;
        let r = Replica::default();
        let forgotten = Device { linked_back: false, ..device("forgotten") };
        let offline = Device { online: false, ..device("away") };
        let feeds = [(device("one"), &r), (device("two"), &r), (device("old"), &r), (forgotten, &r), (offline, &r)];
        let answers = HashMap::from([
            ("one".into(), answer(vec![card("b", Waiting), card("c", Review), card("a", Review)])),
            ("two".into(), answer(vec![card("a", Review), TodoCard { project: String::new(), ..card("d", Ready) }])),
            ("old".into(), TodoAnswer::from_read(false, Err("Update Codealong on old to use Todos.".into()), None)),
        ]);
        let list = page(&feeds, &answers, "Atlas", false);
        assert_eq!(list.projects, ["Atlas", ELSEWHERE]);
        assert_eq!(list.macs.iter().map(|m| m.writable).collect::<Vec<_>>(), [true, false]);
        assert_eq!(list.problems, ["Update Codealong on old to use Todos.", "away isn’t connected."]);
        assert_eq!(list.groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["In review", "Waiting"]);
        let rows = &list.groups[0].rows;
        assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["@one:c", "@one:a", "@two:a"]);
        assert_eq!(rows[2].sessions, ["@two:s1"]);
        let unfiled = page(&feeds, &answers, ELSEWHERE, false);
        assert_eq!(unfiled.groups[0].rows[0].id, "d");
        assert_eq!(unfiled.macs[0].selected, "");
    }

    #[test]
    fn a_lost_connection_or_failed_refresh_keeps_the_last_list_read_only() {
        let r = Replica::default();
        let list = |d: Device, a| page(&[(d, &r)], &HashMap::from([("one".into(), a)]), "", false);
        let good = answer(vec![card("a", TodoSection::Ready)]);
        let away = list(Device { online: false, ..device("one") }, good.clone());
        assert_eq!(away.groups[0].rows[0].id, "a");
        assert_eq!(away.new_on, None);
        assert!(!away.macs[0].writable);
        let failed = TodoAnswer::from_read(false, Err("Timed out.".into()), Some(good));
        let stale = list(device("one"), failed.clone());
        assert_eq!(stale.groups, away.groups);
        assert_eq!(stale.problems, ["one: Timed out."]);
        assert!(!stale.macs[0].writable);
        assert!(list(Device { linked_back: false, ..device("one") }, failed.clone()).groups.is_empty());
        let fresh = list(device("one"), TodoAnswer::from_read(false, Ok(vec![]), Some(failed)));
        assert!(fresh.groups.is_empty() && fresh.problems.is_empty() && fresh.macs[0].writable);
    }

    #[test]
    fn projects_without_sessions_refresh_the_picker_and_line_up_by_repo() {
        let mut first = Replica::default();
        let second = Replica {
            lanes: vec![Lane { repo_slug: Some("northwind/app".into()), ..Lane::new("/src/app", "Atlas", "app") }],
            ..Default::default()
        };
        let answers = HashMap::from([
            ("one".into(), answer(vec![])),
            ("two".into(), answer(vec![card("a", TodoSection::Ready)])),
        ]);
        let snapshot = |first: &Replica| {
            let feeds = [(device("one"), first), (device("two"), &second)];
            (project_version(&feeds), page(&feeds, &answers, "", false))
        };
        let (empty, _) = snapshot(&first);
        first.lanes.push(Lane::new("/src/guide", "Northwind", "guide"));
        let (added, list) = snapshot(&first);
        assert_ne!(added, empty);
        assert_eq!(list.macs[0].projects, ["Northwind"]);
        assert_eq!(list.projects, ["Atlas"]);
        first.lanes[0].repo_slug_now = Some("northwind/app".into());
        let (linked, list) = snapshot(&first);
        assert_ne!(linked, added);
        assert_eq!(list.projects, ["Northwind"]);
        first.lanes[0].branch = Some("draft".into());
        assert_eq!(snapshot(&first).0, linked);
    }

    #[test]
    fn todos_due_are_listed_once_whichever_macs_have_them() {
        use codealong_peer::feed::{DeviceInfo, DueTodo, QueueSettings};
        let due = |id: &str, title: &str, project: &str| DueTodo { id: id.into(), title: title.into(), project: project.into(), due: Some("2026-10-03".into()), since: 40 };
        let mac = |name: &str, due: Vec<DueTodo>| Replica {
            lanes: vec![Lane { repo_slug: Some("northwind/app".into()), ..Lane::new("/src/app", name, "app") }],
            device: DeviceInfo { queue: Some(QueueSettings { order: vec!["due".into()], due, ..Default::default() }), ..Default::default() },
            ..Default::default()
        };
        // Each Mac has its own ID for one they share and its own name for the project, and one ID
        // can be of two that have nothing to do with each other.
        let studio = mac("Northwind", vec![due("t-9", "Renew the certificate", "Northwind"), due("t-1", "Reply to the auditors", "")]);
        let laptop = mac("Atlas", vec![due("t-1", "Renew the certificate", "Atlas"), due("t-3", "Renew the certificate", "")]);
        let before = Replica::default();
        let said = |feeds: &Feeds| due_rows(feeds).into_iter().map(|r| (r.device, r.id, r.project)).collect::<Vec<_>>();
        let one = |device: &str, id: &str, project: &str| (device.to_string(), id.to_string(), project.to_string());
        let all = said(&[(device("before"), &before), (device("studio"), &studio), (device("laptop"), &laptop)]);
        assert_eq!(all, [one("studio", "t-9", "Northwind"), one("studio", "t-1", ELSEWHERE), one("laptop", "t-3", ELSEWHERE)]);
        // By the laptop's name for it, as a talk with its queue has it, it's that row, not the studio's own t-1.
        let also: Vec<Vec<String>> = due_rows(&[(device("studio"), &studio), (device("laptop"), &laptop)]).into_iter().map(|r| r.also).collect();
        assert_eq!(also, [vec![due_key(&device("laptop").short, "t-1")], vec![], vec![]]);
        // With the first away, the shared one is the other's to open.
        let away = said(&[(Device { online: false, ..device("studio") }, &studio), (device("laptop"), &laptop)]);
        assert_eq!(away, [one("laptop", "t-1", "Northwind"), one("laptop", "t-3", ELSEWHERE), one("studio", "t-1", ELSEWHERE)]);
        // A Mac that takes changes has it before one that doesn't.
        let writable = Device { remote_control: true, ..device("laptop") };
        assert_eq!(said(&[(device("studio"), &studio), (writable, &laptop)])[0], one("laptop", "t-1", "Northwind"));
        // Two a Mac has itself are two, in its order, and one there is only one of them here.
        let two = mac("Atlas", vec![due("t-5", "Reply to the auditors", ""), due("t-6", "Reply to the auditors", "")]);
        assert_eq!(said(&[(device("studio"), &studio), (device("laptop"), &two)]).len(), 3);
        let twice = mac("Northwind", vec![due("t-1", "Call back", ""), due("t-0", "Call back", "")]);
        let rows = due_rows(&[(device("studio"), &twice)]);
        assert_eq!(rows.iter().map(|r| (r.id.as_str(), r.since)).collect::<Vec<_>>(), [("t-1", 40), ("t-0", 41)]);
        assert!(rows[0].key.starts_with("todo:@") && rows[0].key.ends_with(":t-1"));
    }

    #[test]
    fn the_default_mac_knows_the_project_even_by_another_name() {
        let replica = |name: &str| Replica {
            lanes: vec![Lane { repo_slug: Some("northwind/app".into()), ..Lane::new("/src/app", name, "app") }],
            ..Default::default()
        };
        let first = Replica::default();
        let studio = replica("Northwind");
        let laptop = replica("Atlas");
        let second = Device { remote_control: true, ..device("two") };
        let feeds = [(device("one"), &first), (device("studio"), &studio), (second, &laptop)];
        let unrelated = TodoCard { project: "Kestrel".into(), ..card("a", TodoSection::Ready) };
        let mut answers = HashMap::from([("one".into(), answer(vec![unrelated]))]);
        assert_eq!(page(&feeds, &answers, "Northwind", false).new_on, None);
        assert_eq!(page(&feeds, &answers, "", false).groups[0].rows[0].id, "a");
        answers.insert("two".into(), answer(vec![card("b", TodoSection::Ready)]));
        let list = page(&feeds, &answers, "Northwind", false);
        assert_eq!(list.new_on.as_deref(), Some("two"));
        assert_eq!(list.macs[1].selected, "Atlas");
        assert_eq!(list.groups[0].rows[0].mac_project, "Atlas");
        assert_eq!(list.groups[0].rows[0].project, "Northwind");
    }

    #[test]
    fn done_sorts_across_macs_and_ignores_an_open_list_still_refreshing() {
        let r = Replica::default();
        let feeds = [(device("one"), &r), (device("two"), &r), (device("three"), &r)];
        let finished = |id: &str, at| TodoCard { status: api::TodoStatus::Done, done_at: Some(at), ..card(id, TodoSection::Done) };
        let answers = HashMap::from([
            ("two".into(), TodoAnswer::from_read(true, Ok(vec![finished("b", 20)]), None)),
            ("one".into(), TodoAnswer::from_read(true, Ok(vec![finished("a", 10), finished("c", 30)]), None)),
            ("three".into(), answer(vec![card("open", TodoSection::Ready)])),
        ]);
        let list = page(&feeds, &answers, "", true);
        assert_eq!(list.groups.len(), 1);
        assert_eq!(list.groups[0].rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["c", "b", "a"]);
    }

    #[test]
    fn a_todo_edit_does_not_clear_a_review_or_copy_the_phones_project_name() {
        let replica = Replica::default();
        let answers = HashMap::from([("one".into(), answer(vec![card("a", TodoSection::Review)]))]);
        let mut row = page(&[(device("one"), &replica)], &answers, "", false).groups.remove(0).rows.remove(0);
        row.project = "Northwind".into();
        let draft = TodoDraft { id: row.id.clone(), title: "Build again".into(), description: row.description.clone(), project: row.mac_project.clone(), status: row.status };
        assert_eq!(change(draft.clone(), Some(row.clone())), TodoChange::Update { id: "a".into(), version: 7, title: Some("Build again".into()), description: None, project: None, status: None });
        assert!(matches!(change(TodoDraft { status: TodoStatus::Done, ..draft.clone() }, Some(row)), TodoChange::Update { status: Some(api::TodoStatus::Done), .. }));
        assert_eq!(change(draft, None), TodoChange::Create { id: "a".into(), title: "Build again".into(), description: "All packages".into(), project: "Atlas".into() });
    }
}
