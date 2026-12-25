//! The files an agent's words name without handing them over: a path written as code
//! (`` `drafts/rooms.json` ``), full, under home or from the folder its session works in, and a link
//! or a picture written from there (`[plan](docs/plan.md)`). The Mac's windows open one on a click
//! once its machine has said something's there (filePaths.ts `pathIn`, `relativeIn`; fileLooks.ts),
//! and so does the phone: each is asked about once (`session-file-stat`, Macs from 0.60), one that
//! wasn't there again a while later, since an agent often names a file before writing it. A Mac finds
//! what's asked for in the session's own record again (its sentfile/cited.rs, whose rules these are),
//! so nothing else can be read this way.
//!
//! What a bot says is in its own conversation, in no session's record, so its files are asked for by
//! the bot and when it said them (`api::BOT_SAID`, Macs from 0.62).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use codealong_peer::api::{self, FileAt, FileEntry};

use crate::{md, SentFile};

/// How long a path that wasn't there is believed at first; twice as long each time it still isn't,
/// so a reply that names a file nobody writes isn't asked about for as long as its session goes on.
const AGAIN: Duration = Duration::from_secs(30);

/// The most questions asked at once of what a conversation names (`look_up`): the oldest of a long
/// one's wait for the next read.
const AT_ONCE: usize = 3;

/// Asks a Mac about what's named that's to be asked now, a question at a time, and says whether more
/// of it is there than was. `due` reads what's said and gives what to ask (`Looks::read`,
/// `Looks::due`), taking `looks` itself, since what's said has a lock of its own that comes first;
/// `ask` asks its Mac, None where it didn't answer. Neither lock is held while it does.
pub(crate) fn look_up(looks: &Mutex<Looks>, due: impl Fn() -> Vec<FileAt>, ask: impl Fn(Vec<FileAt>) -> Option<Vec<Option<FileEntry>>>) -> bool {
    let mut found = false;
    for _ in 0..AT_ONCE {
        let due = due();
        if due.is_empty() {
            break;
        }
        let said = ask(due.clone());
        let answered = said.is_some();
        found |= looks.lock().unwrap_or_else(|e| e.into_inner()).hear(&due, said.unwrap_or_default());
        // One that's away, or too busy to say, isn't asked for the rest now.
        if !answered {
            break;
        }
    }
    found
}

/// A path something said names, and what its Mac has said of it.
#[derive(Clone, Debug)]
struct Heard {
    /// As it's written, without what follows it (a line, a page's `#part`): what its Mac knows it by.
    written: String,
    /// What's there; none until its Mac has said, and while nothing is.
    entry: Option<FileEntry>,
    /// When its Mac was last asked, and how long that's believed.
    asked: Option<(Instant, Duration)>,
}

/// What the things said in a conversation name, each by its place there (`FileAt::cursor`, `n`).
#[derive(Default, Debug)]
pub(crate) struct Looks {
    /// With how long what was said was as it was read: one still being written is read again.
    said: HashMap<(u64, u32), (usize, Vec<Heard>)>,
}

impl Looks {
    /// Reads what's said at `place` for the paths it names, `names` finding them in it, unless it
    /// was read already.
    pub(crate) fn read(&mut self, place: (u64, u32), text_len: usize, names: impl FnOnce() -> Vec<String>) {
        if self.said.get(&place).is_some_and(|(len, _)| *len == text_len) {
            return;
        }
        let before = self.said.remove(&place).map(|(_, heard)| heard).unwrap_or_default();
        let heard = names().into_iter().map(|written| before.iter().find(|h| h.written == written).cloned().unwrap_or(Heard { written, entry: None, asked: None })).collect();
        self.said.insert(place, (text_len, heard));
    }

    /// What to ask its Mac about now, of what's said at `places` (the newest first), as many as one
    /// question holds: what it hasn't been asked, and what wasn't there a while ago. They count as
    /// asked from now, so another read meanwhile doesn't ask the same.
    pub(crate) fn due(&mut self, places: impl IntoIterator<Item = (u64, u32)>, now: Instant) -> Vec<FileAt> {
        let mut out = Vec::new();
        for (cursor, n) in places {
            for h in self.said.get_mut(&(cursor, n)).into_iter().flat_map(|(_, heard)| heard) {
                if out.len() == api::FILE_STATS_MAX {
                    return out;
                }
                if h.entry.is_some() || h.asked.is_some_and(|(at, wait)| now.saturating_duration_since(at) < wait) {
                    continue;
                }
                h.asked = Some((now, h.asked.map_or(AGAIN, |(_, wait)| wait * 2)));
                out.push(FileAt { cursor, n, path: h.written.clone(), ..Default::default() });
            }
        }
        out
    }

    /// Takes in what its Mac said of each it was asked about, or that it didn't answer (`said` empty:
    /// not heard is not there, asked again a while later). Whether something's there that wasn't.
    pub(crate) fn hear(&mut self, asked: &[FileAt], said: Vec<Option<FileEntry>>) -> bool {
        let mut found = false;
        let mut said = said.into_iter();
        for at in asked {
            let entry = said.next().flatten().filter(|e| e.kind != api::FileKind::Gone);
            let Some(h) = self.said.get_mut(&(at.cursor, at.n)).and_then(|(_, heard)| heard.iter_mut().find(|h| h.written == at.path)) else { continue };
            // One found stays as found: an answer that took longer than another asked since is behind it.
            if entry.is_some() && h.entry.is_none() {
                found = true;
                h.entry = entry;
            }
        }
        found
    }

    /// Adds what's there of the files named at `place` after those it has already (`files`), for its
    /// words to link to.
    pub(crate) fn found(&self, (cursor, n): (u64, u32), files: &mut Vec<SentFile>) {
        for h in self.said.get(&(cursor, n)).into_iter().flat_map(|(_, heard)| heard) {
            let Some(entry) = &h.entry else { continue };
            let folder = entry.kind == api::FileKind::Folder;
            // A folder ends in a slash here, by which it's told from a file (`SentFile::of`).
            let path = if folder && !entry.path.ends_with('/') { format!("{}/", entry.path) } else { entry.path.clone() };
            // Which version of it that was, as its Mac's lists say one (`FileLook`): a picture written
            // again since is read again.
            let changed = if folder { 0 } else { entry.changed };
            // A picture a bot shows by the path it links it by is there already.
            if files.iter().any(|f| (f.cursor, f.n, f.index) == (cursor, n, place_of(&h.written))) {
                continue;
            }
            files.push(SentFile { cursor, n, index: place_of(&h.written), shown: true, written: h.written.clone(), changed, ..SentFile::of(&path) });
        }
    }
}

/// Which of the files of what was said one asked for by its path is (`SentFile::index`), which its
/// words' links go by: told from the path, past any place among those handed over, so it's the same
/// as others are found, and two things a bot said in one millisecond have none in common.
pub(crate) fn place_of(path: &str) -> u32 {
    // FNV-1a: the same from one build to the next, as the files kept here go by it.
    path.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)) | 1 << 31
}

/// The paths an agent's words name beside the files they link by a full path, in the order they
/// come, once each (cited.rs `cited`): those written as code, and links and pictures written from a
/// folder.
pub(crate) fn names_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |path: String| {
        if !out.contains(&path) {
            out.push(path);
        }
    };
    let lines = unfenced(text);
    lines.iter().flat_map(|line| code_spans(line)).filter_map(in_code).for_each(&mut add);
    lines.iter().flat_map(|line| targets(line)).filter_map(from_a_folder).for_each(&mut add);
    out
}

/// The files a bot's words link by a full path or one under home, which is `home` on its Mac where
/// that's known: its Mac knows such a link by the full path (sentfile.rs `linked_files`). A session's
/// Mac says these itself (`Item::sent`).
pub(crate) fn linked_in(text: &str, home: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in unfenced(text) {
        for target in md::link_targets(line) {
            let Some(path) = md::normalize_local_target(target) else { continue };
            let path = match (path.strip_prefix("~/"), home) {
                (Some(rest), Some(home)) => format!("{home}/{rest}"),
                (Some(_), None) => continue,
                (None, _) => path,
            };
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// The home folder `path` is under, on a Mac or Linux.
pub(crate) fn home_of(path: &str) -> Option<&str> {
    let mut parts = path.splitn(4, '/');
    let (Some(""), Some(all @ ("Users" | "home")), Some(you)) = (parts.next(), parts.next(), parts.next()) else { return None };
    (!you.is_empty() && you != "Shared").then(|| &path[..all.len() + you.len() + 2])
}

/// The path a piece of code is, as its Mac knows it: a full one, one under home, or one from a folder
/// that looks like one.
pub(crate) fn in_code(code: &str) -> Option<String> {
    full_in_code(code).map(str::to_string).or_else(|| from_a_folder(code).filter(|p| looks_like_a_path(p)))
}

/// The lines of `text` outside its fenced blocks.
fn unfenced(text: &str) -> Vec<&str> {
    let mut fence: Option<(u8, usize)> = None;
    let mut out = Vec::new();
    for line in text.lines() {
        match (fence, fence_marker(line)) {
            (None, Some(open)) => fence = Some(open),
            (Some((ch, len)), Some((c, l))) if c == ch && l >= len => fence = None,
            (None, None) => out.push(line),
            _ => {}
        }
    }
    out
}

fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let rest = line.trim_start_matches([' ', '\t']).as_bytes();
    let ch = *rest.first().filter(|c| matches!(c, b'`' | b'~'))?;
    let count = rest.iter().take_while(|&&b| b == ch).count();
    (count >= 3).then_some((ch, count))
}

/// What's written as code in a line, one backtick each side.
fn code_spans(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('`') else { break };
        if close == 0 {
            // An empty pair starts nothing.
            rest = after;
            continue;
        }
        out.push(&after[..close]);
        rest = &after[close + 1..];
    }
    out
}

/// Where a line's links and pictures point, as written.
fn targets(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let after = &rest[at + 2..];
        let end = match after.strip_prefix('<') {
            Some(inner) => inner.find('>').map(|e| e + 2),
            None => md::parse_bare_dest(after).map(|(dest, _)| dest.len()).or_else(|| after.find(')')),
        };
        let Some(end) = end else { break };
        out.push(md::without_title(&after[..end]));
        rest = &after[end..];
    }
    out
}

/// The full path or one under home (`~/…`) that code is, without the line it points at.
fn full_in_code(code: &str) -> Option<&str> {
    if code.len() > 1024 || code.contains("//") || code != code.trim() {
        return None;
    }
    let path = md::strip_line_suffix(code, false);
    let (under, least) = match path.strip_prefix("~/") {
        Some(under) => (under, 1),
        None => (path.strip_prefix('/')?, 2),
    };
    let parts = under.split('/').count();
    let named = under.split('/').filter(|p| !p.is_empty()).count();
    (named >= least && named + 1 >= parts).then_some(path)
}

/// A path written from a folder (`img/plan.png`, `../notes.md#L4`), without what follows it (a line,
/// a page's `#part` or `?query`), its escapes spelled out and no `./` at its start. None for a full
/// path, a web address, or a place in the page itself.
pub(crate) fn from_a_folder(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let raw = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')).unwrap_or(raw);
    if raw.is_empty() || raw.len() > 1024 || raw.starts_with(['/', '~', '#', '?']) || raw.contains(['\\', '\n', '\0']) || raw.contains("//") {
        return None;
    }
    let raw = raw.split(['#', '?']).next()?;
    let path = md::strip_line_suffix(raw, false);
    // `mailto:…`, `C:…`, `crate::module`: something else's name.
    if path.contains(':') {
        return None;
    }
    let path = md::percent_decode(path).unwrap_or_else(|| path.to_string());
    let path = path.strip_prefix("./").unwrap_or(&path);
    (!path.is_empty() && path != "." && !path.contains('\0')).then(|| path.to_string())
}

/// Whether a piece of code could be a path from a folder: one with a folder in it, or a name with an
/// extension; no spaces, and none of what a command or an expression is written with. Whether it's
/// there is its Mac's to say.
fn looks_like_a_path(code: &str) -> bool {
    if code.starts_with(['-', '@', '$']) || code.contains(|c: char| c.is_whitespace() || "*<>|\"'$;=,{}`!".contains(c)) {
        return false;
    }
    let name = code.rsplit('/').next().unwrap_or(code);
    // A name that's all extension (`.env`) has none.
    let extension = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map_or("", |(_, ext)| ext);
    code.contains('/') || (!extension.is_empty() && extension.len() <= 10 && extension.chars().all(|c| c.is_ascii_alphanumeric()) && extension.chars().any(|c| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, kind: api::FileKind) -> Option<FileEntry> {
        Some(FileEntry { path: path.into(), name: path.rsplit('/').next().unwrap().into(), kind, changed: 7, ..Default::default() })
    }

    /// As the main repo's cited.rs has it (`a_reply_names_paths_in_code_and_links_from_where_its_session_works`):
    /// what's asked for by any other name, its Mac doesn't find.
    #[test]
    fn a_reply_names_what_its_mac_finds_in_it() {
        let text = [
            "Sizes are in `drafts/rooms.json:12`, and `README.md` says how. See `eye-level/` and `/tmp/kestrel/tour.html`.",
            "| [plan](docs/plan%20b.md#L4) | ![Hero](./shots/hero.png \"Hero\") |",
            "Not paths: `npm run build`, `origin`, `-v`, `a = b/c`, `https://example.com/a.md`, `v1.5`, `crate::sentfile`, `/release`, `.env`.",
            "```",
            "`in/a/fence.txt`",
            "```",
            "Home: `~/notes/today.md:4:2`, and `drafts/rooms.json` again.",
        ]
        .join("\n");
        assert_eq!(names_in(&text), ["drafts/rooms.json", "README.md", "eye-level/", "/tmp/kestrel/tour.html", "~/notes/today.md", "docs/plan b.md", "shots/hero.png"]);
        assert!(names_in("Done: [the site](https://example.com/a.md), [up](/w/shop/a.md), nothing else.").is_empty(), "a full path linked is its Mac's to hand over");
    }

    #[test]
    fn a_bots_links_go_by_the_full_path_its_mac_knows_them_by() {
        let text = "[Report](/tmp/kestrel/report.pdf), [guide](~/guides/setup.md#L4), [plan](</Users/me/My Docs/plan.md> \"Plan\"), [web](https://example.com/a.pdf), ![shot](/tmp/kestrel/a.png), `[code](/tmp/in-code.pdf)`";
        assert_eq!(linked_in(text, Some("/Users/me")), ["/tmp/kestrel/report.pdf", "/Users/me/guides/setup.md", "/Users/me/My Docs/plan.md"]);
        assert_eq!(linked_in(text, None), ["/tmp/kestrel/report.pdf", "/Users/me/My Docs/plan.md"], "whose home isn't known");
        assert_eq!((home_of("/Users/me/projects/northwind"), home_of("/home/me"), home_of("/Users/Shared/x"), home_of("/opt/northwind")), (Some("/Users/me"), Some("/home/me"), None, None));
    }

    #[test]
    fn each_is_asked_about_once_and_one_that_was_not_there_again_a_while_later() {
        let mut looks = Looks::default();
        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        looks.read((10, 1), 40, || vec!["src/pay.rs".into(), "out/".into(), "later.md".into()]);
        looks.read((20, 1), 9, || vec!["b.png".into()]);
        let paths = |due: &[FileAt]| due.iter().map(|f| (f.cursor, f.path.clone())).collect::<Vec<_>>();
        let due = looks.due([(20, 1), (10, 1), (5, 0)], start);
        assert_eq!(paths(&due), [(20, "b.png".into()), (10, "src/pay.rs".into()), (10, "out/".into()), (10, "later.md".into())], "the newest said first");
        assert!(looks.hear(&due, vec![entry("/w/b.png", api::FileKind::File), entry("/w/src/pay.rs", api::FileKind::File), entry("/w/out", api::FileKind::Folder), None]));
        assert!(looks.due([(20, 1), (10, 1)], start).is_empty(), "another read meanwhile doesn't ask the same");

        // What's there is a file of what was said, by the way its Mac knows it, after those it has.
        let mut files = vec![SentFile { cursor: 10, n: 1, ..SentFile::of("/w/handed.pdf") }];
        looks.found((10, 1), &mut files);
        assert_eq!(files.iter().map(|f| (f.index, f.written.as_str(), f.path.as_str(), f.kind, f.changed)).collect::<Vec<_>>(), [
            (0, "", "/w/handed.pdf", crate::FileKind::Other, 0),
            (place_of("src/pay.rs"), "src/pay.rs", "/w/src/pay.rs", crate::FileKind::Other, 7),
            (place_of("out/"), "out/", "/w/out/", crate::FileKind::Folder, 0),
        ]);
        let mut alone = Vec::new();
        looks.found((10, 1), &mut alone);
        assert_eq!(alone[0].index, files[1].index, "its place is the same whatever else is found");
        assert!(place_of("a.png") != place_of("b.png") && place_of("") > 1 << 30);
        assert_eq!(files[1].request("k").path, "src/pay.rs");

        // Nothing's asked again but what wasn't there, later and later.
        assert!(looks.due([(20, 1), (10, 1)], after(29)).is_empty());
        let again = looks.due([(20, 1), (10, 1)], after(30));
        assert_eq!(paths(&again), [(10, "later.md".into())]);
        assert!(!looks.hear(&again, Vec::new()), "nor was it answered");
        assert!(looks.due([(10, 1)], after(80)).is_empty());
        assert_eq!(looks.due([(10, 1)], after(90)).len(), 1);

        // An answer that comes after a later one's doesn't undo what that found.
        assert!(looks.hear(&again, vec![entry("/w/later.md", api::FileKind::File)]));
        assert!(!looks.hear(&again, Vec::new()));
        assert!(!looks.hear(&again, vec![entry("/w/older/later.md", api::FileKind::File)]));
        looks.found((10, 1), &mut alone);
        assert!(alone.iter().any(|f| f.path == "/w/later.md"));
        assert_eq!(alone.len(), 3, "and each is there once");

        // One still being written is read again as it grows, with what's known of it kept.
        looks.read((20, 1), 9, || unreachable!("it's as it was"));
        looks.read((20, 1), 30, || vec!["b.png".into(), "c.png".into()]);
        assert_eq!(paths(&looks.due([(20, 1)], after(1))), [(20, "c.png".into())]);
        // No more than its Mac answers for at once.
        looks.read((30, 1), 9999, || (0..300).map(|i| format!("a/{i}.txt")).collect());
        assert_eq!(looks.due([(30, 1)], start).len(), api::FILE_STATS_MAX);
    }
}
