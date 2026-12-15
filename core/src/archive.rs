//! Archived sessions read when something here wants them, from Macs that keep them off the feed.
//!
//! A Mac of a build that serves archived sessions on demand (the main repo's archived.rs), told
//! this phone can ask for them (`proto::ARCHIVED`, which the client's hello says), sends only its
//! live sessions, with how many it has archived in each project (`Replica::archived_counts`), and
//! answers `api::ARCHIVED_SESSIONS` for the rest: those a search's words find, or the ones a page,
//! a PR or a link names by key. What a Mac answers is kept here and listed with what the feeds
//! have (`session_rows_with`), as such a Mac's feed listed them before; the ones named by key are
//! saved too, so they still show after the app starts again while their Mac is away, as the feed
//! it saved does. A Mac of a build before still sends them in its feed, and isn't asked.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use codealong_peer::api;
use codealong_peer::client::Client;
use codealong_peer::feed::{remote_key, split_remote, Replica};
use codealong_peer::model::{Lane, Session};
use serde::{Deserialize, Serialize};

use crate::{here_key, Core, Feeds};

/// How long what a Mac said of a key holds before it's asked again: found or not, an archived
/// session can be brought back, renamed or deleted there, and no feed says so.
const RECHECK: Duration = Duration::from_secs(60);
/// How soon what failed to be asked is asked again: a key, or a search some Mac didn't answer.
const RETRY: Duration = Duration::from_secs(10);
/// How long a Mac has to answer (its own wait is four seconds).
const ASK_FOR: Duration = Duration::from_secs(8);
/// How many archived sessions a search lists from each Mac, as the Mac's quick panel asks
/// (useArchivedSessions.ts `useQuickArchived`).
const SEARCH_LISTS: usize = 100;
/// How many named ones are kept, the ones read longest ago going first.
const KEPT_MOST: usize = 400;
/// How many searches' answers are kept: two windows on an iPad search for different words, and
/// a word typed and taken back finds the answer it had.
const ANSWERS_KEPT: usize = 4;
/// What a search ranks in (archived.rs `ALL_PROJECTS`): a project is narrowed to by its
/// worktrees, by the phone's own names for projects.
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
    /// The worktrees a search is narrowed to, by their ids there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lane_ids: Option<Vec<String>>,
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
    /// The entries this build can read, each with what its Mac sent, which is what's saved.
    fn read(self) -> Vec<(Entry, serde_json::Value)> {
        self.items.into_iter().filter_map(|v| serde_json::from_value(v.clone()).ok().map(|e| (e, v))).collect()
    }

    fn entries(self) -> Vec<Entry> {
        self.read().into_iter().map(|(e, _)| e).collect()
    }
}

/// A Mac a search is asked of: its short id and key, the worktrees a project narrows it to (none
/// for every project), and how many archived sessions it says it has, so a search is asked
/// again once that changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchMac {
    pub short: String,
    pub key: String,
    pub lanes: Option<Vec<String>>,
    pub archived: usize,
}

/// A search, as it's asked of the Macs: its words, the sessions their text searches found,
/// whether archived ones are listed or only counted, and the Macs it's asked of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub words: String,
    /// Keys as they are here (`@<short>:…`), each with how well its line matched, in key order.
    pub said: Vec<(String, u8)>,
    pub listed: bool,
    pub macs: Vec<SearchMac>,
}

impl Search {
    /// What `mac` is asked for this search.
    fn query(&self, mac: &SearchMac, now: i64) -> Query {
        let prefix = format!("@{}:", mac.short);
        let said: Vec<(String, u8)> = self.said.iter().filter_map(|(k, score)| k.strip_prefix(&prefix).map(|own| (own.to_string(), *score))).collect();
        Query {
            query: Some(self.words.clone()),
            said_keys: (!said.is_empty()).then(|| said.iter().map(|(k, _)| k.clone()).collect()),
            said_scores: (!said.is_empty()).then(|| said.into_iter().collect()),
            lane_ids: mac.lanes.clone(),
            rank_project: Some(ALL_PROJECTS.to_string()),
            now: Some(now),
            limit: Some(if self.listed { SEARCH_LISTS } else { 0 }),
            ..Query::default()
        }
    }
}

/// The Macs a search in `project` (empty for every one) is asked of: those connected that keep
/// their archived sessions off their feeds and have some, narrowed to the worktrees there that
/// show in that project here. One with none there isn't asked: it has nothing in it. An archived
/// session in a worktree its Mac no longer lists is found only searching every project.
pub(crate) fn search_macs(feeds: &Feeds, project: &str) -> Vec<SearchMac> {
    let projects = crate::Projects::of_feeds(feeds);
    feeds
        .iter()
        .filter(|(d, r)| d.online && has_archived(r))
        .filter_map(|(d, r)| {
            let lanes = (!project.is_empty()).then(|| r.lanes.iter().filter(|l| projects.lane(l).unwrap_or_else(|| l.project.clone()) == project).map(|l| l.id.clone()).collect::<Vec<_>>());
            if lanes.as_ref().is_some_and(Vec::is_empty) {
                return None;
            }
            Some(SearchMac { short: d.short.clone(), key: d.key.clone(), lanes, archived: r.archived_counts.values().sum() })
        })
        .collect()
}

/// What the Macs asked answered for a search: what each found, by its device key, and how many
/// match there.
struct Answer {
    search: Search,
    found: HashMap<String, Found>,
    /// When it was last asked, and whether every Mac asked answered then: else it's asked again
    /// after `RETRY`.
    at: Instant,
    whole: bool,
    /// A Mac it asked was unlinked since: it's asked again when it's wanted.
    stale: bool,
}

/// What one Mac found for a search, how many match there, and when it said so.
struct Found {
    entries: Vec<Entry>,
    total: u32,
    at: Instant,
}

impl Found {
    /// Leaves out the session `own`, which its Mac says it no longer has, and its count.
    fn drop_key(&mut self, own: &str) {
        let before = self.entries.len();
        self.entries.retain(|e| e.session.key != own);
        self.total = self.total.saturating_sub((before - self.entries.len()) as u32);
    }
}

/// How many archived sessions a search finds on the Macs that answered it (their device keys),
/// and which they listed, by their keys here: what the rows have of theirs is some of that, so
/// it isn't counted again, and a row they found matches though its words here don't.
pub(crate) struct Served {
    pub devices: HashSet<String>,
    pub total: u32,
    pub keys: HashSet<String>,
}

/// One asked for by key, as its Mac sent it (`raw`, what's saved), and when it was read.
struct Named {
    entry: Entry,
    raw: serde_json::Value,
    at: Instant,
}

/// What's saved of the named ones: as their Macs sent them, by the Mac's device key.
type Saved = HashMap<String, Vec<serde_json::Value>>;

/// What's been read of the Macs' archived sessions, and what's being asked.
#[derive(Default)]
pub(crate) struct Archive {
    /// The ones asked for by key, by the Mac's device key, then the session's own key there.
    named: HashMap<String, HashMap<String, Named>>,
    /// Keys asked for, by the Mac's device key and the session's own key there, and when
    /// they're due to be asked again.
    asked: HashMap<(String, String), Instant>,
    /// Keys being asked for now, as `asked` has them, and those whose last ask failed.
    asking: HashSet<(String, String)>,
    failed: HashSet<(String, String)>,
    /// Macs let go of since they were unlinked, whose answers still coming are dropped.
    gone: HashSet<String>,
    /// Sessions a Mac said lately it no longer has (its key, theirs), and when: a reply to a
    /// search asked before then doesn't bring them back.
    dropped: HashMap<(String, String), Instant>,
    /// The last searches answered, the latest last.
    answers: VecDeque<Answer>,
    /// The latest search wanted, the one being asked, and whether a thread asks.
    wanted: Option<Search>,
    current: Option<Search>,
    running: bool,
    /// Where the named ones are saved.
    path: Option<PathBuf>,
}

/// Whether `replica`'s Mac keeps its archived sessions off its feed and has some to ask for: what
/// was read of a Mac that no longer does (one gone back to an older build, which lists them, or
/// one with none left) isn't listed.
pub(crate) fn has_archived(replica: &Replica) -> bool {
    replica.archived_on_demand && replica.archived_counts.values().any(|&n| n > 0)
}

/// Whether `replica`'s feed lists the session `own` (its key there), in any worktree.
fn lists(replica: &Replica, own: &str) -> bool {
    replica.lanes.iter().any(|l| l.sessions.iter().any(|s| s.key == own))
}

impl Archive {
    /// What was saved at `path`, saved there from now on.
    pub(crate) fn load(path: PathBuf) -> Archive {
        let saved: Saved = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let at = Instant::now();
        let named = saved
            .into_iter()
            .map(|(device, items)| {
                let kept = items.into_iter().filter_map(|raw| serde_json::from_value::<Entry>(raw.clone()).ok().map(|entry| (entry.session.key.clone(), Named { entry, raw, at }))).collect();
                (device, kept)
            })
            .collect();
        Archive { named, path: Some(path), ..Archive::default() }
    }

    /// What to write to save the named ones, when there's somewhere to.
    fn to_save(&self) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.path.clone()?;
        let saved: HashMap<&str, Vec<&serde_json::Value>> = self.named.iter().map(|(d, m)| (d.as_str(), m.values().map(|n| &n.raw).collect())).collect();
        serde_json::to_vec(&saved).ok().map(|b| (path, b))
    }

    /// The archived sessions read from `device` (its key), each once, as read last: the ones
    /// named and what the latest searches found.
    pub(crate) fn of<'a>(&'a self, device: &str) -> Vec<&'a Entry> {
        self.of_for(device, true, None)
    }

    /// `of`, for `search`: once a Mac has answered it, what other searches found there is left
    /// out, so what it says it no longer finds goes; a Mac it didn't ask though it's `online`
    /// has no worktree where it looks, so only what was named shows of it. A Mac asked that
    /// didn't answer, or one away, shows what it said before. Each shows as read last, wherever
    /// that was.
    pub(crate) fn of_for<'a>(&'a self, device: &str, online: bool, search: Option<&Search>) -> Vec<&'a Entry> {
        let named = self.named.get(device);
        let mut newest: HashMap<&str, (&Entry, Instant)> = HashMap::new();
        let reads = named.into_iter().flat_map(|m| m.values().map(|n| (&n.entry, n.at)));
        let found = self.answers.iter().filter_map(|a| a.found.get(device)).flat_map(|f| f.entries.iter().map(move |e| (e, f.at)));
        for (e, at) in reads.chain(found) {
            let slot = newest.entry(e.session.key.as_str()).or_insert((e, at));
            if at > slot.1 {
                *slot = (e, at);
            }
        }
        let named_keys = named.into_iter().flat_map(|m| m.keys().map(String::as_str));
        let only: Option<HashSet<&str>> = match search {
            None => None,
            Some(s) => match self.answer(s).and_then(|a| a.found.get(device)) {
                Some(f) => Some(named_keys.chain(f.entries.iter().map(|e| e.session.key.as_str())).collect()),
                // Asked and yet to answer (or failed to), or away: what it said before stands.
                None if !online || s.macs.iter().any(|m| m.key == device) => None,
                None => Some(named_keys.collect()),
            },
        };
        let mut out: Vec<&Entry> = newest.into_iter().filter(|(k, _)| only.as_ref().is_none_or(|o| o.contains(k))).map(|(_, (e, _))| e).collect();
        out.sort_by(|a, b| a.session.key.cmp(&b.session.key));
        out
    }

    /// The last read of the session `own` on `device` (its key), named or found by a search.
    fn read(&self, device: &str, own: &str) -> Option<&Entry> {
        let named = self.named.get(device).and_then(|m| m.get(own)).map(|n| (&n.entry, n.at));
        let found = self.answers.iter().filter_map(|a| a.found.get(device)).flat_map(|f| f.entries.iter().filter(|e| e.session.key == own).map(move |e| (e, f.at)));
        named.into_iter().chain(found).max_by_key(|(_, at)| *at).map(|(e, _)| e)
    }

    /// Lets go of what was read of Macs no longer linked (`feeds` has the linked ones), so one
    /// linked again shows only what it says then, and of answers from them still coming. Whether
    /// what's saved changed.
    pub(crate) fn keep_macs(&mut self, feeds: &Feeds) -> bool {
        let linked = |d: &str| feeds.iter().any(|(f, _)| f.key == d);
        self.gone.retain(|d| !linked(d));
        let mut gone: Vec<String> = self.named.keys().filter(|d| !linked(d)).cloned().collect();
        gone.extend(self.answers.iter().flat_map(|a| a.search.macs.iter().map(|m| &m.key)).filter(|d| !linked(d)).cloned());
        if gone.is_empty() {
            return false;
        }
        let before = self.named.len();
        self.named.retain(|d, _| linked(d));
        self.asked.retain(|(d, _), _| linked(d));
        self.failed.retain(|(d, _)| linked(d));
        self.dropped.retain(|(d, _), _| linked(d));
        // A search that asked it is asked afresh, should it be linked again just as it was;
        // what the others said of it stays meanwhile.
        for a in &mut self.answers {
            if a.search.macs.iter().any(|m| !linked(&m.key)) {
                a.found.retain(|d, _| linked(d));
                a.stale = true;
            }
        }
        self.gone.extend(gone);
        self.named.len() != before
    }

    /// The session `own` on `device` (its key), as its feed lists it or as it was read.
    fn session<'a>(&'a self, device: &str, replica: &'a Replica, own: &str) -> Option<&'a Session> {
        replica.lanes.iter().flat_map(|l| l.sessions.iter()).find(|s| s.key == own).or_else(|| self.read(device, own).map(|e| &e.session))
    }

    /// The sessions what `keys` names show with (as they are here): the session each moved to,
    /// along any chain of moves, the one it helps and the one it was started from, which its
    /// page and row name, so they're asked for too.
    fn related(&self, feeds: &Feeds, keys: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for key in keys {
            let Some((short, own)) = split_remote(key) else { continue };
            let Some((d, replica)) = feeds.iter().find(|(d, r)| d.short == short && has_archived(r)) else { continue };
            let Some(s) = self.session(&d.key, replica, own) else { continue };
            let parent = s.helper.as_ref().filter(|h| h.pr.is_none()).and_then(|h| h.parent.clone());
            out.extend(parent.into_iter().chain(s.origin.as_ref().map(|o| o.key.clone())).map(|k| here_key(short, &k)));
            let mut seen = HashSet::from([s.key.as_str()]);
            let mut at = s;
            while let Some(to) = at.moved_to.as_deref().filter(|to| seen.insert(to)) {
                out.push(remote_key(short, to));
                let Some(next) = self.session(&d.key, replica, to) else { break };
                at = next;
            }
        }
        out
    }

    /// Which of `keys` to ask which Mac for, by its short id and key: those of a Mac that serves
    /// archived sessions and is connected, that its feed doesn't list, and that aren't being
    /// asked and weren't lately. They count as asked from now.
    fn asks_for(&mut self, feeds: &Feeds, keys: &[String], now: Instant) -> Vec<(String, String, Vec<String>)> {
        self.asked.retain(|_, due| *due > now);
        let asked = &self.asked;
        self.failed.retain(|id| asked.contains_key(id));
        let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
        for key in keys {
            let Some((short, own)) = split_remote(key) else { continue };
            let Some((d, replica)) = feeds.iter().find(|(d, _)| d.short == short) else { continue };
            let id = (d.key.clone(), own.to_string());
            if !d.online || !has_archived(replica) || lists(replica, own) || self.asked.contains_key(&id) || self.asking.contains(&id) {
                continue;
            }
            self.asked.insert(id.clone(), now + RECHECK);
            self.asking.insert(id);
            match out.iter_mut().find(|(s, _, _)| s == short) {
                Some((_, _, own_keys)) => own_keys.push(own.to_string()),
                None => out.push((short.to_string(), d.key.clone(), vec![own.to_string()])),
            }
        }
        out
    }

    /// Whether a Mac is being asked for any of `keys` (as they are here).
    pub(crate) fn asking_for(&self, feeds: &Feeds, keys: &[String]) -> bool {
        Self::any_of(&self.asking, feeds, keys)
    }

    /// Whether the last ask of a Mac for any of `keys` (as they are here) went unanswered
    /// lately (until it's due again), and that Mac, as it last said, could answer it: gone
    /// away since or not.
    pub(crate) fn failed_for(&self, feeds: &Feeds, keys: &[String]) -> bool {
        keys.iter().filter_map(|k| split_remote(k)).any(|(short, own)| {
            feeds.iter().any(|(d, r)| d.short == short && has_archived(r) && !lists(r, own) && self.failed.contains(&(d.key.clone(), own.to_string())))
        })
    }

    fn any_of(set: &HashSet<(String, String)>, feeds: &Feeds, keys: &[String]) -> bool {
        keys.iter().filter_map(|k| split_remote(k)).any(|(short, own)| feeds.iter().any(|(d, _)| d.short == short && set.contains(&(d.key.clone(), own.to_string()))))
    }

    /// What `device` (its key) answered for the keys `asked` (its own): the ones it sent are
    /// kept, and the rest it no longer has go, from what searches found there too; with no
    /// answer, they're asked again soon. Whether what's saved changed.
    pub(crate) fn take_named(&mut self, device: &str, asked: &[String], answer: Option<Vec<(Entry, serde_json::Value)>>, now: Instant) -> bool {
        for own in asked {
            self.asking.remove(&(device.to_string(), own.clone()));
        }
        if self.gone.contains(device) {
            return false;
        }
        let Some(entries) = answer else {
            for own in asked {
                self.asked.insert((device.to_string(), own.clone()), now + RETRY);
                self.failed.insert((device.to_string(), own.clone()));
            }
            return false;
        };
        let mut changed = false;
        let kept = self.named.entry(device.to_string()).or_default();
        for own in asked {
            self.asked.insert((device.to_string(), own.clone()), now + RECHECK);
            self.failed.remove(&(device.to_string(), own.clone()));
            if !entries.iter().any(|(e, _)| &e.session.key == own) {
                changed |= kept.remove(own).is_some();
                self.dropped.insert((device.to_string(), own.clone()), now);
                for a in &mut self.answers {
                    if let Some(f) = a.found.get_mut(device) {
                        f.drop_key(own);
                    }
                }
            }
        }
        for (entry, raw) in entries {
            let own = entry.session.key.clone();
            changed |= kept.get(&own).is_none_or(|n| n.raw != raw);
            kept.insert(own, Named { entry, raw, at: now });
        }
        self.trim(now) || changed
    }

    /// Keeps the named ones to `KEPT_MOST`, letting go of those read longest ago, which are
    /// asked for afresh when they're wanted again. Ones read within `RECHECK` stay, so what's
    /// on screen isn't let go and asked for again over and over. Whether it let any go.
    fn trim(&mut self, now: Instant) -> bool {
        let count: usize = self.named.values().map(HashMap::len).sum();
        if count <= KEPT_MOST {
            return false;
        }
        let mut all: Vec<(Instant, String, String)> = self.named.iter().flat_map(|(d, m)| m.iter().map(move |(k, n)| (n.at, d.clone(), k.clone()))).filter(|(at, _, _)| *at + RECHECK <= now).collect();
        if all.is_empty() {
            return false;
        }
        all.sort();
        for (_, d, k) in all.into_iter().take(count - KEPT_MOST) {
            if let Some(m) = self.named.get_mut(&d) {
                m.remove(&k);
            }
            self.asked.remove(&(d, k));
        }
        true
    }

    fn answer(&self, search: &Search) -> Option<&Answer> {
        self.answers.iter().find(|a| a.search == *search)
    }

    /// Wants `search` asked, unless it's being asked, or was answered within `RECHECK` (an
    /// archived session can be renamed or swapped for another, the counts the same), or within
    /// `RETRY` when some Mac didn't answer: whether a thread is to start asking (none is yet).
    pub(crate) fn want(&mut self, search: Search, now: Instant) -> bool {
        if self.current.as_ref() == Some(&search) {
            return false;
        }
        if self.answer(&search).is_some_and(|a| !a.stale && now < a.at + if a.whole { RECHECK } else { RETRY }) {
            return false;
        }
        self.wanted = Some(search);
        !std::mem::replace(&mut self.running, true)
    }

    /// The search to ask next, the latest wanted; none ends the asking.
    pub(crate) fn next(&mut self) -> Option<Search> {
        self.current = self.wanted.take();
        if self.current.is_none() {
            self.running = false;
        }
        self.current.clone()
    }

    /// What the Macs that answered `search` found, by their device keys, and how many match on
    /// each: with what they answered it before, for those that didn't this time. Whether every
    /// Mac asked has answered it.
    #[cfg(test)]
    pub(crate) fn take_found(&mut self, search: Search, found: HashMap<String, (Vec<Entry>, u32)>, now: Instant) -> bool {
        self.take_found_at(search, found.into_iter().map(|(d, (entries, total))| (d, (entries, total, now))).collect(), now)
    }

    /// `take_found`, with each Mac's reply timed when it came, as against `now`, when the last
    /// Mac asked answered.
    pub(crate) fn take_found_at(&mut self, search: Search, found: HashMap<String, (Vec<Entry>, u32, Instant)>, now: Instant) -> bool {
        let found: HashMap<String, (Vec<Entry>, u32, Instant)> = found.into_iter().filter(|(d, _)| !self.gone.contains(d)).collect();
        let whole = search.macs.iter().all(|m| found.contains_key(&m.key));
        let mut found: HashMap<String, Found> = found.into_iter().map(|(d, (entries, total, at))| (d, Found { entries, total, at })).collect();
        // A reply that left before its Mac said a session was gone doesn't bring it back.
        self.dropped.retain(|_, at| *at + RECHECK > now);
        for (d, f) in &mut found {
            let gone: Vec<String> = f.entries.iter().map(|e| e.session.key.clone()).filter(|k| self.dropped.get(&(d.clone(), k.clone())).is_some_and(|t| f.at < *t)).collect();
            for k in gone {
                f.drop_key(&k);
            }
        }
        if let Some(old) = self.answers.iter().position(|a| a.search == search).and_then(|i| self.answers.remove(i)) {
            for (device, f) in old.found {
                found.entry(device).or_insert(f);
            }
        }
        self.answers.push_back(Answer { search, found, at: now, whole, stale: false });
        while self.answers.len() > ANSWERS_KEPT {
            self.answers.pop_front();
        }
        whole
    }

    /// What `search` finds on the Macs that answered it, once some have.
    pub(crate) fn served(&self, search: &Search) -> Option<Served> {
        let a = self.answer(search)?;
        let keys = search.macs.iter().filter_map(|m| a.found.get(&m.key).map(|f| (m, f))).flat_map(|(m, f)| f.entries.iter().map(|e| remote_key(&m.short, &e.session.key))).collect();
        Some(Served { devices: a.found.keys().cloned().collect(), total: a.found.values().map(|f| f.total).sum(), keys })
    }
}

/// Asks `short`'s Mac for archived sessions.
fn ask(client: &Client, short: &str, query: &Query) -> Option<Page> {
    let params = serde_json::to_value(query).ok()?;
    let answer = client.ask(short, api::ARCHIVED_SESSIONS, params, ASK_FOR).ok()?;
    serde_json::from_value(answer).ok()
}

/// Saves what's kept on a thread of its own, so whoever calls it (the UI, holding the feeds)
/// never waits on the disk.
pub(crate) fn save_soon(archive: &Arc<Mutex<Archive>>) {
    let archive = archive.clone();
    std::thread::spawn(move || save_now(&archive));
}

/// Saves what's kept now, one save at a time, so a later save is never written over by an
/// earlier one.
fn save_now(archive: &Mutex<Archive>) {
    static SAVING: Mutex<()> = Mutex::new(());
    let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let saving = lock(archive).to_save();
    if let Some(s) = saving {
        save(s);
    }
}

/// A save that fails costs only a read from the Mac while it's there.
fn save((path, bytes): (PathBuf, Vec<u8>)) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// What Swift's change signal is: set, then the thread that tells Swift is woken.
pub(crate) type Nudge = Arc<(Mutex<bool>, Condvar)>;

pub(crate) fn nudge(n: &Nudge) {
    let (lock, cv) = &**n;
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
    cv.notify_one();
}

/// Tells Swift again once what failed is due to be asked again (`RETRY`), so it's asked then
/// though nothing else changes.
fn nudge_after_retry(n: &Nudge) {
    let n = n.clone();
    std::thread::spawn(move || {
        std::thread::sleep(RETRY + Duration::from_secs(1));
        nudge(&n);
    });
}

fn lock(archive: &Mutex<Archive>) -> MutexGuard<'_, Archive> {
    archive.lock().unwrap_or_else(|e| e.into_inner())
}

/// Asks the Macs that keep archived sessions off their feeds for the ones `keys` names (and the
/// ones they show with) that their feeds don't list, each Mac on a thread of its own, and tells
/// Swift once one answers, so what reads them reads them again.
pub(crate) fn ask_keys(client: &Client, archive: &Arc<Mutex<Archive>>, nudged: &Nudge, keys: &[String]) {
    if keys.is_empty() {
        return;
    }
    let (asks, unlinked) = client.with_feeds(|feeds| {
        let mut a = lock(archive);
        let unlinked = a.keep_macs(feeds);
        let mut keys = keys.to_vec();
        keys.extend(a.related(feeds, &keys));
        (a.asks_for(feeds, &keys, Instant::now()), unlinked)
    });
    if unlinked {
        save_soon(archive);
    }
    for (short, device, own) in asks {
        let (client, archive, nudged) = (client.clone(), archive.clone(), nudged.clone());
        std::thread::spawn(move || {
            let page = ask(&client, &short, &Query { keys: Some(own.clone()), ..Query::default() });
            let failed = page.is_none();
            let changed = lock(&archive).take_named(&device, &own, page.map(Page::read), Instant::now());
            if changed {
                save_now(&archive);
            }
            nudge(&nudged);
            if failed {
                nudge_after_retry(&nudged);
            }
        });
    }
}

impl Core {
    pub(crate) fn kept_archive(&self) -> MutexGuard<'_, Archive> {
        lock(&self.archive)
    }

    /// `ask_keys`, for this phone's Macs.
    pub(crate) fn ask_archived(&self, keys: &[String]) {
        ask_keys(&self.client, &self.archive, &self.nudge, keys);
    }

    /// Asks the Macs `search` names what it finds there, on a thread of its own, unless it's
    /// asking already, in which case the latest search wanted is asked once that's answered.
    /// Swift is told after each answer.
    pub(crate) fn search_archived(&self, search: Search) {
        if search.macs.is_empty() || !self.kept_archive().want(search, Instant::now()) {
            return;
        }
        let (client, archive, nudged) = (self.client.clone(), self.archive.clone(), self.nudge.clone());
        std::thread::spawn(move || {
            loop {
                // Taken on a line of its own, so the lock goes before the Macs are asked: in a
                // `while let` it would be held for the whole loop.
                let next = lock(&archive).next();
                let Some(search) = next else { break };
                let now = crate::now_ms();
                let handles: Vec<_> = search
                    .macs
                    .iter()
                    .map(|m| {
                        let (client, short, device, query) = (client.clone(), m.short.clone(), m.key.clone(), search.query(m, now));
                        std::thread::spawn(move || ask(&client, &short, &query).map(|p| (device, p, Instant::now())))
                    })
                    .collect();
                let found: HashMap<String, (Vec<Entry>, u32, Instant)> = handles
                    .into_iter()
                    .filter_map(|h| h.join().ok().flatten())
                    .map(|(device, page, at)| {
                        let total = page.total as u32;
                        (device, (page.entries(), total, at))
                    })
                    .collect();
                let whole = lock(&archive).take_found_at(search, found, Instant::now());
                nudge(&nudged);
                if !whole {
                    nudge_after_retry(&nudged);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::client::Device;
    use codealong_peer::model::{Harness, Status};
    use serde_json::json;

    fn mac(short: &str, online: bool) -> Device {
        Device { key: format!("{short}-key"), short: short.into(), name: "Mac".into(), online, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true }
    }

    fn serving(lanes: Vec<Lane>, archived: usize) -> Replica {
        Replica { lanes, archived_on_demand: true, archived_counts: [("App".to_string(), archived)].into(), ..Replica::default() }
    }

    fn entry(id: &str) -> Entry {
        Entry { lane: Lane::new("/src/app", "App", "app"), session: Session { archived: true, status: Status::Idle, ..Session::new(Harness::Claude, "claude", id) } }
    }

    fn sent(e: Entry) -> (Entry, serde_json::Value) {
        let raw = json!({ "key": e.session.key, "title": e.session.title });
        (e, raw)
    }

    fn search(words: &str, macs: &[&str]) -> Search {
        Search { words: words.into(), said: vec![], listed: false, macs: macs.iter().map(|s| SearchMac { short: s.to_string(), key: format!("{s}-key"), lanes: None, archived: 3 }).collect() }
    }

    #[test]
    fn what_a_mac_is_asked_is_what_its_archived_query_reads() {
        let keys = Query { keys: Some(vec!["claude:claude:a".into()]), ..Query::default() };
        assert_eq!(serde_json::to_value(&keys).unwrap(), json!({ "keys": ["claude:claude:a"] }));
        // A search, as the Mac's quick panel asks one: its own keys of what its text search found.
        let m = SearchMac { short: "m".into(), key: "m-key".into(), lanes: None, archived: 3 };
        let s = Search { words: "fix webhook".into(), said: vec![("@m:claude:claude:a".into(), 6), ("@other:claude:claude:b".into(), 3)], listed: true, macs: vec![m.clone()] };
        assert_eq!(
            serde_json::to_value(s.query(&m, 5)).unwrap(),
            json!({ "query": "fix webhook", "saidKeys": ["claude:claude:a"], "saidScores": { "claude:claude:a": 6 }, "rankProject": "All projects", "now": 5, "limit": 100 })
        );
        // Counted only, with nothing its text search found there, narrowed to a project's worktrees.
        let x = SearchMac { short: "x".into(), key: "x-key".into(), lanes: Some(vec!["lane-1".into()]), archived: 3 };
        let counted = Search { listed: false, ..s };
        assert_eq!(serde_json::to_value(counted.query(&x, 5)).unwrap(), json!({ "query": "fix webhook", "laneIds": ["lane-1"], "rankProject": "All projects", "now": 5, "limit": 0 }));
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
    fn a_search_is_asked_of_the_serving_macs_narrowed_to_a_projects_worktrees_there() {
        let mut app = Lane::new("/src/app", "App", "app");
        app.id = "app-lane".into();
        let mut site = Lane::new("/src/site", "Site", "site");
        site.id = "site-lane".into();
        let new = serving(vec![app.clone(), site], 3);
        let only_app = serving(vec![app.clone()], 2);
        let old = Replica { lanes: vec![app], ..Replica::default() };
        let feeds = [(mac("n", true), &new), (mac("a", true), &only_app), (mac("o", true), &old), (mac("f", false), &new)];
        let every = search_macs(&feeds, "");
        assert_eq!(every.iter().map(|m| (m.short.as_str(), m.lanes.clone(), m.archived)).collect::<Vec<_>>(), [("n", None, 3), ("a", None, 2)]);
        let site_only = search_macs(&feeds, "Site");
        assert_eq!(site_only.iter().map(|m| (m.short.as_str(), m.lanes.clone())).collect::<Vec<_>>(), [("n", Some(vec!["site-lane".to_string()]))], "the Mac with nothing in it isn't asked");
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
        assert!(archive.asking_for(&feeds, &["@n:claude:claude:a".into()]));
        assert!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(90)).is_empty(), "being asked");
        // A failed ask is tried again soon; one answered, after a minute.
        archive.take_named("n-key", &["claude:claude:a".into()], None, t);
        archive.take_named("n-key", &["claude:claude:b".into()], Some(vec![sent(entry("b"))]), t);
        assert!(!archive.asking_for(&feeds, &["@n:claude:claude:a".into(), "@n:claude:claude:b".into()]));
        assert!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(5)).is_empty(), "asked lately");
        assert_eq!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(11)), [("n".to_string(), "n-key".to_string(), vec!["claude:claude:a".to_string()])]);
        assert_eq!(archive.asks_for(&feeds, &keys, t + Duration::from_secs(61)), [("n".to_string(), "n-key".to_string(), vec!["claude:claude:b".to_string()])]);
        assert!(archive.asked.values().all(|due| *due > t + Duration::from_secs(61)), "what's no longer due is let go");
    }

    #[test]
    fn what_a_mac_answers_for_keys_is_kept_until_it_no_longer_has_them() {
        let mut archive = Archive::default();
        let t = Instant::now();
        assert!(archive.take_named("n-key", &["claude:claude:a".into(), "claude:claude:b".into()], Some(vec![sent(entry("a")), sent(entry("b"))]), t));
        assert!(!archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(entry("a"))]), t), "the same again changes nothing saved");
        let keys = |a: &Archive| {
            let mut k: Vec<String> = a.of("n-key").iter().map(|e| e.session.key.clone()).collect();
            k.sort();
            k
        };
        assert_eq!(keys(&archive), ["claude:claude:a", "claude:claude:b"]);
        // A search's finds come after, each once.
        archive.take_found(search("x", &["n"]), [("n-key".to_string(), (vec![entry("c"), entry("a")], 2))].into(), t);
        assert_eq!(keys(&archive), ["claude:claude:a", "claude:claude:b", "claude:claude:c"]);
        assert_eq!(archive.of("n-key").len(), 3);
        // Brought back or deleted there since: gone here once it's asked again, found or named.
        assert!(archive.take_named("n-key", &["claude:claude:a".into(), "claude:claude:c".into()], Some(vec![]), t));
        assert_eq!(keys(&archive), ["claude:claude:b"]);
        assert!(archive.of("other").is_empty());
    }

    #[test]
    fn the_named_ones_are_saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("archive-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("archived-sessions.json");
        let _ = std::fs::remove_file(&path);
        let mut archive = Archive::load(path.clone());
        let session = serde_json::to_value(Session { archived: true, ..Session::new(Harness::Claude, "claude", "a") }).unwrap();
        let raw = json!({ "lane": serde_json::to_value(Lane::new("/src/app", "App", "app")).unwrap(), "session": session });
        let e: Entry = serde_json::from_value(raw.clone()).unwrap();
        assert!(archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![(e, raw)]), Instant::now()));
        save(archive.to_save().unwrap());
        let back = Archive::load(path.clone());
        assert_eq!(back.of("n-key").iter().map(|e| e.session.key.as_str()).collect::<Vec<_>>(), ["claude:claude:a"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_latest_search_wanted_is_asked_once_the_one_being_asked_is_answered() {
        let s = |w: &str| search(w, &["n"]);
        let mut archive = Archive::default();
        let t = Instant::now();
        assert!(archive.want(s("f"), t), "the first starts the asking");
        assert_eq!(archive.next(), Some(s("f")));
        // Typed on while it's asked: no second thread, and only the latest is asked after.
        assert!(!archive.want(s("fi"), t));
        assert!(!archive.want(s("fix"), t));
        assert!(!archive.want(s("f"), t), "being asked");
        assert!(!archive.want(s("fix"), t));
        archive.take_found(s("f"), [("n-key".to_string(), (vec![], 2))].into(), t);
        assert_eq!(archive.served(&s("f")).map(|x| x.total), Some(2));
        assert_eq!(archive.next(), Some(s("fix")));
        archive.take_found(s("fix"), [("n-key".to_string(), (vec![entry("a")], 1))].into(), t);
        assert_eq!(archive.next(), None, "nothing new wanted: the asking ends");
        let served = archive.served(&s("fix")).unwrap();
        assert_eq!((served.total, served.devices, served.keys), (1, HashSet::from(["n-key".to_string()]), HashSet::from(["@n:claude:claude:a".to_string()])));
        // Two windows searching apart: each one's answer is kept, so neither asks again.
        assert!(!archive.want(s("fix"), t), "answered already");
        assert!(!archive.want(s("f"), t), "answered before, and kept");
        assert!(archive.want(s("fixe"), t), "a new one starts it again");
        // Another window's search, answered, read again before the thread takes this one: this
        // one's still asked.
        assert!(!archive.want(s("fix"), t));
        assert_eq!(archive.next(), Some(s("fixe")));
        assert_eq!(archive.next(), None);
        // A Mac whose archive changed is asked again, and anything after a while.
        let changed = Search { macs: vec![SearchMac { archived: 4, ..s("fix").macs[0].clone() }], ..s("fix") };
        assert!(archive.want(changed, t));
        assert_eq!(archive.next().map(|x| x.words), Some("fix".to_string()));
        assert_eq!(archive.next(), None);
        assert!(archive.want(s("f"), t + RECHECK));
    }

    #[test]
    fn what_was_read_last_of_a_session_is_what_shows_and_an_answered_search_reads_only_its_own() {
        let mut archive = Archive::default();
        let t = Instant::now();
        let titled = |id: &str, title: &str| Entry { session: Session { title: title.into(), ..entry(id).session }, ..entry(id) };
        archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(titled("a", "Alpha"))]), t);
        archive.take_found(search("beta", &["n"]), [("n-key".to_string(), (vec![titled("a", "Beta")], 1))].into(), t + Duration::from_secs(5));
        assert_eq!(archive.of("n-key").iter().map(|e| e.session.title.as_str()).collect::<Vec<_>>(), ["Beta"], "renamed since it was named");
        archive.take_found(search("other", &["n"]), [("n-key".to_string(), (vec![titled("b", "Other")], 1))].into(), t + Duration::from_secs(6));
        let titles = |s: Option<&Search>| archive.of_for("n-key", true, s).iter().map(|e| e.session.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(None), ["Beta", "Other"]);
        assert_eq!(titles(Some(&search("other", &["n"]))), ["Beta", "Other"], "the named one as read last, and what this search found");
        assert_eq!(titles(Some(&search("unasked", &["n"]))), ["Beta", "Other"], "before it's answered, what was read");
        // A Mac that didn't answer this search keeps what other searches found there.
        archive.take_found(search("c", &["n", "m"]), [("n-key".to_string(), (vec![], 0))].into(), t + Duration::from_secs(7));
        archive.take_found(search("m", &["m"]), [("m-key".to_string(), (vec![titled("c", "Kept")], 1))].into(), t + Duration::from_secs(8));
        assert_eq!(archive.of_for("m-key", true, Some(&search("c", &["n", "m"]))).len(), 1);
        assert_eq!(archive.of_for("n-key", true, Some(&search("c", &["n", "m"]))).iter().map(|e| e.session.key.as_str()).collect::<Vec<_>>(), ["claude:claude:a"], "only the named one, on the Mac that answered");
        // A Mac a search didn't ask: online, it has no worktree where it looks; away, what it
        // said before stands.
        assert!(archive.of_for("m-key", true, Some(&search("c", &["n"]))).is_empty(), "answered yet or not");
        archive.take_found(search("c", &["n"]), [("n-key".to_string(), (vec![], 0))].into(), t + Duration::from_secs(9));
        assert!(archive.of_for("m-key", true, Some(&search("c", &["n"]))).is_empty());
        assert!(archive.of_for("m-key", true, Some(&search("c", &[]))).is_empty(), "no Mac to ask there");
        assert_eq!(archive.of_for("m-key", false, Some(&search("c", &["n"]))).len(), 1);
    }

    #[test]
    fn a_macs_reply_is_as_new_as_when_it_came_not_when_the_last_mac_answered() {
        let mut archive = Archive::default();
        let t = Instant::now();
        let titled = |id: &str, title: &str| Entry { session: Session { title: title.into(), ..entry(id).session }, ..entry(id) };
        archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(titled("a", "Renamed"))]), t + Duration::from_secs(5));
        let found = [("n-key".to_string(), (vec![titled("a", "Before")], 1, t + Duration::from_secs(1)))].into();
        archive.take_found_at(search("x", &["n", "m"]), found, t + Duration::from_secs(9));
        assert_eq!(archive.of("n-key")[0].session.title, "Renamed");
    }

    #[test]
    fn a_search_carried_on_from_an_old_answer_is_asked_again_when_no_mac_answers() {
        let s = search("fix", &["n"]);
        let mut archive = Archive::default();
        let t = Instant::now();
        assert!(archive.take_found(s.clone(), [("n-key".to_string(), (vec![entry("a")], 1))].into(), t));
        assert!(!archive.take_found(s.clone(), HashMap::new(), t + RECHECK), "this time none answered");
        assert!(archive.want(s.clone(), t + RECHECK + RETRY));
        assert_eq!(archive.served(&s).map(|x| x.total), Some(1), "what it said before is kept meanwhile");
    }

    #[test]
    fn what_was_read_of_a_mac_no_longer_linked_goes() {
        let mut archive = Archive::default();
        let t = Instant::now();
        archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(entry("a"))]), t);
        archive.take_named("m-key", &["claude:claude:b".into()], Some(vec![sent(entry("b"))]), t);
        let replica = serving(vec![], 3);
        let feeds = [(mac("m", true), &replica)];
        assert!(archive.keep_macs(&feeds));
        assert!(archive.of("n-key").is_empty());
        assert_eq!(archive.of("m-key").len(), 1);
        assert!(!archive.keep_macs(&feeds));
        // An answer still coming from it is dropped, until it's linked again.
        assert!(!archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(entry("a"))]), t));
        assert!(archive.of("n-key").is_empty());
        let both = [(mac("m", true), &replica), (mac("n", true), &replica)];
        archive.keep_macs(&both);
        assert!(archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(entry("a"))]), t));
    }

    #[test]
    fn a_search_that_asked_a_mac_unlinked_since_is_asked_again_once_its_back() {
        let replica = serving(vec![], 3);
        let mut archive = Archive::default();
        let t = Instant::now();
        let s = search("fix", &["n", "m"]);
        assert!(archive.take_found(s.clone(), [("n-key".to_string(), (vec![entry("a")], 1)), ("m-key".to_string(), (vec![entry("b")], 1))].into(), t));
        archive.keep_macs(&[(mac("m", false), &replica)]);
        assert_eq!(archive.of("m-key").len(), 1, "what the Mac still linked said stays");
        assert_eq!(archive.served(&s).map(|x| x.total), Some(1));
        archive.keep_macs(&[(mac("m", true), &replica), (mac("n", true), &replica)]);
        assert!(archive.want(s, t + Duration::from_secs(15)));
    }

    #[test]
    fn a_session_its_mac_says_is_gone_stays_gone_from_replies_sent_before() {
        let mut archive = Archive::default();
        let t = Instant::now();
        let s = search("fix", &["n"]);
        archive.take_found(s.clone(), [("n-key".to_string(), (vec![entry("a")], 1))].into(), t);
        archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![]), t + Duration::from_secs(2));
        assert_eq!(archive.served(&s).map(|x| (x.total, x.keys.len())), Some((0, 0)), "counted out too");
        let early = [("n-key".to_string(), (vec![entry("a")], 1, t + Duration::from_secs(1)))].into();
        archive.take_found_at(search("fi", &["n"]), early, t + Duration::from_secs(3));
        assert!(archive.of("n-key").is_empty(), "sent before it said so");
        let later = [("n-key".to_string(), (vec![entry("a")], 1, t + Duration::from_secs(4)))].into();
        archive.take_found_at(search("f", &["n"]), later, t + Duration::from_secs(4));
        assert_eq!(archive.of("n-key").len(), 1, "found again since");
    }

    #[test]
    fn an_ask_that_failed_is_told_from_one_answered() {
        let replica = serving(vec![], 3);
        let feeds = [(mac("n", true), &replica)];
        let mut archive = Archive::default();
        let t = Instant::now();
        let keys = ["@n:claude:claude:a".to_string()];
        archive.asks_for(&feeds, &keys, t);
        archive.take_named("n-key", &["claude:claude:a".into()], None, t);
        assert!(archive.failed_for(&feeds, &keys) && !archive.asking_for(&feeds, &keys));
        let none = serving(vec![], 0);
        assert!(!archive.failed_for(&[(mac("n", true), &none)], &keys), "it has none to answer with now");
        assert!(archive.failed_for(&[(mac("n", false), &replica)], &keys), "gone away since");
        archive.asks_for(&feeds, &keys, t + RETRY);
        archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![]), t + RETRY);
        assert!(!archive.failed_for(&feeds, &keys), "answered: it has none");
        // One that failed is forgotten once it's due again.
        archive.take_named("n-key", &["claude:claude:a".into()], None, t + RETRY);
        archive.asks_for(&[(mac("n", false), &replica)], &keys, t + RETRY * 2);
        assert!(!archive.failed_for(&feeds, &keys));
    }

    #[test]
    fn a_search_some_mac_didnt_answer_is_asked_again_soon_keeping_what_others_said() {
        let s = search("fix", &["n", "m"]);
        let mut archive = Archive::default();
        let t = Instant::now();
        assert!(archive.want(s.clone(), t));
        assert_eq!(archive.next(), Some(s.clone()));
        archive.take_found(s.clone(), [("n-key".to_string(), (vec![entry("a")], 2))].into(), t);
        assert_eq!(archive.next(), None);
        assert_eq!(archive.served(&s).map(|x| (x.devices.len(), x.total)), Some((1, 2)), "counted as far as it was answered");
        assert!(!archive.want(s.clone(), t + Duration::from_secs(5)), "not again at once");
        assert!(archive.want(s.clone(), t + Duration::from_secs(11)));
        assert_eq!(archive.next(), Some(s.clone()));
        archive.take_found(s.clone(), [("m-key".to_string(), (vec![], 1))].into(), t + Duration::from_secs(11));
        assert_eq!(archive.next(), None);
        assert_eq!(archive.served(&s).map(|x| (x.devices.len(), x.total, x.keys.len())), Some((2, 3, 1)), "the first Mac's answer is kept");
        // Neither ask was answered by both: what one said before doesn't make this one whole.
        assert!(archive.want(s.clone(), t + Duration::from_secs(22)));
        assert_eq!(archive.next(), Some(s.clone()));
        archive.take_found(s.clone(), [("n-key".to_string(), (vec![entry("a")], 2)), ("m-key".to_string(), (vec![], 1))].into(), t + Duration::from_secs(22));
        assert_eq!(archive.next(), None);
        assert!(!archive.want(s, t + Duration::from_secs(60)), "answered by every Mac");
        // None answering is asked again soon too.
        let lone = search("lone", &["n"]);
        assert!(archive.want(lone.clone(), t));
        assert_eq!(archive.next(), Some(lone.clone()));
        archive.take_found(lone.clone(), HashMap::new(), t);
        assert_eq!(archive.next(), None);
        assert!(!archive.want(lone.clone(), t + Duration::from_secs(5)));
        assert!(archive.want(lone, t + Duration::from_secs(11)));
    }

    #[test]
    fn named_ones_are_kept_to_a_limit_the_oldest_going_first_and_asked_afresh() {
        let mut archive = Archive::default();
        let t = Instant::now();
        // Read together, as a page with more than the limit reads them: all stay for now.
        for i in 0..KEPT_MOST + 2 {
            let id = i.to_string();
            archive.take_named("n-key", &[format!("claude:claude:{id}")], Some(vec![sent(entry(&id))]), t + Duration::from_millis(i as u64));
        }
        assert_eq!(archive.of("n-key").len(), KEPT_MOST + 2);
        // Once they're old, one more read lets the oldest go.
        let later = t + RECHECK + Duration::from_secs(1);
        archive.take_named("n-key", &["claude:claude:new".into()], Some(vec![sent(entry("new"))]), later);
        assert_eq!(archive.of("n-key").len(), KEPT_MOST);
        assert!(!archive.of("n-key").iter().any(|e| ["claude:claude:0", "claude:claude:1", "claude:claude:2"].contains(&e.session.key.as_str())));
        assert!(!archive.asked.contains_key(&("n-key".to_string(), "claude:claude:0".to_string())), "one let go can be asked for at once");
    }

    #[test]
    fn what_a_session_moved_to_helps_or_came_from_is_asked_for_too() {
        let mut lane = Lane::new("/src/app", "App", "app");
        lane.sessions = vec![Session::new(Harness::Claude, "claude", "c")];
        let replica = serving(vec![lane], 3);
        let feeds = [(mac("n", true), &replica)];
        let mut archive = Archive::default();
        let t = Instant::now();
        let a = Session { moved_to: Some("claude:claude:b".into()), origin: Some(codealong_peer::model::SessionOrigin { key: "claude:claude:o".into(), how: codealong_peer::model::OriginHow::Started }), ..entry("a").session };
        archive.take_named("n-key", &["claude:claude:a".into()], Some(vec![sent(Entry { session: a, ..entry("a") })]), t);
        assert_eq!(archive.related(&feeds, &["@n:claude:claude:a".into()]), ["@n:claude:claude:o", "@n:claude:claude:b"]);
        // Once the one it moved to is read, where that went is asked for too: the end of the
        // chain is the feed's.
        let b = Session { moved_to: Some("claude:claude:c".into()), ..entry("b").session };
        archive.take_named("n-key", &["claude:claude:b".into()], Some(vec![sent(Entry { session: b, ..entry("b") })]), t);
        assert_eq!(archive.related(&feeds, &["@n:claude:claude:a".into()]), ["@n:claude:claude:o", "@n:claude:claude:b", "@n:claude:claude:c"]);
    }
}
