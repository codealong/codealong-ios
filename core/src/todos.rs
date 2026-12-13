//! The Todos page reads each Mac's list on demand. The Mac decides which section a todo
//! belongs to, including what its dependencies and PRs mean. Keep the names it uses for
//! editing separate from the ones that line up across Macs on the phone.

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
    pub project: String,
    pub mac_project: String,
    pub status: TodoStatus,
    pub due: Option<String>,
    pub labels: Vec<SessionLabel>,
    pub sessions: Vec<String>,
    pub note: Option<String>,
    pub blocked_by: Vec<String>,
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
    pub problems: Vec<String>,
    pub projects: Vec<String>,
    pub groups: Vec<TodoGroup>,
}

type Answer = (String, Result<Vec<TodoCard>, String>);

fn page(feeds: &Feeds, answers: Vec<Answer>, project: &str) -> TodoPage {
    let projects = Projects::of_feeds(feeds);
    let mut macs = Vec::new();
    let mut problems = Vec::new();
    let mut names = Vec::new();
    let mut rows = Vec::new();
    for (key, answer) in answers {
        let Some((d, feed)) = feeds.iter().find(|(d, _)| d.key == key) else { continue };
        let cards = match answer {
            Ok(cards) => cards,
            Err(e) => {
                problems.push(format!("{}: {e}", d.name));
                continue;
            }
        };
        let here = |p: &str| if p.is_empty() { ELSEWHERE.into() } else { projects.orchestrated(&feed.lanes, p) };
        let choices = project_list(feed.lanes.iter().map(|l| l.project.as_str()).chain(cards.iter().map(|t| t.project.as_str())).filter(|p| !p.is_empty() && *p != ELSEWHERE));
        let selected = if project == ELSEWHERE { String::new() } else { choices.iter().find(|p| here(p) == project).cloned().unwrap_or_else(|| project.into()) };
        macs.push(TodoMac { key, name: d.name.clone(), writable: d.online && d.linked_back && d.remote_control, projects: choices, selected });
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
                id: t.id, version: t.version, title: t.title, description: t.description,
                project: name, mac_project: t.project, status, due: t.due,
                labels: t.labels.iter().map(SessionLabel::from).collect(),
                sessions: t.sessions.iter().map(|k| remote_key(&d.short, k)).collect(),
                note: t.note, blocked_by: t.blocked_by,
            }));
        }
    }
    // The Mac's todoSections order. Within each section keep each Mac's order, except
    // Done, where the last completed comes first across all Macs.
    use TodoSection::*;
    let groups = [(InProgress, "In progress"), (Review, "In review"), (Ready, "Ready"), (Waiting, "Waiting"), (Done, "Done")].into_iter().filter_map(|(section, title)| {
        let mut group: Vec<_> = rows.iter().filter(|(s, _, _)| *s == section).collect();
        if section == Done { group.sort_by_key(|(_, at, _)| std::cmp::Reverse(*at)); }
        (!group.is_empty()).then(|| TodoGroup { title: title.into(), rows: group.into_iter().map(|(_, _, r)| r.clone()).collect() })
    }).collect();
    TodoPage { macs, problems, projects: project_list(names.iter().map(String::as_str)), groups }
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
        status: (status != old.status).then(|| match status {
            TodoStatus::Todo => api::TodoStatus::Todo,
            TodoStatus::InProgress => api::TodoStatus::InProgress,
            TodoStatus::Done => api::TodoStatus::Done,
        }),
    }
}

#[uniffi::export]
impl Core {
    pub fn todo_page(&self, project: String, done: bool) -> TodoPage {
        // Never wait for a reply while holding the feeds lock.
        let answers = std::thread::scope(|scope| {
            let reads: Vec<_> = self.client.devices().into_iter().map(|d| scope.spawn(move || {
                let answer = if !d.online || !d.linked_back { Err("Not connected.".into()) } else { self.client.todo_list(&d.key, done) };
                (d.key, answer)
            })).collect();
            reads.into_iter().map(|r| r.join().unwrap()).collect()
        });
        self.client.with_feeds(|feeds| page(feeds, answers, &project))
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
    use codealong_peer::{client::Device, feed::Replica};

    fn device(key: &str) -> Device {
        Device { key: key.into(), short: key.into(), name: key.into(), online: true, since: None, last_seen: None, remote_control: key == "one", app: String::new(), loading: false, linked_back: true }
    }

    fn card(id: &str, section: TodoSection) -> TodoCard {
        TodoCard { id: id.into(), title: "Build".into(), description: "All packages".into(), project: "Atlas".into(), section, status: api::TodoStatus::InProgress, version: 7, done_at: None, due: None, labels: vec![], sessions: vec!["s1".into()], note: None, blocked_by: vec![] }
    }

    #[test]
    fn todo_lists_keep_macs_and_sessions_apart_and_their_order_within_sections() {
        use TodoSection::*;
        let r = Replica::default();
        let feeds = [(device("one"), &r), (device("two"), &r), (device("old"), &r)];
        let answers = || vec![
            ("one".into(), Ok(vec![card("b", Waiting), card("c", Review), card("a", Review)])),
            ("two".into(), Ok(vec![card("a", Review), TodoCard { project: String::new(), ..card("d", Ready) }])),
            ("old".into(), Err("Update Codealong".into())),
        ];
        let list = page(&feeds, answers(), "Atlas");
        assert_eq!(list.projects, ["Atlas", ELSEWHERE]);
        assert_eq!(list.macs.iter().map(|m| m.writable).collect::<Vec<_>>(), [true, false]);
        assert_eq!(list.problems, ["old: Update Codealong"]);
        assert_eq!(list.groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["In review", "Waiting"]);
        let rows = &list.groups[0].rows;
        assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["@one:c", "@one:a", "@two:a"]);
        assert_eq!(rows[2].sessions, ["@two:s1"]);
        let unfiled = page(&feeds, answers(), ELSEWHERE);
        assert_eq!(unfiled.groups[0].rows[0].id, "d");
        assert_eq!(unfiled.macs[0].selected, "");
    }

    #[test]
    fn a_todo_edit_does_not_clear_a_review_or_copy_the_phones_project_name() {
        let replica = Replica::default();
        let mut row = page(&[(device("one"), &replica)], vec![("one".into(), Ok(vec![card("a", TodoSection::Review)]))], "").groups.remove(0).rows.remove(0);
        row.project = "Northwind".into();
        let draft = TodoDraft { id: row.id.clone(), title: "Build again".into(), description: row.description.clone(), project: row.mac_project.clone(), status: row.status };
        assert_eq!(change(draft.clone(), Some(row.clone())), TodoChange::Update { id: "a".into(), version: 7, title: Some("Build again".into()), description: None, project: None, status: None });
        assert!(matches!(change(TodoDraft { status: TodoStatus::Done, ..draft.clone() }, Some(row)), TodoChange::Update { status: Some(api::TodoStatus::Done), .. }));
        assert_eq!(change(draft.clone(), None), change(draft, None));
    }
}
