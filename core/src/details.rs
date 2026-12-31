//! What a session's header on the Mac says of it (SessionHeader.tsx), for the details pulled down
//! from its title here: where it stands and since when, the sessions that came of it, the pages it
//! made, and what the Mac has under Details. The rest of that header (its PRs, labels, files,
//! browser tabs, who it talks with) is on its row already.

use std::collections::HashSet;

use codealong_peer::model::{Lane, Session};

use crate::{archive, helpers, here_key, home_as_tilde, loopback, model_name, remote_key, session_rows_with, split_remote, Core, Feeds, HelperLine, InboxSection, Mark, SessionRow, SnoozeWake, StartModel, Status};

#[derive(uniffi::Record, Clone, Debug, Default, PartialEq)]
pub struct SessionDetails {
    /// Where it stands and since when, with live times (`{ago:<ms>}`): "Your turn · {ago:…} · quiet".
    pub stands: String,
    /// The sessions that came of it: its helpers, the ones its agent started and the ones it was
    /// forked into. What waits on you comes first, then the latest active; the finished ones,
    /// `folded`, come after them all.
    pub came: Vec<HelperLine>,
    /// The pages it made or showed you, the latest first, then its worktree's preview where this
    /// phone can open it.
    pub pages: Vec<WebPage>,
    /// What the Mac has under Details, in its order.
    pub facts: Vec<Fact>,
}

/// A page on the web, by what it's called.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct WebPage {
    pub title: String,
    pub url: String,
}

/// A line under Details: "Folder", `~/projects/atlas`.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub name: String,
    /// With live times, unless it's `code`.
    pub value: String,
    /// A path, an id or a command, to show and copy as it's written.
    pub code: bool,
}

#[uniffi::export]
impl Core {
    /// What's pulled down from a session's title says of it, from what its Mac last sent. `models`
    /// are its account's, as its Mac names them (`StartAccount::models`).
    pub fn session_details(&self, session: SessionRow, models: Vec<StartModel>) -> SessionDetails {
        self.client.with_feeds(|feeds| details(feeds, &self.kept_archive(), &session, &models))
    }
}

fn details(feeds: &Feeds, kept: &archive::Archive, row: &SessionRow, models: &[StartModel]) -> SessionDetails {
    let own = split_remote(&row.key).and_then(|(device, own)| {
        let feed = feeds.iter().find(|(d, _)| d.short == device || d.key == device)?;
        Some((feed, own))
    });
    let Some(((device, replica), own)) = own else {
        return SessionDetails { stands: stands(row, None), facts: facts(row, None, models), ..Default::default() };
    };
    let kept_here = if archive::has_archived(replica) { kept.of(&device.key) } else { Vec::new() };
    let found = replica
        .lanes
        .iter()
        .flat_map(|l| l.sessions.iter().map(move |s| (l, s)))
        .filter(|(_, s)| s.key == own)
        // It shows under every worktree it worked in: its own is the one it's no visitor to.
        .min_by_key(|(_, s)| s.visitor.is_some())
        .or_else(|| kept_here.iter().map(|e| (&e.lane, &e.session)).find(|(_, s)| s.key == own));
    SessionDetails { stands: stands(row, found.map(|(_, s)| s)), came: came(feeds, kept, row), pages: found.map(|(l, s)| pages(l, s)).unwrap_or_default(), facts: facts(row, found, models) }
}

/// Where it stands, and since when, as the first line under the Mac's title says it
/// (SessionHeader.tsx `status`). The Mac's glyph beside that title says the state itself; here the
/// line leads with it.
fn stands(row: &SessionRow, s: Option<&Session>) -> String {
    // Snoozed apart it has no mark in a list, and still waits on you, say, for when it's back.
    let mark = match row.status {
        _ if row.mark != Mark::Quiet => row.mark,
        Status::Needs => Mark::Needs,
        Status::Error => Mark::Error,
        Status::Unread => Mark::Unread,
        _ => row.mark,
    };
    let began = row.status_since.filter(|t| *t > 0).unwrap_or(row.last_activity);
    let mut said = if row.aside {
        format!("On the side \u{b7} {{ago:{}}}", s.and_then(|s| s.aside).unwrap_or(began))
    } else if let Some(waits) = row.waits_on.as_ref().filter(|_| row.waits_on_helpers) {
        waits.since.map_or_else(|| waits.lead.clone(), |t| format!("{} \u{b7} for {{for:{t}}}", waits.lead))
    } else if mark == Mark::Stuck {
        format!("Stuck \u{b7} silent for {{for:{}}}", s.and_then(|s| s.stalled_since).unwrap_or(began))
    } else if matches!(mark, Mark::Working | Mark::Waiting) && !row.device_online {
        // Rather than a turn counting up that may be long over.
        "Working when last seen".into()
    } else if matches!(mark, Mark::Working | Mark::Waiting) {
        let since = if row.at_work { row.since } else { began };
        format!("{} for {{for:{since}}}", word(mark))
    } else {
        format!("{} \u{b7} {{ago:{began}}}", word(mark))
    };
    // One at work is snoozed too, until its turn ends, say, though it's listed with what's working.
    if row.snoozed {
        let until = row.snoozed_until.or_else(|| s.and_then(|s| s.snoozed_until));
        said += &match (row.snoozed_wake, until) {
            (Some(SnoozeWake::Room), _) => " \u{b7} snoozed until its account has room".to_string(),
            (Some(SnoozeWake::ChecksDone), _) => " \u{b7} snoozed until CI finishes".to_string(),
            (Some(SnoozeWake::TurnDone), _) => " \u{b7} snoozed until its turn ends".to_string(),
            (Some(SnoozeWake::PrActivity), Some(until)) => format!(" \u{b7} snoozed, back {{until:{until}}} or on PR activity"),
            (_, Some(until)) => format!(" \u{b7} snoozed, back {{until:{until}}}"),
            (_, None) => " \u{b7} snoozed".to_string(),
        };
    }
    for (on, words) in [(row.quiet, "quiet"), (row.agent_seen.is_some(), "seen by its agent"), (s.is_some_and(|s| s.done_after.is_some()), "done after this turn")] {
        if on {
            said += &format!(" \u{b7} {words}");
        }
    }
    said
}

/// A session's state in words, as VoiceOver says its mark on its row (QuickRows.swift).
fn word(mark: Mark) -> &'static str {
    match mark {
        Mark::Needs => "Needs you",
        Mark::Error => "Error",
        Mark::Working => "Working",
        Mark::Waiting => "Waiting",
        Mark::Unread => "Your turn",
        Mark::Stuck => "Stuck",
        Mark::Hearing => "Listening",
        Mark::Archived => "Archived",
        Mark::Done => "Done",
        Mark::Quiet => "Idle",
    }
}

/// What came of a session, as its header's tree on the Mac lists it (lineage.ts `cameOf`,
/// `cameTree`): its helpers, on whichever Mac they run, and what its agent started or it was forked
/// into. The headless runs its commands started aren't here, which come by the hundred.
fn came(feeds: &Feeds, kept: &archive::Archive, row: &SessionRow) -> Vec<HelperLine> {
    // By the origin its Mac wrote down: a helper's row says whose helper it is in its place, and one
    // forked from another helper came of that one too.
    let mut from: HashSet<String> = HashSet::new();
    for (d, replica) in feeds {
        let archived = if archive::has_archived(replica) { kept.of(&d.key) } else { Vec::new() };
        let all = replica.lanes.iter().flat_map(|l| l.sessions.iter()).chain(archived.into_iter().map(|e| &e.session));
        from.extend(all.filter(|s| !s.headless && s.origin.as_ref().is_some_and(|o| here_key(&d.short, &o.key) == row.key)).map(|s| remote_key(&d.short, &s.key)));
    }
    let its = |r: &SessionRow| r.key != row.key && (r.helper_of.as_deref() == Some(row.key.as_str()) || from.contains(&r.key));
    let mut lines: Vec<HelperLine> = session_rows_with(feeds, true, kept).into_iter().filter(its).map(|r| HelperLine { with_it: r.incognito && row.incognito, folded: !in_sight(&r), depth: 1, row: r }).collect();
    let waits = |l: &HelperLine| l.row.section == InboxSection::NeedsYou;
    // One at work by when its turn began, so the rows hold still as they work (lineage.ts
    // `cameSessionAt`).
    let at = |r: &SessionRow| if r.status == Status::Working { [r.status_since, Some(r.last_prompt_at), r.started_at].into_iter().flatten().find(|t| *t > 0).unwrap_or(r.last_activity) } else { r.last_activity };
    lines.sort_by(|a, b| a.folded.cmp(&b.folded).then_with(|| waits(b).cmp(&waits(a))).then_with(|| at(&b.row).cmp(&at(&a.row))));
    lines
}

/// At work, waiting on you or with a turn to see, snoozed or not: not finished (lineage.ts `active`).
fn in_sight(r: &SessionRow) -> bool {
    !r.archived && (helpers::active(r) || matches!(r.status, Status::Needs | Status::Error | Status::Working) || (r.status == Status::Unread && !r.unattended))
}

fn pages(lane: &Lane, s: &Session) -> Vec<WebPage> {
    let web = |url: &str| url.starts_with("https://") || url.starts_with("http://");
    let mut pages: Vec<WebPage> = s
        .artifacts
        .iter()
        .filter(|a| web(&a.url))
        .map(|a| WebPage { title: if a.title.trim().is_empty() { a.url.clone() } else { a.title.trim().to_string() }, url: a.url.clone() })
        .collect();
    if let Some(p) = lane.preview.as_ref().filter(|p| web(&p.url) && !only_there(&p.url)) {
        pages.push(WebPage { title: "Preview".into(), url: p.url.clone() });
    }
    pages
}

/// An address only its Mac can open: its own (`loopback`), or a name a dev proxy there serves
/// under `.test`, which no name server elsewhere knows (RFC 6761).
fn only_there(url: &str) -> bool {
    let host = url.split_once("://").map_or(url, |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or("").trim_end_matches('.').to_lowercase();
    loopback(url) || host == "test" || host.ends_with(".test")
}

/// What the Mac has under Details, but for what's only of use there: its process, and what it cost,
/// which the Mac leaves out too for a session on another device.
fn facts(row: &SessionRow, found: Option<(&Lane, &Session)>, models: &[StartModel]) -> Vec<Fact> {
    let mut facts = Vec::new();
    let mut add = |name: &str, value: String, code: bool| {
        if !value.trim().is_empty() {
            facts.push(Fact { name: name.into(), value, code });
        }
    };
    let model = row.model.clone().map(|m| model_name(m, models.to_vec()));
    add("Account", [Some(row.account.clone()), model, row.effort.clone()].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} "), false);
    let mode = row.mode.as_ref().filter(|_| row.live).map(|m| m.label.clone());
    add("Mode", [mode, row.accepts_all.then(|| "Accepting all".to_string())].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} "), false);
    // What its Mac's chip says under the pointer (IncognitoBits.tsx `INCOGNITO_WORDS`).
    if row.incognito {
        add("Incognito", "Kept apart from your other sessions: their agents aren\u{2019}t shown it, it isn\u{2019}t shown them, and each is asked not to look for the other. Its helpers are in it too. Best effort: its conversation is kept on its Mac as any other\u{2019}s is.".into(), false);
    }
    if let Some((lane, _)) = found {
        add("Folder", home_as_tilde(&lane.path), true);
    }
    add("ID", row.id.clone(), true);
    if let Some(at) = row.started_at.filter(|t| *t > 0) {
        add("Started", format!("{{ago:{at}}}"), false);
    }
    if row.last_prompt_at > 0 {
        add("Last prompt", format!("{{ago:{}}}", row.last_prompt_at), false);
    }
    if let Some(app) = &row.host_app {
        add("Runs in", app.clone(), false);
    } else if let Some(resume) = found.and_then(|(_, s)| s.resume_command.clone()) {
        add("Resume", resume, true);
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::client::Device;
    use codealong_peer::feed::Replica;
    use codealong_peer::model::{Artifact, Harness, Helper, OriginHow, SessionOrigin, Status as SessionStatus, WaitingHelpers};

    fn mac(online: bool) -> Device {
        Device { key: "m-key".into(), short: "m".into(), name: "Mac".into(), online, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true }
    }

    fn s(id: &str, status: SessionStatus) -> Session {
        Session { status, status_since: Some(crate::now_ms() - 60_000), last_activity: crate::now_ms() - 60_000, ..Session::new(Harness::Claude, "claude", id) }
    }

    fn told(sessions: Vec<Session>, of: &str, online: bool) -> SessionDetails {
        told_in(Lane::new("/Users/me/projects/atlas", "Atlas", "atlas"), sessions, of, online)
    }

    fn told_in(mut lane: Lane, sessions: Vec<Session>, of: &str, online: bool) -> SessionDetails {
        lane.sessions = sessions;
        let replica = Replica { lanes: vec![lane], ..Replica::default() };
        let feeds = [(mac(online), &replica)];
        let kept = archive::Archive::default();
        let row = session_rows_with(&feeds, true, &kept).into_iter().find(|r| r.key == format!("@m:claude:claude:{of}")).unwrap();
        details(&feeds, &kept, &row, &[])
    }

    #[test]
    fn it_says_where_a_session_stands_and_since_when() {
        let at = |s: &Session| s.status_since.unwrap();
        let unread = Session { quiet: true, ..s("a", SessionStatus::Unread) };
        assert_eq!(told(vec![unread.clone()], "a", true).stands, format!("Your turn · {{ago:{}}} · quiet", at(&unread)));
        let working = s("a", SessionStatus::Working);
        assert_eq!(told(vec![working.clone()], "a", true).stands, format!("Working for {{for:{}}}", at(&working)));
        // Its Mac away, it may be long over.
        assert_eq!(told(vec![working], "a", false).stands, "Working when last seen");
        let stuck = Session { stalled_since: Some(7), ..s("a", SessionStatus::Working) };
        assert_eq!(told(vec![stuck], "a", true).stands, "Stuck · silent for {for:7}");
        let aside = Session { aside: Some(5), excerpt: Some("Bash · `make`".into()), ..s("a", SessionStatus::Needs) };
        assert_eq!(told(vec![aside], "a", true).stands, "On the side · {ago:5}");
        let boss = Session { waiting_helpers: Some(WaitingHelpers { working: 2, waiting: 0, since: 9 }), ..s("a", SessionStatus::Idle) };
        assert_eq!(told(vec![boss], "a", true).stands, "Waiting on 2 helpers · for {for:9}");
        let until = crate::now_ms() + 3_600_000;
        let snoozed = Session { snoozed_until: Some(until), ..s("a", SessionStatus::Idle) };
        assert!(told(vec![snoozed], "a", true).stands.ends_with(&format!(" · snoozed, back {{until:{until}}}")));
        // Snoozed while it asks you something, it still does.
        let asks = Session { snoozed_until: Some(until), excerpt: Some("Bash · `make`".into()), ..s("a", SessionStatus::Needs) };
        assert!(told(vec![asks], "a", true).stands.starts_with("Needs you · "));
        // What ends it sooner is said in place of its time, and one at work is snoozed too.
        use codealong_peer::model::SnoozeWake as Wake;
        let woken = |status, wake| told(vec![Session { snoozed_until: Some(until), snoozed_wake: Some(wake), ..s("a", status) }], "a", true).stands;
        assert!(woken(SessionStatus::Idle, Wake::ChecksDone).ends_with(" · snoozed until CI finishes"));
        assert!(woken(SessionStatus::Working, Wake::TurnDone).ends_with(" · snoozed until its turn ends"));
        assert!(woken(SessionStatus::Idle, Wake::PrActivity).ends_with(&format!(" · snoozed, back {{until:{until}}} or on PR activity")));
    }

    #[test]
    fn what_came_of_it_has_what_waits_on_you_first_and_the_finished_ones_folded() {
        let helper = |id: &str, status| Session { helper: Some(Helper { parent: Some("claude:claude:a".into()), ..Default::default() }), ..s(id, status) };
        let from = |id: &str, how, status| Session { origin: Some(SessionOrigin { key: "claude:claude:a".into(), how }), ..s(id, status) };
        let sessions = vec![
            s("a", SessionStatus::Idle),
            helper("done", SessionStatus::Stopped),
            helper("works", SessionStatus::Working),
            from("fork", OriginHow::Fork, SessionStatus::Idle),
            from("asks", OriginHow::Started, SessionStatus::Needs),
            Session { headless: true, ..from("run", OriginHow::Started, SessionStatus::Working) },
            s("another", SessionStatus::Working),
        ];
        let came = told(sessions, "a", true).came;
        let said: Vec<(&str, bool)> = came.iter().map(|l| (l.row.key.rsplit(':').next().unwrap(), l.folded)).collect();
        assert_eq!(said[..2], [("asks", false), ("works", false)]);
        let mut folded = said[2..].to_vec();
        folded.sort();
        assert_eq!(folded, [("done", true), ("fork", true)]);
    }

    #[test]
    fn what_came_of_it_is_found_on_any_mac_and_a_snoozed_one_that_asks_isnt_finished() {
        let helper = |id: &str, parent: &str, status| Session { helper: Some(Helper { parent: Some(parent.into()), ..Default::default() }), ..s(id, status) };
        let mut here = Lane::new("/Users/me/projects/atlas", "Atlas", "atlas");
        let snoozed = Session { snoozed_until: Some(crate::now_ms() + 3_600_000), excerpt: Some("Bash · `make`".into()), ..helper("snoozed", "claude:claude:a", SessionStatus::Needs) };
        here.sessions = vec![s("a", SessionStatus::Idle), snoozed];
        let mut there = Lane::new("/Users/me/projects/kestrel", "Kestrel", "kestrel");
        there.sessions = vec![helper("across", "@m:claude:claude:a", SessionStatus::Working)];
        let (one, two) = (Replica { lanes: vec![here], ..Replica::default() }, Replica { lanes: vec![there], ..Replica::default() });
        let feeds = [(mac(true), &one), (Device { key: "n-key".into(), short: "n".into(), ..mac(true) }, &two)];
        let kept = archive::Archive::default();
        let row = session_rows_with(&feeds, true, &kept).into_iter().find(|r| r.key == "@m:claude:claude:a").unwrap();
        let mut came: Vec<(String, bool)> = details(&feeds, &kept, &row, &[]).came.into_iter().map(|l| (l.row.key, l.folded)).collect();
        came.sort();
        assert_eq!(came, [("@m:claude:claude:snoozed".to_string(), false), ("@n:claude:claude:across".to_string(), false)]);
    }

    #[test]
    fn a_fork_of_a_helper_came_of_that_helper_and_of_whose_it_is() {
        let helps = Some(Helper { parent: Some("claude:claude:a".into()), ..Default::default() });
        let sessions = || {
            vec![
                s("a", SessionStatus::Idle),
                Session { helper: helps.clone(), ..s("helper", SessionStatus::Idle) },
                Session { helper: helps.clone(), origin: Some(SessionOrigin { key: "claude:claude:helper".into(), how: OriginHow::Fork }), ..s("fork", SessionStatus::Idle) },
            ]
        };
        let of = |id: &str| {
            let mut keys: Vec<String> = told(sessions(), id, true).came.into_iter().map(|l| l.row.key.rsplit(':').next().unwrap().to_string()).collect();
            keys.sort();
            keys
        };
        assert_eq!(of("helper"), ["fork"]);
        assert_eq!(of("a"), ["fork", "helper"]);
    }

    #[test]
    fn helpers_at_work_hold_still_in_the_order_their_turns_began() {
        let helper = |id: &str, began: i64, active: i64| Session { helper: Some(Helper { parent: Some("claude:claude:a".into()), ..Default::default() }), status_since: Some(began), last_activity: active, ..s(id, SessionStatus::Working) };
        let now = crate::now_ms();
        let came = told(vec![s("a", SessionStatus::Idle), helper("first", now - 9_000, now), helper("second", now - 5_000, now - 4_000)], "a", true).came;
        assert_eq!(came.iter().map(|l| l.row.key.rsplit(':').next().unwrap()).collect::<Vec<_>>(), ["second", "first"]);
    }

    #[test]
    fn a_session_that_visited_another_worktree_has_its_own_folder() {
        let mut visited = Lane::new("/Users/me/projects/kestrel", "Kestrel", "kestrel");
        visited.sessions = vec![Session { visitor: Some("Read a file here".into()), ..s("a", SessionStatus::Idle) }];
        let mut own = Lane::new("/Users/me/projects/atlas", "Atlas", "atlas");
        own.sessions = vec![s("a", SessionStatus::Idle)];
        let replica = Replica { lanes: vec![visited, own], ..Replica::default() };
        let (feeds, kept) = ([(mac(true), &replica)], archive::Archive::default());
        let row = session_rows_with(&feeds, true, &kept).remove(0);
        let folder = details(&feeds, &kept, &row, &[]).facts.into_iter().find(|f| f.name == "Folder").map(|f| f.value);
        assert_eq!(folder.as_deref(), Some("~/projects/atlas"));
    }

    #[test]
    fn it_lists_the_pages_this_phone_can_open() {
        let page = |url: &str, title: &str| Artifact { url: url.into(), title: title.into(), note: None, at: 0 };
        let a = Session { artifacts: vec![page("https://example.com/plan", "Plan"), page("file:///tmp/x.html", "X"), page("https://example.com/b", " ")], ..s("a", SessionStatus::Idle) };
        let previewed = |url: &str| {
            let mut lane = Lane::new("/Users/me/projects/atlas", "Atlas", "atlas");
            lane.preview = Some(codealong_peer::lane::Preview { url: url.into(), set: true, port: None, server: None, chrome_profile: None, chrome_profile_set: false });
            told_in(lane, vec![a.clone()], "a", true).pages.into_iter().map(|p| p.title).collect::<Vec<_>>()
        };
        assert_eq!(previewed("https://atlas.example.com"), ["Plan", "https://example.com/b", "Preview"]);
        for there in ["http://localhost:3000", "https://atlas.app.test", "https://atlas.app.TEST:8443/x"] {
            assert_eq!(previewed(there), ["Plan", "https://example.com/b"], "{there}");
        }
    }

    #[test]
    fn its_facts_are_the_macs_details() {
        let a = Session { model: Some("claude-opus-5-5".into()), effort: Some("high".into()), started_at: Some(3), last_prompt_at: 4, resume_command: Some("claude --resume a".into()), ..s("a", SessionStatus::Idle) };
        let facts = told(vec![a], "a", true).facts;
        let said: Vec<(&str, &str, bool)> = facts.iter().map(|f| (f.name.as_str(), f.value.as_str(), f.code)).collect();
        assert_eq!(said, [
            ("Account", "claude · Opus 5.5 · high", false),
            ("Folder", "~/projects/atlas", true),
            ("ID", "a", true),
            ("Started", "{ago:3}", false),
            ("Last prompt", "{ago:4}", false),
            ("Resume", "claude --resume a", true),
        ]);
    }
}
