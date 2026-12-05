//! Messages a session's Mac gave back to its box. A session Codealong runs holds what you send it
//! while a turn runs, and when that turn is stopped or ends on an error it sends none of them on,
//! listing them as returned (`Session::returned_queued`) until its next turn begins, so each box
//! that shows the session puts them back where you can send them again (the Mac's drafts.ts
//! `returnQueued`). Each goes back once, by its id, though the feed lists it a while longer.
//!
//! The Mac isn't told they're back (`session-ack-returned`): it drops them only once a box has
//! saved them for good, and a box here lasts only while the app runs. So it lists them until a
//! box on a Mac that shows the session has them, and the ids put back here are saved, so one
//! already sent again isn't put back a second time after the app opens anew.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::HeldMessage;

/// Ids put back that a session no longer lists, kept so one listed again late, from a feed
/// behind, doesn't go back twice (drafts.ts `RETURNED_CAP`).
const RETIRED: usize = 50;

/// How many sessions' are kept, those last listed or changed: never by age, since its Mac lists
/// them until a box there has them, however long that takes.
const SESSIONS: usize = 500;

/// What each session's box here has had put back, by the session's key here, and where that's
/// saved.
#[derive(Default)]
pub(crate) struct PutBack {
    seen: HashMap<String, Seen>,
    path: Option<PathBuf>,
}

pub(crate) type Shared = Arc<Mutex<PutBack>>;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
struct Seen {
    ids: Vec<String>,
    /// When `ids` last changed or the session last listed any, in seconds since 1970.
    at: i64,
}

impl PutBack {
    /// What was saved at `path`; none when it can't be read.
    pub(crate) fn load(path: PathBuf) -> PutBack {
        let seen: HashMap<String, Seen> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        PutBack { seen, path: Some(path) }
    }

    /// What of `listed` goes in the box of `key`'s session (`take`), and whether what's kept
    /// changed, to be saved. Those it still lists are kept a while longer, however long since
    /// they went back: its Mac lists them until a box there has them.
    pub(crate) fn take(&mut self, key: &str, listed: &[HeldMessage]) -> (Option<String>, bool) {
        let seen = self.seen.entry(key.to_string()).or_default();
        let before = seen.ids.clone();
        let words = take(&mut seen.ids, listed);
        let changed = seen.ids != before || !listed.is_empty();
        if changed {
            seen.at = now();
        }
        if seen.ids.is_empty() {
            self.seen.remove(key);
        }
        (words, changed)
    }

    /// Only the latest `SESSIONS` sessions' are kept, trimmed to that before each save, and any
    /// changed in the same second as the last of those: `at` counts whole seconds, and none of
    /// them is the one to drop.
    fn keep_latest(&mut self) {
        if self.seen.len() > SESSIONS {
            let mut ats: Vec<i64> = self.seen.values().map(|s| s.at).collect();
            ats.sort_unstable_by(|a, b| b.cmp(a));
            let oldest_kept = ats[SESSIONS - 1];
            self.seen.retain(|_, s| s.at >= oldest_kept);
        }
    }

    fn to_save(&self) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.path.clone()?;
        serde_json::to_vec(&self.seen).ok().map(|b| (path, b))
    }
}

/// What of `listed`, a session's returned messages as its Mac lists them now, goes in its box:
/// those not put back before (`seen`), their words in order, a blank line between, empty ones
/// left out. None when nothing's new. `seen` becomes what's listed now and the latest of what
/// was before.
pub(crate) fn take(seen: &mut Vec<String>, listed: &[HeldMessage]) -> Option<String> {
    if listed.is_empty() && seen.is_empty() {
        return None;
    }
    let fresh: Vec<&HeldMessage> = listed.iter().filter(|m| !seen.contains(&m.id)).collect();
    let mut retired: Vec<String> = seen.iter().filter(|id| !listed.iter().any(|m| &m.id == *id)).cloned().collect();
    retired.drain(..retired.len().saturating_sub(RETIRED));
    *seen = retired.into_iter().chain(listed.iter().map(|m| m.id.clone())).collect();
    let words: Vec<&str> = fresh.iter().map(|m| m.text.as_str()).filter(|t| !t.trim().is_empty()).collect();
    (!words.is_empty()).then(|| words.join("\n\n"))
}

/// Saves what's kept on a thread of its own, so the UI that put words back never waits on the
/// disk, one save at a time, so a later save is never written over by an earlier one. A save
/// that fails costs only words put back again after the app opens anew.
pub(crate) fn save_soon(put_back: &Shared) {
    let put_back = put_back.clone();
    std::thread::spawn(move || {
        static SAVING: Mutex<()> = Mutex::new(());
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let saving = {
            let mut put_back = put_back.lock().unwrap_or_else(|e| e.into_inner());
            put_back.keep_latest();
            put_back.to_save()
        };
        if let Some(s) = saving {
            save(s);
        }
    });
}

fn save((path, bytes): (PathBuf, Vec<u8>)) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(id: &str, text: &str) -> HeldMessage {
        HeldMessage { id: id.into(), at: 1, text: text.into(), words: Some(text.into()), from_agent: None }
    }

    #[test]
    fn each_goes_back_once_in_order() {
        let mut seen = Vec::new();
        // Two given back together go in as one, in their order.
        assert_eq!(take(&mut seen, &[held("q-1", "Fix the parser"), held("q-2", "Then the tests")]).as_deref(), Some("Fix the parser\n\nThen the tests"));
        // Listed again, nothing more goes in.
        assert_eq!(take(&mut seen, &[held("q-1", "Fix the parser"), held("q-2", "Then the tests")]), None);
        // One more given back goes in alone.
        assert_eq!(take(&mut seen, &[held("q-1", "Fix the parser"), held("q-2", "Then the tests"), held("q-3", "And the docs")]).as_deref(), Some("And the docs"));
        // A blank one goes nowhere, though it counts as put back.
        assert_eq!(take(&mut seen, &[held("q-4", "  ")]), None);
        assert!(seen.contains(&"q-4".to_string()));
    }

    #[test]
    fn one_listed_again_from_a_feed_behind_stays_put_back() {
        let mut seen = Vec::new();
        take(&mut seen, &[held("q-1", "Fix the parser")]);
        // The next turn began: the Mac lists none.
        assert_eq!(take(&mut seen, &[]), None);
        // A feed from before that lists it again doesn't put it back twice.
        assert_eq!(take(&mut seen, &[held("q-1", "Fix the parser")]), None);
    }

    #[test]
    fn only_the_latest_retired_are_kept() {
        let mut seen = Vec::new();
        for i in 0..(RETIRED + 10) {
            take(&mut seen, &[held(&format!("q-{i}"), "words")]);
        }
        take(&mut seen, &[]);
        assert_eq!(seen.len(), RETIRED);
        assert!(!seen.contains(&"q-0".to_string()) && seen.contains(&format!("q-{}", RETIRED + 9)));
    }

    /// One put back and sent again stays put back after the app opens anew, though no Mac's box
    /// has told its Mac it's back, so the Mac lists it still.
    #[test]
    fn what_went_back_stays_put_back_after_the_app_opens_anew() {
        let dir = std::env::temp_dir().join(format!("returned-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("returned.json");
        let _ = std::fs::remove_file(&path);
        let mut put_back = PutBack::load(path.clone());
        let listed = [held("q-1", "Fix the parser")];
        assert_eq!(put_back.take("@atlas:claude:claude:a", &listed), (Some("Fix the parser".into()), true));
        // Listed again: nothing goes in, though it's kept a while longer from now.
        assert_eq!(put_back.take("@atlas:claude:claude:a", &listed), (None, true));
        // Listed no more: it's kept as it was, retired, nothing to save.
        put_back.take("@atlas:claude:claude:c", &listed);
        assert_eq!(put_back.take("@atlas:claude:claude:c", &[]), (None, false));
        save(put_back.to_save().unwrap());
        let mut again = PutBack::load(path.clone());
        assert_eq!(again.take("@atlas:claude:claude:a", &listed).0, None);
        // Another session's are its own.
        assert_eq!(again.take("@atlas:claude:claude:b", &[held("q-1", "Other words")]).0.as_deref(), Some("Other words"));
        // However long ago, what was put back is kept: its Mac may list it still.
        again.seen.get_mut("@atlas:claude:claude:b").unwrap().at = 1;
        save(again.to_save().unwrap());
        let mut kept: Vec<String> = PutBack::load(path.clone()).seen.into_keys().collect();
        kept.sort();
        assert_eq!(kept, ["@atlas:claude:claude:a", "@atlas:claude:claude:b", "@atlas:claude:claude:c"]);
        // Only the latest sessions' are, past SESSIONS.
        let mut many = PutBack::default();
        for i in 0..=SESSIONS {
            many.seen.insert(format!("@atlas:claude:claude:{i}"), Seen { ids: vec!["q-1".into()], at: i as i64 + 10 });
        }
        many.keep_latest();
        assert_eq!(many.seen.len(), SESSIONS);
        assert!(!many.seen.contains_key("@atlas:claude:claude:0"));
        // Those changed in the same second as the last kept are kept with it.
        let mut tied = PutBack::default();
        for i in 0..=SESSIONS {
            tied.seen.insert(format!("@atlas:claude:claude:{i}"), Seen { ids: vec!["q-1".into()], at: 10 });
        }
        tied.keep_latest();
        assert_eq!(tied.seen.len(), SESSIONS + 1);
        let _ = std::fs::remove_file(&path);
    }
}
