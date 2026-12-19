//! The PRs a session is on, as its Mac links them: its page's, and its row's.

use crate::quick::pr_key;
use codealong_peer::bots::BotCard;
use codealong_peer::feed::Replica;
use codealong_peer::model::{Lane, Session};
use codealong_peer::pr::PrCard;
use std::collections::{HashMap, HashSet};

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

/// Whether each PR the Macs list is open, as the Mac that has read it latest says: one that's
/// behind, or not connected, still has a PR open that merged since. Found by its key and by its
/// Mac's own for it, in lower case, as quick.rs `all_prs` finds one: a Mac from before its repo was
/// renamed names it the old way.
pub(crate) struct OpenPrs {
    by_name: HashMap<String, usize>,
    latest: Vec<(i64, bool)>,
}

impl OpenPrs {
    pub(crate) fn of<'a>(macs: impl Iterator<Item = &'a Replica>) -> OpenPrs {
        let mut out = OpenPrs { by_name: HashMap::new(), latest: Vec::new() };
        for p in macs.flat_map(|r| &r.prs) {
            let now = (p.updated_at, p.state.is_open());
            let names = OpenPrs::names(p);
            let known: Vec<usize> = names.iter().filter_map(|name| out.by_name.get(name)).copied().collect();
            // One that has both the old name and the new says two read before it are one PR.
            let latest = known.iter().map(|&i| out.latest[i]).fold(now, later);
            let at = known.first().copied().unwrap_or(out.latest.len());
            if at == out.latest.len() {
                out.latest.push(latest);
            }
            out.latest[at] = latest;
            for place in out.by_name.values_mut().filter(|i| known.contains(i)) {
                *place = at;
            }
            for name in names {
                out.by_name.insert(name, at);
            }
        }
        out
    }

    fn names(p: &PrCard) -> [String; 2] {
        [pr_key(&p.url, &p.key).to_lowercase(), p.key.to_lowercase()]
    }

    fn place(&self, p: &PrCard) -> Option<usize> {
        OpenPrs::names(p).iter().find_map(|name| self.by_name.get(name)).copied()
    }

    /// Whether `p`, one Mac's card, is of a PR that's open now.
    pub(crate) fn has(&self, p: &PrCard) -> bool {
        self.place(p).map_or(p.state.is_open(), |i| self.latest[i].1)
    }
}

/// Of two words on a PR, when each was and whether it's open, the later; of two at once, the one
/// that it ended, which has more to it.
fn later(a: (i64, bool), b: (i64, bool)) -> (i64, bool) {
    if b.0 > a.0 || (b.0 == a.0 && !b.1) { b } else { a }
}

/// The PRs one Mac's PR list links to each of its sessions.
pub(crate) struct SessionPrs<'a> {
    cards: &'a [PrCard],
    /// Which of them are open, by their places.
    open: Vec<bool>,
    /// By a session's key there, its PRs' places in `cards`: open ones first, and of each the
    /// latest activity first.
    by_session: HashMap<&'a str, Vec<usize>>,
}

impl<'a> SessionPrs<'a> {
    /// A PR is linked to the sessions that worked on it, and while it's open to the conversation
    /// or bot whose helper did (`PrCard::helper_parents`, Macs since 0.55), so one kept going for
    /// weeks doesn't pile up the merged ones.
    pub(crate) fn of(cards: &'a [PrCard], open_now: &OpenPrs) -> SessionPrs<'a> {
        let open: Vec<bool> = cards.iter().map(|p| open_now.has(p)).collect();
        // A Mac can list one PR under both names of a renamed repo: the two have one URL.
        let keys: Vec<String> = cards.iter().map(|p| pr_key(&p.url, &p.key).to_lowercase()).collect();
        let mut by_session: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, p) in cards.iter().enumerate() {
            let parents = p.helper_parents.iter().filter(|_| open[i]);
            for key in p.sessions.iter().chain(parents) {
                let on = by_session.entry(key).or_default();
                if !on.iter().any(|&j| keys[j] == keys[i]) {
                    on.push(i);
                }
            }
        }
        for on in by_session.values_mut() {
            on.sort_by_key(|&i| (!open[i], std::cmp::Reverse(cards[i].updated_at)));
        }
        SessionPrs { cards, open, by_session }
    }

    /// The PRs linked to a session, each with whether it's open.
    fn linked(&self, session: &str) -> impl Iterator<Item = (bool, SessionPr)> + '_ {
        self.by_session.get(session).into_iter().flatten().map(|&i| (self.open[i], SessionPr::of(&self.cards[i])))
    }

    /// The PRs a session's page lists (the Mac's lanes.ts `sessionPrs`): the ones its Mac links to
    /// it; with none, its worktree's, where it's on the worktree's branch (`its`). A worktree's PR
    /// its Mac doesn't list, one it hasn't read yet or merged over a day ago, comes beside the ones
    /// it links: nothing there says whose it is. The open ones come first.
    pub(crate) fn page(&self, session: &str, lane: &Lane, its: bool) -> Vec<SessionPr> {
        let mut out: Vec<(bool, SessionPr)> = self.linked(session).collect();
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
        let mut out: Vec<SessionPr> = self.linked(session).filter(|(open, _)| *open).map(|(_, p)| p).collect();
        if let Some(own) = SessionPr::of_lane(lane).filter(|own| !out.iter().any(|p| p.is(own))) {
            out.push(own);
        }
        out
    }

    /// The PRs a session's row shows under its worktree's heading (`rowPrsOf` with `inWorktree`):
    /// `row`'s without the worktree's, which the heading shows.
    pub(crate) fn row_in_worktree(&self, session: &str, lane: &Lane) -> Vec<SessionPr> {
        let own = SessionPr::of_lane(lane);
        self.row(session, lane).into_iter().filter(|p| !own.as_ref().is_some_and(|own| p.is(own))).collect()
    }

    /// The PRs of a bot with no session now (bots.ts `standInBotPrs`): the open ones its helpers
    /// work on, or theirs, latest activity first. Its Mac links a helper's PR to the conversation
    /// it reports to only while that's listed, so they're found by whose helper each is: the
    /// bot's, or one of the sessions it had. Codealong's own review of a PR isn't a helper's work
    /// on it. `sessions` are its Mac's, by their keys there.
    pub(crate) fn between_sessions(&self, bot: &BotCard, sessions: &HashMap<&str, &Session>) -> Vec<SessionPr> {
        let named = format!("bot:{}", bot.id);
        let its: HashSet<&str> = [named.as_str()].into_iter().chain(bot.past.iter().map(|p| p.key.as_str())).chain(bot.kept.as_deref()).filter(|k| !k.is_empty()).collect();
        let works_for_it = |key: &str| {
            let mut seen = HashSet::new();
            let mut at = key;
            while seen.insert(at) {
                let Some(parent) = sessions.get(at).and_then(|s| s.helper.as_ref()).filter(|h| h.pr.is_none()).and_then(|h| h.parent.as_deref()) else { return false };
                if its.contains(parent) || sessions.get(parent).and_then(|s| s.bot.as_ref()).is_some_and(|b| b.id == bot.id) {
                    return true;
                }
                at = parent;
            }
            false
        };
        let mut on: Vec<usize> = (0..self.cards.len()).filter(|&i| self.open[i] && self.cards[i].sessions.iter().any(|k| works_for_it(k))).collect();
        on.sort_by_key(|&i| std::cmp::Reverse(self.cards[i].updated_at));
        on.into_iter().map(|i| SessionPr::of(&self.cards[i])).collect()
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

    /// What the sessions on one Mac that lists `cards` are on, no other Mac listing any.
    fn alone(cards: &[PrCard]) -> SessionPrs<'_> {
        SessionPrs::of(cards, &OpenPrs::of([Replica { prs: cards.to_vec(), ..Replica::default() }].iter()))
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
        let prs = alone(&cards);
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
        let prs = alone(&cards);
        let own = prs.page("s", &lane(Some(4), PrState::Open), true);
        // Found among the PRs listed whatever the case of either's repo.
        assert_eq!(own.iter().map(|p| (p.key.as_str(), p.title.as_str())).collect::<Vec<_>>(), [("northwind/app#4", "T4")]);
        assert!(prs.page("s", &lane(Some(4), PrState::Open), false).is_empty());
        assert!(prs.page("s", &lane(None, PrState::Open), true).is_empty());
    }

    #[test]
    fn a_helpers_pr_is_its_conversations_too_while_its_open() {
        let cards = [card(5, "open", 10, &["helper"], &["bot"]), card(6, "merged", 20, &["helper"], &["bot"])];
        let prs = alone(&cards);
        assert_eq!(numbers(prs.page("bot", &lane(None, PrState::Open), true)), [5]);
        assert_eq!(numbers(prs.row("bot", &lane(None, PrState::Open))), [5]);
        assert_eq!(numbers(prs.page("helper", &lane(None, PrState::Open), true)), [5, 6]);
    }

    #[test]
    fn a_pr_another_mac_has_seen_merge_is_over_on_one_thats_behind() {
        let behind = [card(5, "open", 10, &["helper"], &["bot"]), card(6, "open", 5, &["helper"], &[])];
        let ahead = [card(5, "merged", 20, &[], &[])];
        let macs = [&behind[..], &ahead[..]].map(|prs| Replica { prs: prs.to_vec(), ..Replica::default() });
        let open = OpenPrs::of(macs.iter());
        let prs = SessionPrs::of(&behind, &open);
        assert!(prs.page("bot", &lane(None, PrState::Open), true).is_empty());
        assert_eq!(numbers(prs.page("helper", &lane(None, PrState::Open), true)), [6, 5]);
        assert_eq!(numbers(prs.row("helper", &lane(None, PrState::Open))), [6]);
        // So it is where that Mac has the repo by the name it has now.
        let renamed = PrCard { url: "https://github.com/northwind/web/pull/5".into(), ..ahead[0].clone() };
        let macs = [&behind[..], std::slice::from_ref(&renamed)].map(|prs| Replica { prs: prs.to_vec(), ..Replica::default() });
        assert!(SessionPrs::of(&behind, &OpenPrs::of(macs.iter())).row("bot", &lane(None, PrState::Open)).is_empty());
        // And where only a third, read last, has both names.
        let new = PrCard { key: "northwind/web#5".into(), ..renamed.clone() };
        let both = PrCard { updated_at: 5, ..renamed.clone() };
        for order in [[0, 1, 2], [1, 0, 2], [2, 1, 0], [0, 2, 1]] {
            let macs = [&behind[..], std::slice::from_ref(&new), std::slice::from_ref(&both)].map(|prs| Replica { prs: prs.to_vec(), ..Replica::default() });
            let open = OpenPrs::of(order.iter().map(|&i| &macs[i]));
            assert!(SessionPrs::of(&behind, &open).row("bot", &lane(None, PrState::Open)).is_empty(), "{order:?}");
        }
        // Reopened since, it's open whatever the one behind says.
        let again = [card(5, "open", 30, &["helper"], &["bot"])];
        let macs = [&again[..], &ahead[..]].map(|prs| Replica { prs: prs.to_vec(), ..Replica::default() });
        assert_eq!(numbers(SessionPrs::of(&again, &OpenPrs::of(macs.iter())).row("bot", &lane(None, PrState::Open))), [5]);
    }

    /// As the Mac's bots.test.ts has it of `standInBotPrs`.
    #[test]
    fn a_bot_between_sessions_has_its_helpers_open_prs() {
        use codealong_peer::model::{Harness, Helper};
        let helper = |id: &str, parent: &str, pr: Option<&str>| Session { helper: Some(Helper { parent: Some(parent.into()), pr: pr.map(Into::into), ..Default::default() }), ..Session::new(Harness::Claude, "c", id) };
        let all = [
            helper("h1", "bot:b-sec", None),
            helper("h2", "claude:c:h1", None),
            helper("h3", "claude:c:old-bot", None),
            helper("h4", "claude:c:kept-bot", None),
            helper("rev", "bot:b-sec", Some("northwind/app#9")),
            // Two that name each other work for nobody.
            helper("x", "claude:c:y", None),
            helper("y", "claude:c:x", None),
        ];
        let sessions: HashMap<&str, &Session> = all.iter().map(|s| (s.key.as_str(), s)).collect();
        let cards = [
            card(1, "open", 50, &["claude:c:h1"], &[]),
            card(2, "draft", 40, &["claude:c:h2"], &[]),
            card(3, "approved", 30, &["claude:c:h3"], &[]),
            card(4, "merged", 60, &["claude:c:h1"], &[]),
            card(5, "open", 20, &["claude:c:h4"], &[]),
            card(8, "open", 20, &["claude:c:x"], &[]),
            card(9, "open", 10, &["claude:c:rev"], &[]),
        ];
        let prs = alone(&cards);
        let bot = |id: &str, kept: Option<&str>, past: &[&str]| -> BotCard {
            let past: Vec<_> = past.iter().map(|k| serde_json::json!({ "key": k, "n": 1, "from": 0, "to": 100, "ended": "fresh" })).collect();
            serde_json::from_value(serde_json::json!({ "id": id, "slug": id, "name": id, "kept": kept, "past": past })).unwrap()
        };
        assert_eq!(numbers(prs.between_sessions(&bot("b-sec", None, &["claude:c:old-bot"]), &sessions)), [1, 2, 3]);
        assert_eq!(numbers(prs.between_sessions(&bot("b-kept", Some("claude:c:kept-bot"), &[]), &sessions)), [5]);
        assert!(prs.between_sessions(&bot("b-other", None, &[]), &sessions).is_empty());
    }

    #[test]
    fn a_row_shows_its_open_prs_then_its_worktrees() {
        let cards = [card(1, "merged", 90, &["s"], &[]), card(2, "open", 10, &["s"], &[]), card(3, "open", 20, &["s"], &[])];
        let prs = alone(&cards);
        assert_eq!(numbers(prs.row("s", &lane(None, PrState::Open))), [3, 2]);
        assert_eq!(numbers(prs.row("s", &lane(Some(2), PrState::Open))), [3, 2]);
        assert_eq!(numbers(prs.row("s", &lane(Some(1), PrState::Merged))), [3, 2, 1]);
        assert_eq!(numbers(prs.row("other", &lane(Some(9), PrState::Closed))), [9]);
        // Under its worktree's heading, which has the worktree's, only the others.
        assert_eq!(numbers(prs.row_in_worktree("s", &lane(Some(2), PrState::Open))), [3]);
        assert_eq!(numbers(prs.row_in_worktree("s", &lane(None, PrState::Open))), [3, 2]);
        assert!(prs.row_in_worktree("other", &lane(Some(9), PrState::Closed)).is_empty());
        // One its Mac lists under both names of its repo is one.
        let twice = [card(3, "open", 20, &["s"], &[]), PrCard { key: "Northwind/Old#3".into(), ..card(3, "open", 20, &["s"], &["s"]) }];
        let prs = alone(&twice);
        assert_eq!((numbers(prs.row_in_worktree("s", &lane(None, PrState::Open))), numbers(prs.page("s", &lane(None, PrState::Open), true))), (vec![3], vec![3]));
    }
}
