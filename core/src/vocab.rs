//! The words of your work, which iOS's keyboard doesn't know: it makes "kubectl" into "June to"
//! and "worktree" into "work tree", typed right or not. iOS asks a text view before it changes a
//! word, so a box here checks its corrections against the words in the session's conversation and
//! on the Macs' boards, and keeps or puts in one of those instead (`Vocabulary::instead`). Only a
//! word iOS was about to change is ever touched. Ordinary words are in here too, since nothing
//! here knows a dictionary: Swift leaves those to iOS, by asking iOS's own.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use codealong_peer::api;

use crate::Feeds;

/// Shorter ones aren't taken: too many are near one, or are one, by chance.
const SHORTEST: usize = 3;
/// Longer ones are hashes and the like, which nobody types.
const LONGEST: usize = 40;
/// A word typed shorter than this is never taken for another: "teh" is near too many.
const SHORTEST_NEAR: usize = 5;
/// From this long, a word may be two slips away rather than one.
const LONG: usize = 9;
/// How often a word has to be said to stand against a word of iOS's a slip away from it, and how
/// long it has to be: agents quote slips ("fixed the typo `recieve`"), and `tset` is a command.
const SAID: u32 = 3;
const SHORTEST_SAID: usize = 4;
/// A word said this many times as often as one a slip away is what that one was a slip of.
const COMMONER: u32 = 5;
/// How many near words are offered, the nearest first, for Swift to pass over ordinary ones.
const OFFERED: usize = 8;
/// How many words you've kept are remembered, the latest.
const YOURS: usize = 500;

/// What to write in place of iOS's correction.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Instead {
    /// The word it's for, which only counts when it isn't an ordinary one.
    pub word: String,
    /// What goes there: what was typed, or what it was a slip of.
    pub text: String,
}

/// The words known when it was made (`Core::vocabulary`), so a correction is checked without
/// reading anything.
#[derive(uniffi::Object, Default)]
pub struct Vocabulary {
    /// The words of the conversation and the boards as they're written, by their lower case.
    words: HashMap<String, Word>,
    /// Commands the session's Mac has, in lower case. They're kept as typed but nothing is taken
    /// for a slip of one: there are thousands, most of which you'd never type.
    commands: HashSet<String>,
    /// Words you kept when they were changed, in lower case.
    yours: HashSet<String>,
}

struct Word {
    /// How it's written, and how many times.
    forms: Vec<(String, u32)>,
    /// When it was first come across, the latest said first.
    order: usize,
    /// It's a name on the boards.
    name: bool,
    /// Its letters in lower case, and which there are (`which`), to pass over most words without
    /// comparing them: a key waits on it.
    letters: Vec<char>,
    which: u64,
}

impl Word {
    /// As it's mostly written; as last written, of two as common.
    fn form(&self) -> &str {
        self.forms.iter().rev().max_by_key(|(_, n)| *n).map(|(f, _)| f.as_str()).unwrap_or_default()
    }

    /// How many times it was said.
    fn said(&self) -> u32 {
        self.forms.iter().map(|(_, n)| n).sum()
    }
}

impl Vocabulary {
    /// `said` is what was said in the conversation, the latest first, and `names` the boards'.
    pub(crate) fn new(said: &[String], names: &[String], commands: Option<Arc<HashSet<String>>>, yours: &[String]) -> Vocabulary {
        let mut words: HashMap<String, Word> = HashMap::new();
        for (text, name) in said.iter().map(|t| (t, false)).chain(names.iter().map(|t| (t, true))) {
            for w in words_in(text) {
                let order = words.len();
                let lower = w.to_lowercase();
                let letters: Vec<char> = lower.chars().collect();
                let word = words.entry(lower).or_insert_with(|| Word { forms: Vec::new(), order, name, which: which(&letters), letters });
                word.name |= name;
                match word.forms.iter_mut().find(|(f, _)| f == w) {
                    Some((_, n)) => *n += 1,
                    None => word.forms.push((w.to_string(), 1)),
                }
            }
        }
        let commands = commands.iter().flat_map(|c| c.iter()).filter(|c| c.chars().count() >= SHORTEST).map(|c| c.to_lowercase()).collect();
        Vocabulary { words, commands, yours: yours.iter().cloned().collect() }
    }

    /// How well `word` (in lower case) is known, itself or as its plural or singular: how many
    /// times it was said, a name or a word of yours as if it always was; none when it isn't.
    fn known(&self, word: &str) -> Option<u32> {
        if word.chars().count() < SHORTEST {
            return None;
        }
        let said = |w: &str| if self.yours.contains(w) { Some(u32::MAX) } else { self.words.get(w).map(|w| if w.name { u32::MAX } else { w.said() }) };
        let one = word.strip_suffix('s').filter(|one| one.chars().count() >= SHORTEST);
        [said(word), said(&format!("{word}s")), one.and_then(said), self.commands.contains(word).then_some(1)].into_iter().flatten().max()
    }

    /// The words `typed` (in lower case) may be a slip of, nearest first, then the most said:
    /// only ones nearer than what iOS would make of it, or as near where that's no word (`sure`).
    fn near(&self, typed: &str, offered: &str, sure: bool) -> Vec<&Word> {
        let typed: Vec<char> = typed.chars().collect();
        if typed.len() < SHORTEST_NEAR {
            return Vec::new();
        }
        let theirs = slips(&typed, &letters(offered));
        let most = if typed.len() >= LONG { 2 } else { 1 };
        let there = which(&typed);
        let mut found: Vec<(usize, &Word)> = self
            .words
            .values()
            .filter_map(|word| {
                let w = &word.letters;
                // A slip changes two letters at most.
                if w.len() < SHORTEST_NEAR || w.len().abs_diff(typed.len()) > most || (word.which ^ there).count_ones() as usize > most * 2 {
                    return None;
                }
                let n = slips(&typed, w);
                let ours = n < theirs || (!sure && n == theirs);
                (n > 0 && n <= most && ours && (n == 1 || w[0] == typed[0])).then_some((n, word))
            })
            .collect();
        found.sort_by_key(|(n, word)| (*n, std::cmp::Reverse(word.said()), word.order));
        found.into_iter().map(|(_, word)| word).take(OFFERED).collect()
    }
}

#[uniffi::export]
impl Vocabulary {
    /// What may go in place of `offered`, iOS's correction of `typed`, the likeliest first: the
    /// first whose `word` isn't an ordinary one does. None when iOS's stands. `ordinary` is whether
    /// what iOS offers is an ordinary word: it offers slips it has learned from you too.
    pub fn instead(&self, typed: String, offered: String, ordinary: bool) -> Vec<Instead> {
        let lower = typed.trim().to_lowercase();
        if self.yours.contains(&lower) {
            return vec![Instead { word: lower, text: typed }];
        }
        // "ios" into "iOS" and "wont" into "won't": only its capitals and apostrophes, not the word.
        // Nor what it finishes: "build" into "building", picked over the keyboard.
        if plain(&offered.trim().to_lowercase()).starts_with(&plain(&lower)) {
            return Vec::new();
        }
        let parts: Vec<&str> = words_in(&lower).collect();
        let (stem, possessive) = possessive(typed.trim());
        // Several at once, where iOS thinks again about the word before: each known one that
        // would go stays, and so does what joins them (kestrel-cli).
        if words_in(stem).count() != 1 || words_in(stem).next() != Some(stem) {
            let stay: HashSet<String> = words_in(&offered.to_lowercase()).map(str::to_string).collect();
            let apart = typed.chars().any(|c| matches!(c, '-' | '_' | '.' | '/') && !offered.contains(c));
            let known: Vec<&str> = parts.into_iter().filter(|w| self.known(w).is_some_and(|said| said >= SAID) && (apart || !stay.contains(*w))).collect();
            return known.into_iter().map(|w| Instead { word: w.to_string(), text: if apart { None } else { rejoined(&typed, &offered, w) }.unwrap_or_else(|| typed.clone()) }).collect();
        }
        let word = stem.to_lowercase();
        let (theirs, _) = self::possessive(offered.trim());
        // A word it knows, rather than two made of one, or a slip it learned.
        let sure = ordinary && !theirs.contains(char::is_whitespace);
        let near = self.near(&word, theirs, sure);
        let slip = |w: &&Word| Instead { word: w.form().to_string(), text: format!("{}{possessive}", as_typed(w.form(), stem)) };
        let one_slip = sure && slips(&word.chars().collect::<Vec<_>>(), &letters(theirs)) <= 1;
        let Some(said) = self.known(&word).filter(|said| !one_slip || *said == u32::MAX || (*said >= SAID && word.chars().count() >= SHORTEST_SAID)) else {
            return near.iter().map(slip).collect();
        };
        // A slip someone quoted, of a word said far more; but agent2 isn't one of agent1.
        let (commoner, rest): (Vec<&Word>, Vec<&Word>) = near.into_iter().partition(|w| !word.contains(char::is_numeric) && w.said() / COMMONER >= said);
        let mut found: Vec<Instead> = commoner.iter().map(slip).collect();
        found.push(Instead { word, text: typed.clone() });
        found.extend(rest.iter().map(slip));
        found
    }
}

/// The words in `text`: letters and digits together, with at least a letter, neither too short
/// nor too long to be typed.
fn words_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| (SHORTEST..=LONGEST).contains(&w.chars().count()) && w.contains(char::is_alphabetic))
}

/// `word` without its possessive, and the possessive.
fn possessive(word: &str) -> (&str, &str) {
    match ["'s", "\u{2019}s"].iter().find_map(|p| word.strip_suffix(p)) {
        Some(stem) => word.split_at(stem.len()),
        None => (word, ""),
    }
}

/// iOS's `offered` with `word` as it was `typed`, where iOS only split it: the rest of what it
/// corrected stands. None where it did anything else to it.
fn rejoined(typed: &str, offered: &str, word: &str) -> Option<String> {
    let as_typed = words_in(typed).find(|w| w.to_lowercase() == word)?;
    let parts: Vec<&str> = offered.split_whitespace().collect();
    (0..parts.len()).find_map(|from| {
        let to = (from + 2..=parts.len()).find(|to| parts[from..*to].concat().to_lowercase() == word)?;
        Some([&parts[..from], &[as_typed], &parts[to..]].concat().join(" "))
    })
}

/// Which letters are in a word, a bit for each (some share one).
fn which(letters: &[char]) -> u64 {
    letters.iter().fold(0, |bits, c| bits | 1 << (*c as u32 % 64))
}

/// Without apostrophes.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '\'' | '\u{2019}')).collect()
}

/// The letters of what iOS offers, in lower case, its words run together.
fn letters(offered: &str) -> Vec<char> {
    plain(offered).to_lowercase().chars().filter(|c| !c.is_whitespace()).collect()
}

/// `form` begun with a capital where what was typed was: the keyboard capitalizes a sentence's
/// first word. One with capitals of its own keeps them.
fn as_typed(form: &str, typed: &str) -> String {
    let mut chars = form.chars();
    match chars.next() {
        Some(first) if typed.starts_with(char::is_uppercase) && !form.contains(char::is_uppercase) => first.to_uppercase().chain(chars).collect(),
        _ => form.to_string(),
    }
}

/// How many slips of a finger are between two words: a letter left out, added or wrong, or two
/// swapped.
fn slips(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let wrong = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + wrong);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(rows[i - 2][j - 2] + 1);
            }
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// What of a conversation words are taken from, the latest first: what agents wrote and the calls
/// they made. Not what calls printed, which is mostly noise, nor what you wrote, whose slips
/// would be words.
pub(crate) fn said(items: &[api::Item]) -> Vec<&str> {
    let mut said = Vec::new();
    for i in items.iter().rev() {
        match i.kind.as_str() {
            "agent" | "peer" | "codealong" => said.push(i.text.as_str()),
            "tool" => {
                said.push(i.text.as_str());
                said.extend(i.input.as_deref());
            }
            _ => {}
        }
    }
    said
}

/// The names on the Macs' boards: projects, repos, worktrees, branches and labels. Not sessions'
/// titles, which are often what you wrote.
pub(crate) fn names(feeds: &Feeds) -> Vec<String> {
    let mut names = Vec::new();
    for (_, replica) in feeds {
        for lane in &replica.lanes {
            names.extend([&lane.project, &lane.repo, &lane.callsign].into_iter().cloned());
            names.extend(lane.repo_slug.iter().chain(&lane.branch).cloned());
            names.extend(lane.sessions.iter().flat_map(|s| s.labels.iter().map(|l| l.name.clone())));
        }
    }
    // Each once, so a project with many worktrees doesn't outweigh how a name is mostly written.
    let mut seen = HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    names
}

/// The words you kept when they were changed, the latest last, in a file of their own.
pub(crate) struct Yours {
    path: PathBuf,
    words: Vec<String>,
}

impl Yours {
    pub(crate) fn load(path: PathBuf) -> Yours {
        let words = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Yours { path, words }
    }

    pub(crate) fn words(&self) -> &[String] {
        &self.words
    }

    /// A save that fails costs only a word learned again.
    pub(crate) fn keep(&mut self, word: &str) {
        let word = word.trim().to_lowercase();
        if word.is_empty() || self.words.last() == Some(&word) {
            return;
        }
        self.words.retain(|w| *w != word);
        self.words.push(word);
        let over = self.words.len().saturating_sub(YOURS);
        self.words.drain(..over);
        let Ok(bytes) = serde_json::to_vec(&self.words) else { return };
        let tmp = self.path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocabulary(said: &[&str]) -> Vocabulary {
        let said: Vec<String> = said.iter().map(|s| s.to_string()).collect();
        Vocabulary::new(&said, &["kestrel-app".to_string(), "jev".to_string()], Some(Arc::new(HashSet::from(["xattr".to_string(), "jq".to_string()]))), &["atlasd".to_string()])
    }

    /// What would go in place of `offered`, were every word known here not an ordinary one.
    fn first(v: &Vocabulary, typed: &str, offered: &str) -> Option<String> {
        v.instead(typed.into(), offered.into(), offered != "worktre").into_iter().next().map(|i| i.text)
    }

    #[test]
    fn keeps_a_known_word_as_typed() {
        let v = vocabulary(&["Run `kubectl get pods` in the worktree for codealong-ios"]);
        assert_eq!(first(&v, "kubectl", "June to").as_deref(), Some("kubectl"));
        assert_eq!(first(&v, "Codealong", "Code along").as_deref(), Some("Codealong"));
        assert_eq!(first(&v, "codealong's", "code along's").as_deref(), Some("codealong's"));
        // Its plural, though only one was mentioned, isn't a slip of it.
        assert_eq!(first(&v, "worktrees", "work trees").as_deref(), Some("worktrees"));
        // A command of its Mac's, and one you kept before.
        assert_eq!(first(&v, "xattr", "extra").as_deref(), Some("xattr"));
        assert_eq!(first(&v, "atlasd", "atlas's").as_deref(), Some("atlasd"));
    }

    #[test]
    fn puts_in_the_word_a_slip_was_for() {
        let v = vocabulary(&["kubectl worktree northwind WritingField"]);
        assert_eq!(first(&v, "kubctl", "lib to").as_deref(), Some("kubectl"));
        assert_eq!(first(&v, "Worktre", "Work tee").as_deref(), Some("Worktree"));
        // A slip iOS learned, which it offers as a word.
        assert_eq!(first(&v, "wrktree", "worktre").as_deref(), Some("worktree"));
        assert_eq!(first(&v, "worktree", "worktre").as_deref(), Some("worktree"));
        assert_eq!(first(&v, "northwnid", "north did").as_deref(), Some("northwind"));
        assert_eq!(first(&v, "writngfeild", "writing field").as_deref(), Some("WritingField"));
        assert_eq!(first(&v, "kubctl's", "lib to's").as_deref(), Some("kubectl's"));
    }

    #[test]
    fn leaves_the_rest_to_ios() {
        let v = vocabulary(&["ios wont devloop uniffi iroh xattrs"]);
        // A word picked over the keyboard to finish what was typed.
        assert_eq!(first(&vocabulary(&["buildx buildx buildx"]), "build", "building"), None);
        assert_eq!(first(&v, "couldn", "couldn't"), None);
        // Only its capitals or apostrophe.
        assert_eq!(first(&v, "ios", "iOS"), None);
        assert_eq!(first(&v, "wont", "won't"), None);
        // As near to what iOS would put there, which knows the sentence.
        assert_eq!(first(&v, "unifi", "unify"), None);
        assert_eq!(first(&v, "devloo", "devour").as_deref(), Some("devloop"));
        // Two words run together, as iOS reads it.
        assert_eq!(first(&v, "devloops2", "devloops 2"), None);
        // Too short to be a slip of anything.
        assert_eq!(first(&v, "irih", "Irish"), None);
        // No command is what a slip was for.
        assert_eq!(first(&vocabulary(&[]), "xatrr", "extra"), None);
        assert_eq!(first(&v, "teh", "the"), None);
    }

    #[test]
    fn keeps_several_as_typed_when_a_known_one_would_go() {
        let v = vocabulary(&["worktree worktree worktree"]);
        // What else it corrected stands, where it only split the word.
        assert_eq!(first(&v, "worktree teh", "work tree the").as_deref(), Some("worktree the"));
        assert_eq!(first(&v, "worktree teh", "work tee the").as_deref(), Some("worktree teh"));
        // A name keeps what joins it.
        assert_eq!(first(&v, "kestrel-app", "kestrel app").as_deref(), Some("kestrel-app"));
        assert_eq!(first(&v, "worktree teh", "worktree the"), None);
        assert_eq!(v.instead("worktree an".into(), "work tree and".into(), true)[0].word, "worktree");
    }

    #[test]
    fn writes_a_word_as_its_mostly_written() {
        let v = vocabulary(&["workTree", "worktree worktree", "GitHub github GitHub"]);
        assert_eq!(first(&v, "worktre", "work tee").as_deref(), Some("worktree"));
        assert_eq!(first(&v, "githib", "fit his").as_deref(), Some("GitHub"));
    }

    #[test]
    fn a_slip_someone_quoted_isnt_a_word() {
        let v = vocabulary(&["kubectl kubectl kubectl kubectl kubectl", "fixed the typos kubctl and recieve", "iroh iroh iroh, and uniffi"]);
        assert_eq!(first(&v, "recieve", "receive"), None);
        assert_eq!(first(&v, "kubctl", "lib to").as_deref(), Some("kubectl"));
        // Said often enough to be one, or a name.
        assert_eq!(first(&v, "iroh", "iron").as_deref(), Some("iroh"));
        assert_eq!(first(&v, "jev", "Jeb").as_deref(), Some("jev"));
        // iOS's isn't near it at all.
        assert_eq!(first(&v, "uniffi", "unofficial").as_deref(), Some("uniffi"));
        // Too short, however often it's said.
        assert_eq!(first(&vocabulary(&["teh teh teh teh"]), "teh", "the"), None);
        // Two names that differ by a number aren't slips of each other.
        let v = vocabulary(&["agentq1 agentq1 agentq1 agentq1 agentq1 agentq2"]);
        assert_eq!(first(&v, "agentq2", "agents to").as_deref(), Some("agentq2"));
    }

    #[test]
    fn counts_slips() {
        let n = |a: &str, b: &str| slips(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>());
        assert_eq!((n("teh", "the"), n("kubctl", "kubectl"), n("same", "same"), n("", "abc"), n("anythjng", "anything")), (1, 1, 0, 3, 1));
    }

    #[test]
    fn takes_words_from_agents_alone() {
        let item = |kind: &str, text: &str, input: Option<&str>| -> api::Item { serde_json::from_value(serde_json::json!({ "at": 0, "kind": kind, "text": text, "input": input, "output": "printed", "cursor": 0, "n": 0 })).unwrap() };
        let items = [item("you", "anythjng", None), item("agent", "older", None), item("tool", "Bash", Some("cargo test")), item("note", "Compacted", None)];
        assert_eq!(said(&items), ["Bash", "cargo test", "older"]);
    }

    #[test]
    fn remembers_what_you_kept() {
        let dir = std::env::temp_dir().join(format!("vocab-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("words.json");
        let mut yours = Yours::load(path.clone());
        yours.keep("Atlasd ");
        yours.keep("kestrelctl");
        yours.keep("atlasd");
        assert_eq!(Yours::load(path.clone()).words(), ["kestrelctl", "atlasd"]);
        for n in 0..YOURS {
            yours.keep(&format!("word{n}"));
        }
        assert_eq!((yours.words().len(), yours.words()[0].as_str()), (YOURS, "word0"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
