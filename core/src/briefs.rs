//! The prompt a session was started with, where you didn't write it (the main repo's
//! `src/briefs.ts`, since 0.61): Codealong's, for its review of a PR, or another session's agent's,
//! for its helper or a session it started. A harness records each as a prompt of yours, and it's
//! long, so drawn as your bubble it was a wall of words you never typed, ahead of what the session
//! did. It's a card instead (`Card::brief`), and isn't pinned over the top as a prompt of yours is.

use codealong_peer::api;
use codealong_peer::model::{OriginHow, Session};

use crate::{from_schedule, md, session_link, Card, CardIcon, Named};

/// Who wrote a session's first prompt, where it isn't you, by what its Mac says of the session.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum By {
    /// Codealong, for its review of a PR.
    Codealong,
    /// Another session's agent, by that session's key. By who started it, not whose helper it is
    /// now: one you started and then put under a bot is the bot's helper, with your own prompt.
    Session(String),
}

impl By {
    pub(crate) fn of(s: &Session) -> Option<By> {
        if s.helper.as_ref().is_some_and(|h| h.pr.is_some()) {
            return Some(By::Codealong);
        }
        s.origin.as_ref().filter(|o| o.how == OriginHow::Started).map(|o| By::Session(o.key.clone()))
    }
}

/// Whose a session's first prompt is, where it isn't one of yours to go back to: an orchestrator's
/// is its schedule's, whose run folds away where it found nothing (`fold_quiet_runs`), and a brief
/// is whoever wrote it's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Opened {
    pub orchestrator: bool,
    pub by: Option<By>,
}

impl Opened {
    /// The place of a page's prompt that opened the session and isn't yours, where the page is read
    /// from the session's start (`from_start`).
    pub(crate) fn place(&self, items: &[api::Item], from_start: bool) -> Option<usize> {
        if !from_start {
            return None;
        }
        if self.orchestrator && items.first().is_some_and(|i| i.kind == "you" && from_schedule(&i.text)) {
            return Some(0);
        }
        opening(items).filter(|&at| self.by.as_ref().is_some_and(|by| brief(by, &items[at]).is_some()))
    }
}

/// The first thing in a session's record, but for notes.
pub(crate) fn opening(items: &[api::Item]) -> Option<usize> {
    items.iter().position(|i| i.kind != "note")
}

/// What a brief asks, for its card.
#[derive(Clone, Debug, PartialEq)]
enum Brief<'a> {
    /// The PR to review, and the names of the files Codealong gave with it.
    Review { number: &'a str, title: &'a str, url: &'a str, files: Vec<&'a str> },
    Session(&'a str),
}

/// `opening`, the first thing in the record of a session `by` started, as their brief; None when
/// it's no prompt, or a review's from a build that words it another way.
fn brief<'a>(by: &'a By, opening: &'a api::Item) -> Option<Brief<'a>> {
    if opening.kind != "you" || opening.input.is_some() || opening.withdrawn {
        return None;
    }
    match by {
        By::Session(key) => Some(Brief::Session(key)),
        By::Codealong => review(&opening.text),
    }
}

/// How Codealong opens a review's first prompt (autoreview/format.rs `first_prompt`): "Review pull
/// request #7 in o/r, “Title” (https://…)". The PR's own link is the line's last after a quote,
/// since a title can have one of its own in it.
fn review(text: &str) -> Option<Brief<'_>> {
    let line = text.split('\n').next()?;
    let rest = line.strip_prefix("Review pull request #")?;
    let digits = rest.find(|c: char| !c.is_ascii_digit()).filter(|&n| n > 0)?;
    let (number, rest) = rest.split_at(digits);
    let (repo, rest) = rest.strip_prefix(" in ")?.split_once(", \u{201c}")?;
    if repo.is_empty() || repo.contains(char::is_whitespace) {
        return None;
    }
    let (title, url) = rest.rmatch_indices("\u{201d} (https://").find_map(|(at, _)| {
        let url = &rest[at + '\u{201d}'.len_utf8() + 2..];
        let end = url.find(|c: char| c.is_whitespace() || c == ')')?;
        url[end..].starts_with(')').then(|| (&rest[..at], &url[..end]))
    })?;
    Some(Brief::Review { number, title, url, files: files(text) })
}

/// The files kept with Codealong's own that a prompt names (`[pr-7.md](files/…)`), each once.
fn files(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("](files/") {
        let Some(from) = text[..at].rfind(['[', ']', '\n']).filter(|&f| text[f..].starts_with('[')) else { continue };
        let name = &text[from + 1..at];
        let target = &text[at + "](".len()..];
        let whole = target.find(|c: char| c.is_whitespace() || c == ')').is_some_and(|end| end > "files/".len() && target[end..].starts_with(')'));
        if whole && !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// The card `opening` shows as, where `by` wrote it (MessageCard.tsx `BriefCard`): Codealong's by
/// the PR to review and the files it gave with it, another session's agent's by whose it is and its
/// first lines.
pub(crate) fn card(by: &By, opening: &api::Item, named: Named) -> Option<Card> {
    let card = |icon, title: String, start: Option<String>| Card { icon, title, head_only: start.is_some(), start, first_lines: 3, line: None, whole: false, links: false, fyi: false, said: None };
    Some(match brief(by, opening)? {
        Brief::Session(key) => {
            let who = named(key).map_or_else(|| "another session".to_string(), |title| format!("[{}]({})", md::escaped(&title), session_link(key)));
            card(CardIcon::Helper, format!("Brief from {who}"), None)
        }
        Brief::Review { number, title, url, files } => {
            let pr = format!("[#{number}]({url}) {}", md::escaped(title));
            let files: Vec<String> = files.into_iter().map(md::escaped).collect();
            card(CardIcon::Review, "Codealong asked for a review".into(), Some(if files.is_empty() { pr } else { format!("{pr}\n\n*{}*", files.join(", ")) }))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model::{Harness, Helper, SessionOrigin};

    const REVIEW: &str = "Review pull request #41 in acme/web, \u{201c}Say \u{201c}why\u{201d} (https://example.com/x) in the log\u{201d} (https://github.com/acme/web/pull/41), by mira: it merges fix into main.\n\nIts description is in [pr-41.md](files/ab/pr-41.md), and its whole diff is in [pr-41.diff](files/ab/pr-41.diff). See [pr-41.md](files/ab/pr-41.md) and [the site](https://example.com).";

    fn you(text: &str) -> api::Item {
        serde_json::from_value(serde_json::json!({ "at": 1, "kind": "you", "text": text, "cursor": 0, "n": 0 })).unwrap()
    }
    fn session() -> Session {
        Session::new(Harness::Claude, "claude", "s")
    }
    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn a_review_says_its_pr_and_files() {
        let s = Session { helper: Some(Helper { pr: Some("acme/web#41".into()), ..Default::default() }), ..session() };
        let by = By::of(&s).unwrap();
        let shown = card(&by, &you(REVIEW), &none).unwrap();
        assert_eq!((shown.icon, shown.title.as_str(), shown.head_only), (CardIcon::Review, "Codealong asked for a review", true));
        assert_eq!(shown.start.as_deref(), Some("[#41](https://github.com/acme/web/pull/41) Say \u{201c}why\u{201d} (https://example.com/x) in the log\n\n*pr-41.md, pr-41.diff*"));
        // Worded another way (an older build's), it shows as it's recorded.
        assert_eq!(card(&by, &you("Have a look at #41."), &none), None);
    }

    #[test]
    fn a_brief_is_whoever_started_the_session() {
        let started = Session { origin: Some(SessionOrigin { key: "claude:claude:boss".into(), how: OriginHow::Started }), ..session() };
        let by = By::of(&started).unwrap();
        let named = |k: &str| (k == "claude:claude:boss").then(|| "Fix [the] header".to_string());
        let shown = card(&by, &you("Check the diff."), &named).unwrap();
        assert_eq!((shown.title.as_str(), shown.head_only, shown.start, shown.first_lines), ("Brief from [Fix \\[the\\] header](codealong://session/claude:claude:boss)", false, None, 3));
        assert_eq!(card(&by, &you("Check the diff."), &none).unwrap().title, "Brief from another session");
        // Yours: one you started, a fork of one, and one you started that helps a bot now.
        assert_eq!(By::of(&session()), None);
        assert_eq!(By::of(&Session { origin: Some(SessionOrigin { key: "x".into(), how: OriginHow::Fork }), ..session() }), None);
        assert_eq!(By::of(&Session { helper: Some(Helper { parent: Some("bot:b-1".into()), ..Default::default() }), ..session() }), None);
        // Not a command you ran, one it took back, or what isn't a prompt.
        for i in [api::Item { input: Some("ls".into()), ..you("ls") }, api::Item { withdrawn: true, ..you("Check it.") }, api::Item { kind: "agent".into(), ..you("On it.") }] {
            assert_eq!(card(&by, &i, &none), None);
        }
    }

    #[test]
    fn only_the_sessions_first_prompt_is_one() {
        let opened = Opened { orchestrator: false, by: Some(By::Session("k".into())) };
        let note = api::Item { kind: "note".into(), ..you("Moved here") };
        let items = [note, you("Check the diff."), you("And the tests.")];
        assert_eq!(opened.place(&items, true), Some(1));
        assert_eq!(opened.place(&items, false), None);
        assert_eq!(Opened::default().place(&items, true), None);
        assert_eq!(opened.place(&[api::Item { kind: "agent".into(), ..you("Hi") }, you("Go on.")], true), None);
    }
}
