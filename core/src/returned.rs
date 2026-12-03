//! Messages a session's Mac gave back to its box. A session Codealong runs holds what you send it
//! while a turn runs, and when that turn is stopped or ends on an error it sends none of them on,
//! listing them as returned (`Session::returned_queued`) until its next turn begins, so each box
//! that shows the session puts them back where you can send them again (the Mac's drafts.ts
//! `returnQueued`). Each goes back once, by its id, though the feed lists it a while longer.
//!
//! The Mac isn't told they're back (`session-ack-returned`): it drops them only once a box has
//! saved them for good, and a box here lasts only while the app runs. So a Mac's own box gets
//! them too, unless a turn has begun by then.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use codealong_peer::model::QueuedMessage;

/// Ids put back that a session no longer lists, kept so one listed again late, from a feed
/// behind, doesn't go back twice (drafts.ts `RETURNED_CAP`).
const RETIRED: usize = 50;

/// What each session's box here has had put back, by the session's key here.
pub(crate) type PutBack = Arc<Mutex<HashMap<String, Vec<String>>>>;

/// What of `listed`, a session's returned messages as its Mac lists them now, goes in its box:
/// those not put back before (`seen`), their words in order, a blank line between, empty ones
/// left out. None when nothing's new. `seen` becomes what's listed now and the latest of what
/// was before.
pub(crate) fn take(seen: &mut Vec<String>, listed: &[QueuedMessage]) -> Option<String> {
    if listed.is_empty() && seen.is_empty() {
        return None;
    }
    let fresh: Vec<&QueuedMessage> = listed.iter().filter(|m| !seen.contains(&m.id)).collect();
    let mut retired: Vec<String> = seen.iter().filter(|id| !listed.iter().any(|m| &m.id == *id)).cloned().collect();
    retired.drain(..retired.len().saturating_sub(RETIRED));
    *seen = retired.into_iter().chain(listed.iter().map(|m| m.id.clone())).collect();
    let words: Vec<&str> = fresh.iter().map(|m| m.text.as_str()).filter(|t| !t.trim().is_empty()).collect();
    (!words.is_empty()).then(|| words.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(id: &str, text: &str) -> QueuedMessage {
        QueuedMessage { id: id.into(), at: 1, text: text.into() }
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
}
