//! Archived sessions read when something here wants them, from Macs that keep them off the feed.
//!
//! A Mac of a build that serves archived sessions on demand (the main repo's archived.rs), told
//! this phone can ask for them (`proto::ARCHIVED`, which the client's hello says), sends only its
//! live sessions, with how many it has archived in each worktree (`Replica::archived_counts`), and
//! answers `api::ARCHIVED_SESSIONS` for the rest: those a search's words find, or the ones a page,
//! a PR or a link names by key. What a Mac answers is kept here and listed with what the feeds
//! have (`session_rows_with`), as such a Mac's feed listed them before. A Mac of a build before
//! still sends them in its feed, and isn't asked.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use codealong_peer::api;
use codealong_peer::client::{Client, Device};
use codealong_peer::feed::{remote_key, split_remote, Replica};
use codealong_peer::model::{Lane, Session};
use serde::{Deserialize, Serialize};

use crate::Core;

/// How long what a Mac said of a key holds before it's asked again: found or not, an archived
/// session can be brought back, renamed or deleted there, and no feed says so.
const RECHECK: Duration = Duration::from_secs(60);
/// How soon a key is asked again when the ask itself failed.
const RETRY: Duration = Duration::from_secs(10);
/// How long a Mac has to answer (its own wait is four seconds).
const ASK_FOR: Duration = Duration::from_secs(8);
/// How many archived sessions a search lists from each Mac, as the Mac's quick panel asks
/// (useArchivedSessions.ts `useQuickArchived`).
const SEARCH_LISTS: usize = 100;
/// How many named ones are kept, the ones read longest ago going first.
const KEPT_MOST: usize = 400;
/// What a search ranks in where it names no project (archived.rs `ALL_PROJECTS`): the phone
/// narrows to a project itself, by its own names for them.
const ALL_PROJECTS: &str = "All projects";

/// What a Mac is asked for (the main repo's `archived::ArchivedQuery`, which `codealong-peer`
/// doesn't carry yet), with only what the phone asks.
#[derive(Serialize, Default, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Query {
    /// The words a search typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// The sessions on that Mac whose words its text search found (its own keys), and how well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said_keys: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said_scores: Option<HashMap<String, u8>>,
    /// The sessions wanted by key, its own: these and nothing else come back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank_project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<i64>,
    /// How many to send; 0 sends only how many match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// A Mac's answer (`archived::ArchivedPage`): one an entry of which this build can't read is
/// still read for the rest.
#[derive(Deserialize, Debug, Default)]
pub(crate) struct Page {
    #[serde(default)]
    items: Vec<serde_json::Value>,
    #[serde(default)]
    total: usize,
}

/// An archived session, with the worktree it's archived in, as its Mac has them (`ArchivedEntry`;
/// the worktree's sessions left out).
#[derive(Deserialize, Debug, Clone)]
pub(crate) struct Entry {
    pub lane: Lane,
    pub session: Session,
}

impl Page {
    fn entries(self) -> Vec<Entry> {
        self.items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
    }
}

/// A search, as it's asked of the Macs: its words, the sessions their text searches found, and
/// whether archived ones are listed or only counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub words: String,
    /// Keys as they are here (`@<short>:…`), each with how well its line matched, in key order.
    pub said: Vec<(String, u8)>,
    pub listed: bool,
}

impl Search {
    /// What `device` (its short id) is asked for this search.
    fn query(&self, short: &str, now: i64) -> Query {
        let prefix = format!("@{short}:");
        let said: Vec<(String, u8)> = self.said.iter().filter_map(|(k, score)| k.strip_prefix(&prefix).map(|own| (own.to_string(), *score))).collect();
        Query {
            query: Some(self.words.clone()),
            said_keys: (!said.is_empty()).then(|| said.iter().map(|(k, _)| k.clone()).collect()),
            said_scores: (!said.is_empty()).then(|| said.into_iter().collect()),
            rank_project: Some(ALL_PROJECTS.to_string()),
            now: Some(now),
            limit: Some(if self.listed { SEARCH_LISTS } else { 0 }),
            ..Query::default()
        }
    }
}

/// What's been read of the Macs' archived sessions, and what's being asked.
#[derive(Default)]
pub(crate) struct Archive {
    /// The ones asked for by key, by the Mac's device key, then the session's own key there,
    /// with when they were read.
    named: HashMap<String, HashMap<String, (Entry, Instant)>>,
    /// Keys asked for, as they are here, and when they're due to be asked again.
    asked: HashMap<String, Instant>,
    /// What the last search answered found on each Mac.
    found: HashMap<String, Vec<Entry>>,
    /// The search wanted now, and whether one is being asked.
    wanted: Option<Search>,
    asking: bool,
    /// The last search answered, with how many archived sessions match it on the Macs asked.
    answered: Option<(Search, u32)>,
}

/// Whether `replica`'s Mac keeps its archived sessions off its feed and has some to ask for.
fn has_archived(replica: &Replica) -> bool {
    replica.archived_on_demand && replica.archived_counts.values().any(|&n| n > 0)
}

/// Whether `replica`'s feed lists the session `own` (its key there), in any worktree.
fn lists(replica: &Replica, own: &str) -> bool {
    replica.lanes.iter().any(|l| l.sessions.iter().any(|s| s.key == own))
}

impl Archive {
    /// The archived sessions read from `device` (its key), the ones named first.
    pub(crate) fn of<'a>(&'a self, device: &str) -> impl Iterator<Item = &'a Entry> + 'a {
        let named = self.named.get(device).into_iter().flat_map(|m| m.values().map(|(e, _)| e));
        named.chain(self.found.get(device).into_iter().flatten())
    }

    /// Which of `keys` to ask which Mac for, by its short id and key: those of a Mac that serves
    /// archived sessions and is connected, that its feed doesn't list, and that weren't asked
    /// lately. They count as asked from now.
    pub(crate) fn asks_for(&mut self, feeds: &[(Device, &Replica)], keys: &[String], now: Instant) -> Vec<(String, String, Vec<String>)> {
        let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
        for key in keys {
            let Some((short, own)) = split_remote(key) else { continue };
            let Some((d, replica)) = feeds.iter().find(|(d, _)| d.short == short) else { continue };
            if !d.online || !has_archived(replica) || lists(replica, own) || self.asked.get(key).is_some_and(|&due| due > now) {
                continue;
            }
            self.asked.insert(key.clone(), now + RECHECK);
            match out.iter_mut().find(|(s, _, _)| s == short) {
                Some((_, _, own_keys)) => own_keys.push(own.to_string()),
                None => out.push((short.to_string(), d.key.clone(), vec![own.to_string()])),
            }
        }
        out
    }

    /// What `device` (its key and short id) answered for the keys `asked` (its own): the ones
    /// it sent are kept, and the rest it no longer has go; with no answer, they're asked again
    /// soon.
    pub(crate) fn take_named(&mut self, device: &str, short: &str, asked: &[String], answer: Option<Vec<Entry>>, now: Instant) {
        let Some(entries) = answer else {
            for own in asked {
                self.asked.insert(remote_key(short, own), now + RETRY);
            }
            return;
        };
        let kept = self.named.entry(device.to_string()).or_default();
        for own in asked {
            if !entries.iter().any(|e| &e.session.key == own) {
                kept.remove(own);
            }
        }
        for e in entries {
            kept.insert(e.session.key.clone(), (e, now));
        }
        self.trim();
    }

    /// Keeps the named ones to `KEPT_MOST`, letting go of those read longest ago.
    fn trim(&mut self) {
        let count: usize = self.named.values().map(HashMap::len).sum();
        if count <= KEPT_MOST {
            return;
        }
        let mut all: Vec<(Instant, String, String)> = self.named.iter().flat_map(|(d, m)| m.iter().map(move |(k, (_, at))| (*at, d.clone(), k.clone()))).collect();
        all.sort();
        for (_, d, k) in all.into_iter().take(count - KEPT_MOST) {
            if let Some(m) = self.named.get_mut(&d) {
                m.remove(&k);
            }
        }
    }

    /// Wants `search` asked, unless it's being asked or was answered: whether a thread is to
    /// start asking (none is yet).
    pub(crate) fn want(&mut self, search: Search) -> bool {
        if self.answered.as_ref().is_some_and(|(s, _)| *s == search) || self.wanted.as_ref() == Some(&search) {
            return false;
        }
        self.wanted = Some(search);
        !std::mem::replace(&mut self.asking, true)
    }

    /// The search to ask next, if it's another than the one just answered (`after`); none ends
    /// the asking.
    pub(crate) fn next(&mut self, after: Option<&Search>) -> Option<Search> {
        let next = self.wanted.clone().filter(|w| Some(w) != after);
        if next.is_none() {
            self.asking = false;
        }
        next
    }

    /// What the Macs answered for `search`: what each found, by its device key, and how many
    /// match on them all.
    pub(crate) fn take_found(&mut self, search: Search, found: HashMap<String, Vec<Entry>>, total: u32) {
        self.found = found;
        self.answered = Some((search, total));
    }

    /// How many archived sessions `search` finds on the Macs that serve them, once they've
    /// answered it.
    pub(crate) fn total(&self, search: &Search) -> Option<u32> {
        self.answered.as_ref().filter(|(s, _)| s == search).map(|(_, n)| *n)
    }
}

/// Asks `short`'s Mac for archived sessions.
fn ask(client: &Client, short: &str, query: &Query) -> Option<Page> {
    let params = serde_json::to_value(query).ok()?;
    let answer = client.ask(short, api::ARCHIVED_SESSIONS, params, ASK_FOR).ok()?;
    serde_json::from_value(answer).ok()
}

/// What Swift's change signal is: set, then the thread that tells Swift is woken.
pub(crate) type Nudge = Arc<(Mutex<bool>, Condvar)>;

pub(crate) fn nudge(n: &Nudge) {
    let (lock, cv) = &**n;
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
    cv.notify_one();
}

impl Core {
    pub(crate) fn kept_archive(&self) -> MutexGuard<'_, Archive> {
        self.archive.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Asks the Macs that keep archived sessions off their feeds for the ones `keys` names that
    /// their feeds don't list, each Mac on a thread of its own, and tells Swift once one answers,
    /// so what reads them reads them again.
    pub(crate) fn ask_archived(&self, keys: &[String]) {
        let asks = self.client.with_feeds(|feeds| self.kept_archive().asks_for(feeds, keys, Instant::now()));
        for (short, device, own) in asks {
            let (client, archive, nudged) = (self.client.clone(), self.archive.clone(), self.nudge.clone());
            std::thread::spawn(move || {
                let page = ask(&client, &short, &Query { keys: Some(own.clone()), ..Query::default() });
                archive.lock().unwrap_or_else(|e| e.into_inner()).take_named(&device, &short, &own, page.map(Page::entries), Instant::now());
                nudge(&nudged);
            });
        }
    }

    /// Asks the Macs that keep archived sessions off their feeds what `search` finds, on a thread
    /// of its own, unless it's asking already, in which case the latest search wanted is asked
    /// once that's answered. Swift is told after each answer.
    pub(crate) fn search_archived(&self, search: Search) {
        let serving = self.client.with_feeds(|feeds| feeds.iter().any(|(d, r)| d.online && has_archived(r)));
        if !serving || !self.kept_archive().want(search) {
            return;
        }
        let (client, archive, nudged) = (self.client.clone(), self.archive.clone(), self.nudge.clone());
        std::thread::spawn(move || {
            let mut last: Option<Search> = None;
            loop {
                let Some(search) = archive.lock().unwrap_or_else(|e| e.into_inner()).next(last.as_ref()) else { break };
                let macs: Vec<(String, String)> = client.with_feeds(|feeds| feeds.iter().filter(|(d, r)| d.online && has_archived(r)).map(|(d, _)| (d.short.clone(), d.key.clone())).collect());
                let now = crate::now_ms();
                let handles: Vec<_> = macs
                    .into_iter()
                    .map(|(short, device)| {
                        let (client, query) = (client.clone(), search.query(&short, now));
                        std::thread::spawn(move || ask(&client, &short, &query).map(|p| (device, p)))
                    })
                    .collect();
                let mut found = HashMap::new();
                let mut total = 0u32;
                for (device, page) in handles.into_iter().filter_map(|h| h.join().ok().flatten()) {
                    total += page.total as u32;
                    found.insert(device, page.entries());
                }
                // With no Mac answering, what's read stays as it was, counted as it is.
                if !found.is_empty() {
                    archive.lock().unwrap_or_else(|e| e.into_inner()).take_found(search.clone(), found, total);
                    nudge(&nudged);
                }
                last = Some(search);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model::{Harness, Status};
    use serde_json::json;

    fn mac(short: &str, online: bool) -> Device {
        Device { key: format!("{short}-key"), short: short.into(), name: "Mac".into(), online, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true }
    }

    fn serving(lanes: Vec<Lane>, archived: usize) -> Replica {
        Replica { lanes, archived_on_demand: true, archived_counts: [("/src/app".to_string(), archived)].into(), ..Replica::default() }
    }

    fn entry(id: &str) -> Entry {
        Entry { lane: Lane::new("/src/app", "App", "app"), session: Session { archived: true, status: Status::Idle, ..Session::new(Harness::Claude, "claude", id) } }
    }

    #[test]
    fn what_a_mac_is_asked_is_what_its_archived_query_reads() {
        let keys = Query { keys: Some(vec!["claude:claude:a".into()]), ..Query::default() };
        assert_eq!(serde_json::to_value(&keys).unwrap(), json!({ "keys": ["claude:claude:a"] }));
        // A search, as the Mac's quick panel asks one: its own keys of what its text search found.
        let search = Search { words: "fix webhook".into(), said: vec![("@m:claude:claude:a".into(), 6), ("@other:claude:claude:b".into(), 3)], listed: true };
        assert_eq!(
            serde_json::to_value(search.query("m", 5)).unwrap(),
            json!({ "query": "fix webhook", "saidKeys": ["claude:claude:a"], "saidScores": { "claude:claude:a": 6 }, "rankProject": "All projects", "now": 5, "limit": 100 })
        );
        // Counted only, with nothing its text search found there.
        let counted = Search { listed: false, ..search };
        assert_eq!(serde_json::to_value(counted.query("x", 5)).unwrap(), json!({ "query": "fix webhook", "rankProject": "All projects", "now": 5, "limit": 0 }));
    }

    #[test]
    fn a_macs_answer_is_read_for_what_this_build_can_read() {
        let mut good = serde_json::to_value(Lane::new("/src/app", "App", "app")).unwrap();
        good["sessions"] = json!([]);
        let session = serde_json::to_value(Session { archived: true, ..Session::new(Harness::Claude, "claude", "a") }).unwrap();
        let page: Page = serde_json::from_value(json!({ "items": [{ "lane": good, "session": session }, { "lane": 4, "session": null }], "total": 7, "nextCursor": "9:k" })).unwrap();
        assert_eq!(page.total, 7);
        let entries = page.entries();
        assert_eq!(entries.len(), 1, "the one it can't read is left out");
        assert_eq!(entries[0].session.key, "claude:claude:a");
    }

    #[test]
    fn only_what_a_serving_mac_doesnt_list_is_asked_for_and_not_again_for_a_while() {
        let mut lane = Lane::new("/src/app", "App", "app");
        lane.sessions = vec![Session::new(Harness::Claude, "claude", "live")];
        let new = serving(vec![lane.clone()], 3);
        let old = Replica { lanes: vec![lane.clone()], ..Replica::default() };
        let none_left = serving(vec![lane], 0);
        let feeds = [(mac("n", true), &new), (mac("o", true), &old), (mac("z", true), &none_left), (mac("f", false), &new)];
        let keys: Vec<String> = ["@n:claude:claude:live", "@n:claude:claude:a", "@n:claude:claude:b", "@o:claude:claude:c", "@z:claude:claude:d", "@f:claude:claude:e", "claude:claude:mine"].map(String::from).to_vec();
        let mut archive = Archive::default();
        let t = Instant::now();
        // Only the newer Mac with archived sessions, connected, for those its feed doesn't list.
        assert_eq!(archive.asks_for(&feeds, &keys, t), [("n".to_string(), "n-key".to_string(), vec!["claude:claude:a".to_string(), "claude:claude:b".into()])]);
        assert!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(30)).is_empty(), "asked lately");
        // A failed ask is tried again soon; one answered, after a minute.
        archive.take_named("n-key", "n", &["claude:claude:a".into()], None, t);
        archive.take_named("n-key", "n", &["claude:claude:b".into()], Some(vec![entry("b")]), t);
        assert_eq!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(11)), [("n".to_string(), "n-key".to_string(), vec!["claude:claude:a".to_string()])]);
        assert_eq!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(61)), [("n".to_string(), "n-key".to_string(), vec!["claude:claude:b".to_string()])]);
    }

    #[test]
    fn what_a_mac_answers_for_keys_is_kept_until_it_no_longer_has_them() {
        let mut archive = Archive::default();
        let t = Instant::now();
        archive.take_named("n-key", "n", &["claude:claude:a".into(), "claude:claude:b".into()], Some(vec![entry("a"), entry("b")]), t);
        let keys = |a: &Archive| {
            let mut k: Vec<String> = a.of("n-key").map(|e| e.session.key.clone()).collect();
            k.sort();
            k
        };
        assert_eq!(keys(&archive), ["claude:claude:a", "claude:claude:b"]);
        // Brought back or deleted there since: gone here once it's asked again.
        archive.take_named("n-key", "n", &["claude:claude:a".into()], Some(vec![]), t);
        assert_eq!(keys(&archive), ["claude:claude:b"]);
        // A search's finds come after, kept until the next search answers.
        archive.take_found(Search { words: "x".into(), said: vec![], listed: true }, [("n-key".to_string(), vec![entry("c")])].into(), 1);
        assert_eq!(archive.of("n-key").map(|e| e.session.key.as_str()).collect::<Vec<_>>(), ["claude:claude:b", "claude:claude:c"]);
        assert_eq!(archive.of("other").count(), 0);
    }

    #[test]
    fn the_latest_search_wanted_is_asked_once_the_one_being_asked_is_answered() {
        let s = |w: &str| Search { words: w.into(), said: vec![], listed: false };
        let mut archive = Archive::default();
        assert!(archive.want(s("f")), "the first starts the asking");
        assert_eq!(archive.next(None), Some(s("f")));
        // Typed on while it's asked: no second thread, and only the latest is asked after.
        assert!(!archive.want(s("fi")));
        assert!(!archive.want(s("fix")));
        archive.take_found(s("f"), HashMap::new(), 2);
        assert_eq!(archive.total(&s("f")), Some(2));
        assert_eq!(archive.next(Some(&s("f"))), Some(s("fix")));
        archive.take_found(s("fix"), HashMap::new(), 1);
        assert_eq!(archive.next(Some(&s("fix"))), None, "nothing new wanted: the asking ends");
        assert_eq!((archive.total(&s("fix")), archive.total(&s("f"))), (Some(1), None));
        assert!(!archive.want(s("fix")), "answered already");
        assert!(archive.want(s("fixe")), "a new one starts it again");
    }

    #[test]
    fn named_ones_are_kept_to_a_limit_the_oldest_going_first() {
        let mut archive = Archive::default();
        let t = Instant::now();
        for i in 0..KEPT_MOST + 2 {
            let id = i.to_string();
            archive.take_named("n-key", "n", &[format!("claude:claude:{id}")], Some(vec![entry(&id)]), t + Duration::from_millis(i as u64));
        }
        assert_eq!(archive.of("n-key").count(), KEPT_MOST);
        assert!(!archive.of("n-key").any(|e| e.session.key == "claude:claude:0" || e.session.key == "claude:claude:1"));
    }
}
