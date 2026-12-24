//! What a message names in its session's repo without a link, as the Mac's conversation links it
//! since 0.61 (the main repo's `src/repoRefs.ts`, `ui/RepoRefs.tsx`): a PR by its number (`#1075`),
//! and a commit by its hash (`732e96062`). Agents write both that way far more often than as links.
//! Outside a session's conversation, or in a repo that isn't on GitHub, they're only words.

use codealong_peer::model::Lane;

use crate::{Conversation, Feeds};

/// The repo a conversation is about, and the ones the Macs' PRs are in, which say what a number can
/// be.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RepoHere {
    /// `owner/name` on GitHub, as it's called now.
    pub slug: String,
    pub repos: Vec<KnownRepo>,
}

/// A repo on GitHub as the Macs' PRs have it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq, Hash)]
pub struct KnownRepo {
    pub slug: String,
    /// The PRs of it a Mac lists, in order. Past the newest, a number isn't one of its PRs.
    pub listed: Vec<u64>,
}

/// `#1075` or a hash at the start of `s`, with `before` it in its line: how long it is, and which.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Named<'a> {
    Pr(u64),
    Commit(&'a str),
}

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `s` is a commit's hash alone: one Git shortens to, or whole, with a digit and a letter in
/// it, so neither a word nor a number is one.
pub(crate) fn is_hash(s: &str) -> bool {
    (s.len() == 40 || (7..=12).contains(&s.len())) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().any(|b| b.is_ascii_lowercase())
}

/// A PR's number or a commit's hash at the start of `s`, standing by itself after `before`: not
/// part of a path, a URL, an id, a color (`#000123`) or another repo's `name#12` (`REPO_REF`). With
/// how long it is.
pub(crate) fn named_at(s: &str, before: Option<char>) -> Option<(Named<'_>, usize)> {
    if before.is_some_and(|c| word(c) || "/&#.@:-".contains(c)) {
        return None;
    }
    if let Some(rest) = s.strip_prefix('#') {
        let len = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let ends = !rest[len..].starts_with(|c| word(c) || c == '-');
        return ((1..=6).contains(&len) && !rest.starts_with('0') && ends).then(|| (Named::Pr(rest[..len].parse().unwrap_or(0)), len + 1));
    }
    let len = s.find(|c: char| !word(c)).unwrap_or(s.len());
    let mut after = s[len..].chars();
    let ends = match after.next() {
        Some('/' | '-') => false,
        Some('.') => !after.next().is_some_and(word),
        _ => true,
    };
    (ends && is_hash(&s[..len])).then(|| (Named::Commit(&s[..len]), len))
}

/// How much of a line before a number is read for whose it is.
pub(crate) const BEFORE_MAX: usize = 200;

/// The end of `s`, no longer than `BEFORE_MAX`.
pub(crate) fn tail(s: &str) -> &str {
    let mut from = s.len().saturating_sub(BEFORE_MAX);
    while !s.is_char_boundary(from) {
        from += 1;
    }
    &s[from..]
}

/// The word a number comes after, in lower case: `Kestrel #1944`, `infra's #574`, read across the
/// line's marks for code, emphasis and links, so `**infra** #574` still says whose PR it is
/// (`readBefore`, `NAMED`).
fn word_before(written: &str) -> Option<String> {
    let mut read = String::new();
    let mut rest = tail(written);
    while let Some(c) = rest.chars().next() {
        // A link reads as its words.
        if c == '[' {
            if let Some((words, after)) = rest[1..].split_once("](").filter(|(w, _)| !w.contains(']')).and_then(|(w, r)| Some((w, &r[r.find(')')? + 1..]))) {
                read.extend(words.chars().filter(|c| !matches!(c, '*' | '_' | '`')));
                rest = after;
                continue;
            }
        }
        if !matches!(c, '*' | '_' | '`') {
            read.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    let said = read.trim_end();
    if said.len() == read.len() {
        return None;
    }
    let said = ["'s", "\u{2019}s"].iter().find_map(|own| said.strip_suffix(own)).unwrap_or(said);
    let from = said.rfind(|c: char| !(word(c) || c == '.' || c == '-')).map_or(0, |at| at + said[at..].chars().next().map_or(1, char::len_utf8));
    let name = said[from..].trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    (!name.is_empty()).then(|| name.to_lowercase())
}

impl RepoHere {
    /// The repo a PR's number is of (`prNamed`): the one the word before it names, by its name or
    /// its name's last part (`infra` of `acme-infra`), when just one of the Macs' is called that,
    /// else this one. None when it can't be one of that repo's PRs: past its newest, or of a number
    /// so small it's as likely a place in a list, unless a Mac lists it.
    pub(crate) fn pr(&self, number: u64, before: &str) -> Option<&str> {
        let name = |r: &KnownRepo| r.slug.split_once('/').map_or(r.slug.as_str(), |(_, n)| n).to_lowercase();
        let called = |is: &dyn Fn(&str) -> bool| self.repos.iter().filter(|r| is(&name(r))).collect::<Vec<_>>();
        let named = word_before(before).map(|w| {
            let whole = called(&|n| n == w);
            if whole.is_empty() { called(&|n| n.strip_suffix(w.as_str()).is_some_and(|r| r.ends_with('-'))) } else { whole }
        });
        let slug = match named.as_deref() {
            Some([one]) => &one.slug,
            _ => &self.slug,
        };
        let known = self.repos.iter().find(|r| r.slug.eq_ignore_ascii_case(slug))?;
        (known.listed.binary_search(&number).is_ok() || (number >= 100 && known.listed.last().is_some_and(|&n| number <= n))).then_some(slug)
    }

    pub(crate) fn pr_link(&self, number: u64, before: &str) -> Option<String> {
        self.pr(number, before).map(|slug| format!("[#{number}](https://github.com/{slug}/pull/{number})"))
    }

    /// A commit's page. Its Mac can say it's only there so far, for a session on it; another's
    /// machine opens the page, as the Mac does for a session elsewhere.
    pub(crate) fn commit(&self, sha: &str) -> String {
        format!("https://github.com/{}/commit/{sha}", self.slug)
    }
}

/// Whether a link, by its words and where it goes, is one to a commit its writer only named by its
/// hash (`RepoHere::commit`), which is drawn quieter than one they made.
#[uniffi::export]
pub fn names_commit(words: String, url: String) -> bool {
    is_hash(&words) && url.strip_prefix("https://github.com/").and_then(|u| u.strip_suffix(words.as_str())).is_some_and(|u| u.ends_with("/commit/"))
}

/// Whether a message names a PR or a commit in the repo it's about, `here`, that's a link in it once
/// it's drawn whole: a card that says it on a line opens to it, however short.
#[uniffi::export]
pub fn names_in_repo(text: String, here: RepoHere) -> bool {
    crate::md::one_line_in(&text, Some(&here)).1
}

/// The repos of every PR the Macs list, by the names their addresses have now.
fn known(feeds: &Feeds) -> Vec<KnownRepo> {
    let mut repos: Vec<KnownRepo> = Vec::new();
    for p in feeds.iter().flat_map(|(_, r)| &r.prs) {
        let key = crate::quick::pr_key(&p.url, &p.key);
        let slug = key.rsplit_once('#').map_or(p.repo.as_str(), |(slug, _)| slug);
        match repos.iter_mut().find(|r| r.slug.eq_ignore_ascii_case(slug)) {
            Some(r) => r.listed.push(p.number),
            None => repos.push(KnownRepo { slug: slug.to_string(), listed: vec![p.number] }),
        }
    }
    for r in &mut repos {
        r.listed.sort_unstable();
        r.listed.dedup();
    }
    repos.sort_by(|a, b| a.slug.cmp(&b.slug));
    repos
}

fn slug_of(lane: &Lane) -> Option<&String> {
    lane.repo_slug_now.as_ref().or(lane.repo_slug.as_ref())
}

#[uniffi::export]
impl Conversation {
    /// The repo it's about, by its worktree, for what it names there without a link; None where
    /// that isn't on GitHub.
    pub fn repo_here(&self) -> Option<RepoHere> {
        self.client.with_feeds(|feeds| {
            let (_, r) = feeds.iter().find(|(d, _)| d.short == self.device || d.key == self.device)?;
            let lane = r.lanes.iter().find(|l| l.sessions.iter().any(|s| s.key == self.key))?;
            Some(RepoHere { slug: slug_of(lane)?.clone(), repos: known(feeds) })
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn here() -> RepoHere {
        let repo = |slug: &str, listed: &[u64]| KnownRepo { slug: slug.into(), listed: listed.to_vec() };
        RepoHere { slug: "acme/web".into(), repos: vec![repo("acme/acme-infra", &[574]), repo("acme/web", &[7, 1075, 1200]), repo("kestrel/docs", &[300])] }
    }

    /// As repoRefs.test.ts has them.
    #[test]
    fn a_number_or_a_hash_stands_by_itself() {
        let at = |s: &str, before: Option<char>| named_at(s, before).map(|(n, len)| (matches!(n, Named::Pr(_)), len));
        assert_eq!(named_at("#1075 is up", None), Some((Named::Pr(1075), 5)));
        assert_eq!(named_at("732e96062, then", Some(' ')), Some((Named::Commit("732e96062"), 9)));
        assert_eq!(at("#12.", Some('(')), Some((true, 3)));
        assert_eq!(at(&format!("{}.", "a1".repeat(20)), None), Some((false, 40)));
        // Another repo's, a path's, an id's, a color, an entity.
        for (s, before) in [("#12", Some('b')), ("#12", Some('/')), ("#12", Some('&')), ("#000123", None), ("#1234567", None), ("#12-a", None), ("#12b", None), ("732e960/x", None), ("732e960.rs", None), ("732e960-x", None), ("732e960", Some('/'))] {
            assert_eq!(at(s, before), None, "{s}");
        }
        // A word, a number, and too short or long to be one Git shortens to.
        for s in ["defaced", "1234567", "abc123", "0123456789abcd", "732E960"] {
            assert_eq!(at(s, None), None, "{s}");
        }
    }

    /// Only a link whose words are a hash, to that commit, is drawn as one its writer only named.
    #[test]
    fn a_commit_named_is_told_from_a_link_written() {
        let is = |words: &str, url: &str| names_commit(words.into(), url.into());
        assert!(is("732e96062", &here().commit("732e96062")));
        for (words, url) in [("1234567", "https://github.com/acme/web/commit/1234567"), ("DEADBEE1", "https://github.com/acme/web/commit/DEADBEE1"), ("732e96062", "https://github.com/acme/web/commit/1e6f0a7"), ("732e96062", "https://example.com/commit/732e96062"), ("the fix", "https://github.com/acme/web/commit/732e96062")] {
            assert!(!is(words, url), "{words} {url}");
        }
    }

    /// A short message from another session that fits its card's line still opens to a PR it names.
    #[test]
    fn a_message_that_names_a_pr_has_a_link_to_open_to() {
        assert!(names_in_repo("Merged #1075".into(), here()) && names_in_repo("`732e96062` is up".into(), here()));
        assert!(!names_in_repo("Step #2 is done".into(), here()));
    }

    #[test]
    fn a_number_is_the_repos_the_word_before_it_names() {
        let here = here();
        for (number, before, slug) in [
            (1075, "", Some("acme/web")),
            // Small, but a Mac lists it; one it doesn't is as likely a place in a list.
            (7, "", Some("acme/web")),
            (8, "", None),
            (900, "merged ", Some("acme/web")),
            // Past the newest.
            (1201, "", None),
            (574, "infra ", Some("acme/acme-infra")),
            (574, "infra's ", Some("acme/acme-infra")),
            (574, "and **infra** ", Some("acme/acme-infra")),
            (574, "and [infra](https://x.com) ", Some("acme/acme-infra")),
            (300, "Docs ", Some("kestrel/docs")),
            // Past that one's newest, though not past this one's.
            (900, "docs ", None),
        ] {
            assert_eq!(here.pr(number, before), slug, "{before}#{number}");
        }
        assert_eq!(RepoHere { slug: "acme/other".into(), ..here }.pr(1075, ""), None);
    }
}
