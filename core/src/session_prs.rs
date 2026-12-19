//! The PRs a session is on, as its Mac links them: its page's, and its row's.

use crate::quick::pr_key;
use codealong_peer::model::Lane;
use codealong_peer::pr::PrCard;
use std::collections::HashMap;

/// A PR a session is on, for its row's badge and the way to it from its page and menus.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SessionPr {
    /// Its key as the session's Mac names it, by which the PR listed is found (`PrRow::known_as`).
    pub key: String,
    pub number: u64,
    pub title: String,
    /// Where it opens when no PR listed has it.
    pub url: String,
}

impl SessionPr {
    fn of(p: &PrCard) -> SessionPr {
        SessionPr { key: pr_key(&p.url, &p.key), number: p.number, title: p.title.clone(), url: p.url.clone() }
    }

    /// The worktree `lane`'s, keyed as the PRs listed key one (quick.rs `all_prs`), so its page is
    /// found; none for a worktree with no PR.
    fn of_lane(lane: &Lane) -> Option<SessionPr> {
        let p = lane.pr.as_ref()?;
        let theirs = format!("{}#{}", lane.repo_slug.as_deref().unwrap_or(&lane.repo), p.number);
        Some(SessionPr { key: pr_key(&p.url, &theirs), number: p.number, title: p.title.clone(), url: p.url.clone() })
    }

    fn is(&self, other: &SessionPr) -> bool {
        self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// The PRs one Mac's PR list links to each of its sessions.
pub(crate) struct SessionPrs<'a> {
    cards: &'a [PrCard],
    /// By a session's key there, its PRs' places in `cards`: open ones first, and of each the
    /// latest activity first.
    by_session: HashMap<&'a str, Vec<usize>>,
}

impl<'a> SessionPrs<'a> {
    /// A PR is linked to the sessions that worked on it, and while it's open to the conversation
    /// or bot whose helper did (`PrCard::helper_parents`, Macs since 0.55), so one kept going for
    /// weeks doesn't pile up the merged ones.
    pub(crate) fn of(cards: &'a [PrCard]) -> SessionPrs<'a> {
        let mut by_session: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, p) in cards.iter().enumerate() {
            let parents = p.helper_parents.iter().filter(|_| p.state.is_open());
            for key in p.sessions.iter().chain(parents) {
                let on = by_session.entry(key).or_default();
                if !on.contains(&i) {
                    on.push(i);
                }
            }
        }
        for on in by_session.values_mut() {
            on.sort_by_key(|&i| (!cards[i].state.is_open(), std::cmp::Reverse(cards[i].updated_at)));
        }
        SessionPrs { cards, by_session }
    }

    fn linked(&self, session: &str) -> impl Iterator<Item = &'a PrCard> + '_ {
        let cards = self.cards;
        self.by_session.get(session).into_iter().flatten().map(move |&i| &cards[i])
    }

    /// The PRs a session's page lists (the Mac's lanes.ts `sessionPrs`): the ones its Mac links to
    /// it; with none, its worktree's, where it's on the worktree's branch (`its`). A worktree's PR
    /// its Mac doesn't list, one it hasn't read yet or merged over a day ago, comes beside the ones
    /// it links: nothing there says whose it is. The open ones come first.
    pub(crate) fn page(&self, session: &str, lane: &Lane, its: bool) -> Vec<SessionPr> {
        let mut out: Vec<(bool, SessionPr)> = self.linked(session).map(|p| (p.state.is_open(), SessionPr::of(p))).collect();
        if let (true, Some(own), Some(pr)) = (its, SessionPr::of_lane(lane), lane.pr.as_ref()) {
            let listed = || self.cards.iter().any(|p| SessionPr::of(p).is(&own));
            if out.is_empty() || (!out.iter().any(|(_, p)| p.is(&own)) && !listed()) {
                out.push((pr.state.is_open(), own));
            }
        }
        out.sort_by_key(|(open, _)| !open);
        out.into_iter().map(|(_, p)| p).collect()
    }

    /// The PRs a session's row shows (lanes.ts `rowPrsOf`): the open ones its Mac links to it, then
    /// its worktree's, whatever came of that and whoever is on its branch, as the row says where
    /// the session is.
    pub(crate) fn row(&self, session: &str, lane: &Lane) -> Vec<SessionPr> {
        let mut out: Vec<SessionPr> = self.linked(session).filter(|p| p.state.is_open()).map(SessionPr::of).collect();
        if let Some(own) = SessionPr::of_lane(lane).filter(|own| !out.iter().any(|p| p.is(own))) {
            out.push(own);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model::{Checks, Merge, Pr, PrState};

    fn card(number: u64, state: &str, updated_at: i64, sessions: &[&str], parents: &[&str]) -> PrCard {
        serde_json::from_value(serde_json::json!({
            "key": format!("Northwind/App#{number}"), "repo": "Northwind/App", "project": "Atlas", "number": number, "title": format!("T{number}"),
            "url": format!("https://github.com/Northwind/App/pull/{number}"), "state": state, "author": null, "head": "b",
            "updatedAt": updated_at, "sessions": sessions, "helperParents": parents,
        }))
        .unwrap()
    }

    fn lane(number: Option<u64>, state: PrState) -> Lane {
        let pr = number.map(|n| Pr { number: n, title: format!("T{n}"), url: format!("https://github.com/northwind/app/pull/{n}"), state, checks: Checks::default(), merge: Merge::Unknown, updated_at: 0, merged_at: None, closed_at: None, stale_approval: None });
        Lane { repo_slug: Some("northwind/app".into()), pr, ..Lane::new("/src/app", "Atlas", "app") }
    }

    fn numbers(prs: Vec<SessionPr>) -> Vec<u64> {
        prs.into_iter().map(|p| p.number).collect()
    }

    #[test]
    fn a_sessions_page_lists_the_prs_it_worked_on_the_open_ones_first() {
        let cards = [card(1, "merged", 90, &["s"], &[]), card(2, "open", 10, &["s", "t"], &[]), card(3, "draft", 20, &["s"], &[]), card(4, "open", 99, &["t"], &[])];
        let prs = SessionPrs::of(&cards);
        assert_eq!(numbers(prs.page("s", &lane(None, PrState::Open), true)), [3, 2, 1]);
        // The worktree's own, where it's one of them, is there once; another session's isn't its.
        assert_eq!(numbers(prs.page("s", &lane(Some(2), PrState::Open), true)), [3, 2, 1]);
        assert_eq!(numbers(prs.page("s", &lane(Some(4), PrState::Open), true)), [3, 2, 1]);
        // Not one its Mac doesn't list: that one is there with the rest, where it's on its branch.
        assert_eq!(numbers(prs.page("s", &lane(Some(7), PrState::Open), true)), [3, 2, 7, 1]);
        assert_eq!(numbers(prs.page("s", &lane(Some(7), PrState::Merged), true)), [3, 2, 1, 7]);
        assert_eq!(numbers(prs.page("s", &lane(Some(7), PrState::Open), false)), [3, 2, 1]);
    }

    #[test]
    fn a_session_its_mac_links_to_no_pr_has_its_worktrees_where_its_on_its_branch() {
        let cards = [card(4, "open", 99, &["t"], &[])];
        let prs = SessionPrs::of(&cards);
        let own = prs.page("s", &lane(Some(4), PrState::Open), true);
        // Found among the PRs listed whatever the case of either's repo.
        assert_eq!(own.iter().map(|p| (p.key.as_str(), p.title.as_str())).collect::<Vec<_>>(), [("northwind/app#4", "T4")]);
        assert!(prs.page("s", &lane(Some(4), PrState::Open), false).is_empty());
        assert!(prs.page("s", &lane(None, PrState::Open), true).is_empty());
    }

    #[test]
    fn a_helpers_pr_is_its_conversations_too_while_its_open() {
        let cards = [card(5, "open", 10, &["helper"], &["bot"]), card(6, "merged", 20, &["helper"], &["bot"])];
        let prs = SessionPrs::of(&cards);
        assert_eq!(numbers(prs.page("bot", &lane(None, PrState::Open), true)), [5]);
        assert_eq!(numbers(prs.row("bot", &lane(None, PrState::Open))), [5]);
        assert_eq!(numbers(prs.page("helper", &lane(None, PrState::Open), true)), [5, 6]);
    }

    #[test]
    fn a_row_shows_its_open_prs_then_its_worktrees() {
        let cards = [card(1, "merged", 90, &["s"], &[]), card(2, "open", 10, &["s"], &[]), card(3, "open", 20, &["s"], &[])];
        let prs = SessionPrs::of(&cards);
        assert_eq!(numbers(prs.row("s", &lane(None, PrState::Open))), [3, 2]);
        assert_eq!(numbers(prs.row("s", &lane(Some(2), PrState::Open))), [3, 2]);
        assert_eq!(numbers(prs.row("s", &lane(Some(1), PrState::Merged))), [3, 2, 1]);
        assert_eq!(numbers(prs.row("other", &lane(Some(9), PrState::Closed))), [9]);
    }
}
