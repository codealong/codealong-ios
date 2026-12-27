//! Going through Queue hands-free: what's said aloud of a session that waits on you, and what your
//! words back come to. A reply is written to be read, so its prose is said, and what only makes
//! sense on a screen (code, a table, a picture) is named and passed over. Your words are a command
//! only where they're nothing but one ("next"), since everything else is what the session is told.

use crate::md::{self, MdBlock};
use crate::{Item, ItemKind, Pending, Question, RaisedAs, SessionRow, Status};

/// What a session that waits on you comes to aloud.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SpokenTurn {
    /// Which it is, and how it waits: "Offline maps, in Atlas. It needs you, for 12 minutes."
    pub lead: String,
    /// Why it goes ahead of the rest, which `lead` says too: that it paged you, or its work is urgent.
    /// Empty for neither. Without its why where `pieces` is that.
    pub ahead: String,
    /// What it says, a piece at a time, so one can be said again and a long one stopped.
    pub pieces: Vec<String>,
    pub wants: SpokenWants,
}

/// What it takes from you by voice.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpokenWants {
    /// Words, as a reply typed in its box.
    Reply,
    /// Answers to its questions (`spoken_question`).
    Answers,
    /// Your eyes: a call to allow, a plan, a link to open. It's named and left in Queue, since
    /// "yes" misheard would run something.
    Look,
}

#[uniffi::export]
pub fn spoken_turn(row: SessionRow, pending: Option<Pending>, items: Vec<Item>, now: i64) -> SpokenTurn {
    let place = if row.project.is_empty() || row.project == "Elsewhere" || row.project == row.title { String::new() } else { format!(", in {}", row.project) };
    let waited = waited(now - crate::status_at(&row));
    let title = ended_off(&words(&row.title)).to_string();
    // One that paged you with its turn still going has said nothing yet but why, and what it's told
    // goes into that turn: it's for the screen.
    // Its chip's own words, since a page may not have rung.
    let paged_you = |a: &crate::Raised| format!("It {}", a.label.replacen(|c: char| c.is_uppercase(), &a.label.chars().take(1).collect::<String>().to_lowercase(), 1));
    if row.paged_midturn {
        let paged = row.ahead.iter().find(|a| a.kind == RaisedAs::Paged);
        let how = paged.map(paged_you).unwrap_or_else(|| "It paged you".into());
        // With no why, what its Mac says it's at: its headline says it paged you, rung or not.
        let why = paged.and_then(|a| a.note.as_deref()).map(spoken).filter(|p| !p.is_empty()).or_else(|| row.detail.as_deref().map(|d| spoken(&times_out(d)))).unwrap_or_default();
        return SpokenTurn { lead: format!("{title}{place}. {how}{waited}."), ahead: format!("{how}."), pieces: why, wants: SpokenWants::Look };
    }
    // Why it goes ahead of the rest is why you'd hear it now.
    let ahead = row.ahead.iter().filter(|a| a.kind != RaisedAs::Move).map(|a| {
        let why = a.note.as_deref().map(|n| format!(": {}", ended_off(&words(n)))).unwrap_or_default();
        format!("{}{why}.", if a.kind == RaisedAs::Paged { paged_you(a) } else { "It's urgent".into() })
    }).collect::<Vec<_>>().join(" ");
    let (reply, error) = last_words(&items);
    let how = match (&pending, row.status) {
        (Some(p), _) if !p.questions.is_empty() => "It has a question for you",
        (Some(_), _) => "It needs your approval",
        (None, status) if status == Status::Error || error.is_some() => "It stopped on an error",
        (None, Status::Needs) => "It needs you",
        _ => "Its turn ended",
    };
    let lead = [format!("{title}{place}."), ahead.clone(), format!("{how}{waited}.")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let Some(pending) = pending else {
        // The error under what it said before it, as its conversation has them.
        let mut said: Vec<String> = [reply, error].into_iter().flatten().flat_map(spoken).collect();
        if said.is_empty() {
            said = spoken(&times_out(&row.headline));
        }
        return SpokenTurn { lead, ahead, pieces: said, wants: SpokenWants::Reply };
    };
    // What its harness itself asks (whether to delete the worktree it leaves, whether to stop asking
    // before it runs things) is a decision to look at, and not in its agent's words.
    if !pending.questions.is_empty() && pending.cannot.is_none() && !pending.exiting && !pending.dialog && !pending.questions.iter().any(|q| q.secret) {
        // What it said as it asked is what the questions are about, where it's a form's own words.
        return SpokenTurn { lead, ahead, pieces: pending.says.as_deref().map(spoken).unwrap_or_default(), wants: SpokenWants::Answers };
    }
    SpokenTurn { lead, ahead, pieces: vec![sentence(&words(&pending.label))], wants: SpokenWants::Look }
}

/// The agent's last words, since what it was last told, by you or anyone (a helper's report, a
/// PR's news), and the error that ended its turn after them, which Claude Code writes as one of its
/// replies and Codex as a note: a turn can end on a call it made after them, and one that said
/// nothing since says nothing here, so what's read out is never an earlier turn's.
fn last_words(items: &[Item]) -> (Option<&str>, Option<&str>) {
    let errs = |i: &Item| i.failed && matches!(i.kind, ItemKind::Agent | ItemKind::Note);
    let mut said = items.iter().rev().take_while(|i| errs(i) || !crate::turns::begins_turn(i.kind)).filter(|i| (errs(i) || i.kind == ItemKind::Agent) && !i.text.trim().is_empty()).peekable();
    let error = said.next_if(|i| errs(i)).map(|i| i.text.as_str());
    (said.find(|i| !errs(i)).map(|i| i.text.as_str()), error)
}

/// Markdown as it's said: a piece for each paragraph, item or heading.
fn spoken(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (_, block) in md::parts(text) {
        say(block, &mut out, 0);
    }
    out.retain(|p| p.chars().any(char::is_alphanumeric));
    out
}

/// What a bot said, as it's said aloud (`spoken`).
#[uniffi::export]
pub fn spoken_words(text: String) -> Vec<String> {
    spoken(&text)
}

/// What a session is doing now (`SessionRow::headline`), as it's said aloud.
#[uniffi::export]
pub fn spoken_headline(headline: String) -> String {
    spoken(&times_out(&headline)).join(" ")
}

/// A block, `cards` deep in cards: each one never closed holds the rest of the reply.
fn say(block: MdBlock, out: &mut Vec<String>, cards: u8) {
    match block {
        MdBlock::Heading { text, .. } | MdBlock::Paragraph { text } | MdBlock::Quote { text } => out.push(sentence(&words(&text))),
        MdBlock::List { ordered, start, items } => {
            for (i, item) in items.iter().enumerate() {
                let said = sentence(&words(item));
                out.push(if ordered { format!("{}: {said}", start as usize + i) } else { said });
            }
        }
        MdBlock::Code { text, .. } => out.push(match text.trim().lines().count() {
            0 => String::new(),
            1 => "There's a line of code here.".into(),
            n => format!("There are {n} lines of code here."),
        }),
        MdBlock::Table { rows, .. } => out.push(format!("There's a table here, of {} {}.", rows.len(), if rows.len() == 1 { "row" } else { "rows" })),
        MdBlock::Picture { alt, .. } => out.push(if alt.is_empty() { "There's a picture here.".into() } else { format!("There's a picture here: {}", sentence(&alt)) }),
        MdBlock::Carousel { slides } => out.push(format!("There are {} slides here.", slides.len())),
        MdBlock::Card { label, versions, .. } => {
            out.push(sentence(&label));
            for block in md::card_blocks(&versions, cards) {
                say(block, out, cards + 1);
            }
        }
        MdBlock::Comment { title, text, .. } => {
            out.push(sentence(&words(&title)));
            out.extend(text.map(|t| sentence(&words(&t))));
        }
        // Each is about lines you'd have to see; its verdict is a line of its own, said as one.
        MdBlock::Review { comments, .. } => out.push(match comments.len() {
            0 => "It has no comments on the code.".into(),
            1 => "There's a comment on the code here.".into(),
            n => format!("There are {n} comments on the code here."),
        }),
        MdBlock::Step { text, .. } => out.push(sentence(&words(&text))),
        MdBlock::Rule => {}
    }
}

/// Inline Markdown as it's said: a link by its words, a path by the file it ends in, a web address
/// as a link, `#12` as a number, and nothing for an emoji.
fn words(text: &str) -> String {
    let plain = md::plain_words(text);
    let mut out: Vec<String> = Vec::new();
    for word in plain.split_whitespace() {
        let core = word.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '/' | '~' | '.' | '#' | '_' | '-')).trim_end_matches('.');
        let tail = &word[word.rfind(core).map_or(word.len(), |at| at + core.len())..];
        let said = if core.starts_with("http://") || core.starts_with("https://") {
            "a link".to_string()
        } else if let Some(n) = core.strip_prefix('#').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            format!("number {n}")
        } else if is_path(core) {
            core.trim_end_matches('/').rsplit('/').next().unwrap_or(core).to_string()
        } else if core.split('-').any(is_id) {
            // A letter at a time, it says nothing: what it's an ID of does, where the words say.
            let named: Vec<&str> = core.split('-').filter(|p| !p.is_empty() && p.chars().all(char::is_alphabetic)).collect();
            let commit = named.is_empty() && core.chars().all(|c| c.is_ascii_hexdigit());
            let before = out.last().map(|w| heard(w)).unwrap_or_default();
            match (named.is_empty(), commit) {
                (false, _) => named.join("-"),
                (_, true) if matches!(before.as_str(), "commit" | "commits") => {
                    if let Some(last) = out.last_mut() {
                        last.push_str(tail);
                    }
                    continue;
                }
                (_, true) => "a commit".into(),
                _ => "an ID".into(),
            }
        } else {
            let kept: String = word.chars().filter(|c| !is_emoji(*c)).collect();
            match kept.as_str() {
                "→" | "->" | "=>" => out.push("to".into()),
                "·" | "—" | "–" | "|" => out.push(",".into()),
                "" => {}
                _ => out.push(kept),
            }
            continue;
        };
        out.push(format!("{said}{tail}"));
    }
    out.join(" ").replace(" ,", ",")
}

/// A path rather than two words with a slash between ("and/or", "3/4"): it starts at a root, or
/// goes down two folders, or ends in a file.
fn is_path(word: &str) -> bool {
    let parts: Vec<&str> = word.trim_end_matches('/').split('/').collect();
    parts.len() > 1 && (word.starts_with(['/', '~', '.']) || parts.len() > 2 || parts.last().is_some_and(|f| f.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && ext.chars().all(char::is_alphanumeric) && ext.chars().any(char::is_alphabetic))))
}

/// An ID or a hash rather than a word with a number in it (`port3000`, `x86`): it goes back and
/// forth between letters and digits.
fn is_id(word: &str) -> bool {
    let turns = word.as_bytes().windows(2).filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit()).count();
    word.len() >= 7 && turns >= 3 && word.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D | 0x20E3)
}

/// Without what ends it, for words to go on after.
fn ended_off(s: &str) -> &str {
    s.trim_end_matches(['.', ':', ' ', '…'])
}

/// With an end the voice stops at.
fn sentence(s: &str) -> String {
    let s = s.trim();
    match s.chars().next_back() {
        None => String::new(),
        Some('.' | '!' | '?' | '…') => s.to_string(),
        Some(':' | ',' | ';') => format!("{}.", &s[..s.len() - 1]),
        Some(_) => format!("{s}."),
    }
}

/// A headline's live times (`{ago:<ms>}`), which only a screen keeps up with, left out.
fn times_out(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        let Some(len) = rest[open..].find('}') else { break };
        out.push_str(&rest[..open]);
        rest = &rest[open + len + 1..];
    }
    out + rest
}

/// How long it has waited, said once that's worth hearing.
fn waited(ms: i64) -> String {
    let minutes = ms / 60_000;
    let (n, unit) = match minutes {
        ..=1 => return String::new(),
        2..=59 => (minutes, "minute"),
        60..=1439 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!(", {n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// A question as it's asked aloud: its words, then its choices by number.
#[uniffi::export]
pub fn spoken_question(question: Question) -> Vec<String> {
    let mut out = vec![sentence(&words(&question.question))];
    let many = question.options.len() > 1;
    for (i, o) in question.options.iter().enumerate() {
        let label = words(&o.label);
        let about = o.description.as_deref().map(words).filter(|d| !d.is_empty()).map(|d| format!(". {}", sentence(&d))).unwrap_or_else(|| ".".into());
        out.push(if many { format!("{}: {}{about}", i + 1, ended_off(&label)) } else { format!("{}{about}", ended_off(&label)) });
    }
    if question.multi_select && many {
        out.push("You can pick more than one.".into());
    }
    out
}

/// What you said, where it's nothing but a command.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpokenCommand {
    /// Leave it and go to the next.
    Next,
    /// Say it again.
    Repeat,
    /// Say the rest of it.
    More,
    /// Show it on the screen, and stop here.
    Open,
    /// Stop going through them.
    Stop,
}

/// The command `said` is, if it's one and nothing else. The words an agent is often told by
/// themselves ("continue", "go ahead", "yes", "done") aren't any.
#[uniffi::export]
pub fn spoken_command(said: String) -> Option<SpokenCommand> {
    Some(match heard(&said).replace(',', "").as_str() {
        "next" | "next one" | "next please" | "skip" | "skip it" | "skip this" | "skip this one" | "go to the next one" | "leave it" | "later" => SpokenCommand::Next,
        "repeat" | "repeat that" | "say again" | "say that again" | "again" | "read it again" => SpokenCommand::Repeat,
        "more" | "say more" | "tell me more" | "read more" | "read the rest" | "the rest" | "read it all" => SpokenCommand::More,
        "open it" | "open" | "show me" | "show it" | "open that" => SpokenCommand::Open,
        "stop" | "pause" | "stop listening" | "stop reading" | "thats all" | "that is all" | "im done" | "quit" | "exit" => SpokenCommand::Stop,
        _ => return None,
    })
}

/// What you said to words read back to you before they're sent.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum SpokenYes {
    Send,
    /// Not that: say it again.
    Again,
    /// Neither, so it's what to send instead.
    Instead,
}

#[uniffi::export]
pub fn spoken_yes(said: String) -> SpokenYes {
    match heard(&said).replace(',', "").as_str() {
        "send" | "send it" | "yes" | "yes send it" | "yes send" | "yes please" | "yep" | "yeah" | "yup" | "ok" | "okay" | "ok send it" | "okay send it" | "sure" | "correct" | "thats right" | "go ahead" | "do it" => SpokenYes::Send,
        "no" | "nope" | "cancel" | "dont send" | "dont send it" | "do not send it" | "never mind" | "nevermind" | "scratch that" | "start over" | "try again" | "wait" => SpokenYes::Again,
        _ => SpokenYes::Instead,
    }
}

/// What you said to a question comes to.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum SpokenAnswer {
    /// The choices picked, by their labels.
    Picked { labels: Vec<String> },
    /// Words of your own.
    Own { text: String },
    /// It takes only its choices, and that was none of them.
    Unclear,
}

/// Your answer to `question`: a choice by its number or its name, each of several where it takes
/// them, or else your own words where it takes those.
#[uniffi::export]
pub fn spoken_answer(said: String, question: Question) -> SpokenAnswer {
    let text = said.trim().to_string();
    let labels: Vec<String> = question.options.iter().map(|o| heard(&words(&o.label))).collect();
    let pick = |indices: Vec<usize>| SpokenAnswer::Picked { labels: indices.into_iter().map(|i| question.options[i].label.clone()).collect() };
    let said = heard(&said);
    // By its name, where that's only one's: two IDs can sound alike (`words`), and a number tells
    // those apart.
    let called = |name: &str| -> Option<usize> {
        let mut found = labels.iter().enumerate().filter(|(_, l)| l.as_str() == name).map(|(i, _)| i);
        found.next().filter(|_| found.next().is_none())
    };
    let one = |part: &str| -> Option<usize> {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        if let Some(i) = called(part) {
            return Some(i);
        }
        let bare: Vec<&str> = part.split(' ').filter(|w| !matches!(*w, "the" | "option" | "number" | "choice" | "please" | "go" | "with" | "pick" | "answer")).collect();
        let bare = if bare.len() == 2 && bare[1] == "one" { &bare[..1] } else { &bare[..] };
        let bare = bare.join(" ");
        called(&bare).or_else(|| number(&bare).filter(|n| (1..=labels.len()).contains(n)).map(|n| n - 1))
    };
    if let Some(i) = one(&said) {
        return pick(vec![i]);
    }
    if question.multi_select && !labels.is_empty() {
        if matches!(said.as_str(), "all" | "all of them" | "both" | "both of them" | "everything") {
            return pick((0..labels.len()).collect());
        }
        let parts: Option<Vec<usize>> = said.replace(" and ", ",").split([',', ';']).filter(|p| !p.trim().is_empty()).map(one).collect();
        if let Some(mut found) = parts.filter(|f| f.len() > 1) {
            found.sort_unstable();
            found.dedup();
            return pick(found);
        }
        // "one three", with no pause heard between them.
        let numbers: Option<Vec<usize>> = said.split(' ').filter(|w| *w != "and").map(|w| number(w).filter(|n| (1..=labels.len()).contains(n)).map(|n| n - 1)).collect();
        if let Some(mut found) = numbers.filter(|f| f.len() > 1) {
            found.sort_unstable();
            found.dedup();
            return pick(found);
        }
    }
    if question.only_choices {
        // Its choices are all it takes, so one named among words that only lead up to it is what's
        // meant. Any others could turn it down ("I wouldn't pick Postgres").
        let padded = format!(" {} ", said.replace(',', ""));
        let named: Vec<usize> = labels.iter().enumerate().filter(|(_, l)| !l.is_empty() && padded.contains(&format!(" {l} "))).map(|(i, _)| i).collect();
        let leads = |rest: &str| rest.split_whitespace().all(|w| LEADING.contains(&w));
        return match named.as_slice() {
            [i] if leads(&padded.replacen(&format!(" {} ", labels[*i]), " ", 1)) => pick(named),
            _ => SpokenAnswer::Unclear,
        };
    }
    if text.is_empty() { SpokenAnswer::Unclear } else { SpokenAnswer::Own { text } }
}

/// The words that say a choice's name is your pick and nothing against it.
const LEADING: [&str; 32] = [
    "i", "id", "ill", "we", "lets", "let", "us", "think", "say", "guess", "want", "like", "would", "prefer", "take", "go", "pick", "choose", "use", "with", "for", "the", "option", "choice", "is", "its", "best", "please",
    "yes", "um", "uh", "definitely",
];

fn number(word: &str) -> Option<usize> {
    Some(match word {
        "one" | "first" | "won" => 1,
        "two" | "second" | "to" | "too" => 2,
        "three" | "third" => 3,
        "four" | "fourth" | "for" => 4,
        "five" | "fifth" => 5,
        "six" | "sixth" => 6,
        "seven" | "seventh" => 7,
        "eight" | "eighth" => 8,
        "nine" | "ninth" => 9,
        "ten" | "tenth" => 10,
        _ => return word.parse().ok(),
    })
}

/// Words as they compare: small letters, single spaces, and no marks, which a recognizer puts in as
/// it likes.
fn heard(s: &str) -> String {
    let kept: String = s.to_lowercase().chars().filter(|c| !matches!(c, '\'' | '’')).map(|c| if c.is_alphanumeric() || matches!(c, ',' | ';') { c } else { ' ' }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches([',', ';', ' ']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::tests::row;
    use crate::QuestionChoice;

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;

    #[test]
    fn a_bots_words_and_what_a_session_is_doing_read_as_said() {
        assert_eq!(spoken_words("**Done.** See [the PR](https://example.com/7).\n\n- one\n- two".into()), ["Done. See the PR.", "one.", "two."]);
        assert_eq!(spoken_headline("Running `npm test` {ago:1700000000000}".into()), "Running npm test.");
        assert_eq!(spoken_headline(String::new()), "");
    }

    #[test]
    fn a_reply_is_said_as_prose_with_what_only_a_screen_shows_named() {
        let text = "**Pushed:** the fix is in [the PR](https://example.com/pull/12) ✅\n\n## What changed\n\n- `src/ui/map/Tiles.tsx` keeps its tiles\n- #430 → merged and/or closed\n\n```sh\nnpm test\nnpm run build\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nSee https://example.com/x?y=1.\n\n1. Look\n2. Say yes";
        assert_eq!(spoken(text), [
            "Pushed: the fix is in the PR.",
            "What changed.",
            "Tiles.tsx keeps its tiles.",
            "number 430 to merged and/or closed.",
            "There are 2 lines of code here.",
            "There's a table here, of 1 row.",
            "See a link.",
            "1: Look.",
            "2: Say yes.",
        ]);
        assert!(spoken("---\n\n✅").is_empty());
    }

    #[test]
    fn a_path_is_said_by_its_file_and_words_with_a_slash_as_they_are() {
        assert_eq!(words("in ~/projects/atlas/README.md, then ./run.sh"), "in README.md, then run.sh");
        assert_eq!(words("3/4 of the and/or cases"), "3/4 of the and/or cases");
        assert_eq!(words("a — b · c"), "a, b, c");
    }

    #[test]
    fn one_that_paged_you_or_is_urgent_says_why_first() {
        let ahead = |kind: RaisedAs, note: &str| crate::Raised { label: if kind == RaisedAs::Paged { "Paged you" } else { "Urgent" }.into(), note: Some(note.into()), ..crate::Raised::moved(NOW - 300_000, true).as_a(kind) };
        let base = SessionRow { project: "Atlas".into(), ..row("maps", "Offline maps", Status::Working, NOW - 300_000) };
        // Its turn goes on: why it paged you, and it's left for the screen.
        let mid = SessionRow { paged_midturn: true, ahead: vec![ahead(RaisedAs::Paged, "Customers can't pay."), ahead(RaisedAs::Urgent, "Down")], ..base.clone() };
        let got = spoken_turn(mid.clone(), None, vec![item(ItemKind::Agent, "Looking.")], NOW);
        assert_eq!((got.lead.as_str(), got.pieces, got.wants), ("Offline maps, in Atlas. It paged you, 5 minutes ago.", vec!["Customers can't pay.".to_string()], SpokenWants::Look));
        assert_eq!(got.ahead, "It paged you.", "its pieces say why");
        // Where the phone may not have rung, it's said so, as its chip does.
        let tried = crate::Raised { label: "Tried to page you".into(), ..ahead(RaisedAs::Paged, "Customers can't pay.") };
        assert_eq!(spoken_turn(SessionRow { ahead: vec![tried.clone()], ..mid.clone() }, None, vec![], NOW).lead, "Offline maps, in Atlas. It tried to page you, 5 minutes ago.");
        assert_eq!(spoken_turn(SessionRow { status: Status::Unread, ahead: vec![tried], ..base.clone() }, None, vec![], NOW).ahead, "It tried to page you: Customers can't pay.");
        // With no why, what its Mac says of it.
        let tried = crate::Raised { note: None, label: "Tried to page you".into(), ..ahead(RaisedAs::Paged, "") };
        let bare = SessionRow { ahead: vec![tried], headline: "`claude` paged you · Offline maps".into(), detail: Some("Rolling back {ago:1700000000000}".into()), ..mid };
        let got = spoken_turn(bare.clone(), None, vec![], NOW);
        assert_eq!((got.ahead.as_str(), got.pieces), ("It tried to page you.", vec!["Rolling back.".to_string()]));
        assert!(spoken_turn(SessionRow { detail: None, ..bare }, None, vec![], NOW).pieces.is_empty());
        // Its turn over, it's read as any, once it's said why it goes first.
        let over = SessionRow { status: Status::Unread, ahead: vec![ahead(RaisedAs::Paged, "Customers can't pay."), ahead(RaisedAs::Urgent, "Checkout is down")], ..base };
        let got = spoken_turn(over, None, vec![item(ItemKind::Agent, "Fixed.")], NOW);
        assert_eq!((got.lead.as_str(), got.pieces, got.wants), ("Offline maps, in Atlas. It paged you: Customers can't pay. It's urgent: Checkout is down. Its turn ended, 5 minutes ago.", vec!["Fixed.".to_string()], SpokenWants::Reply));
        assert_eq!(got.ahead, "It paged you: Customers can't pay. It's urgent: Checkout is down.");
    }

    #[test]
    fn an_id_is_said_by_what_its_of() {
        assert_eq!(words("At commit 1a2b3c4d5, it passes"), "At commit, it passes");
        assert_eq!(words("Fixed in `1a2b3c4d5`."), "Fixed in a commit.");
        assert_eq!(words("waits on job-1a2b3c4d and build-20200102T030405Z"), "waits on job and build");
        assert_eq!(words("session 1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d"), "session an ID");
        for word in ["port3000", "x86_64", "GPT-6", "2026-12-23", "sha256sum", "aarch64-apple-darwin", "iPhone17Pro"] {
            assert_eq!(words(word), word);
        }
    }

    fn item(kind: ItemKind, text: &str) -> Item {
        Item { kind, text: text.into(), ..crate::tests::blank_item() }
    }

    #[test]
    fn a_finished_turn_says_its_last_reply_since_your_prompt() {
        let r = SessionRow { project: "Atlas".into(), headline: "Pushed {ago:5} to `main`".into(), ..row("a", "Offline maps", Status::Unread, NOW - 12 * 60_000) };
        let items = vec![item(ItemKind::Agent, "Old."), item(ItemKind::You, "Go"), item(ItemKind::Agent, "First."), item(ItemKind::Agent, "It works."), item(ItemKind::Tool, "npm test")];
        let got = spoken_turn(r.clone(), None, items, NOW);
        assert_eq!((got.lead.as_str(), got.pieces.as_slice(), got.wants), ("Offline maps, in Atlas. Its turn ended, 12 minutes ago.", &["It works.".to_string()][..], SpokenWants::Reply));
        // Nothing said since: its Mac's sentence for it, without a time that would be stale.
        assert_eq!(spoken_turn(r.clone(), None, vec![item(ItemKind::Agent, "Old."), item(ItemKind::You, "Go")], NOW).pieces, ["Pushed to main."]);
        // Nor since a helper's report, a PR's news or another agent's brief, which start turns too.
        for told in [ItemKind::Peer, ItemKind::Codealong, ItemKind::Note, ItemKind::Brief] {
            assert_eq!(spoken_turn(r.clone(), None, vec![item(ItemKind::Agent, "Old."), item(told, "Checks failed")], NOW).pieces, ["Pushed to main."]);
        }
    }

    #[test]
    fn an_error_that_ended_a_turn_is_said_after_the_agents_last_words() {
        let r = row("a", "Offline maps", Status::Unread, NOW);
        let error = Item { failed: true, ..item(ItemKind::Agent, "The service is overloaded.") };
        // Codex's is a note, which otherwise starts a turn.
        for error in [error.clone(), Item { kind: ItemKind::Note, ..error.clone() }] {
            let ended = spoken_turn(r.clone(), None, vec![item(ItemKind::You, "Go"), item(ItemKind::Agent, "The map loads."), item(ItemKind::Tool, "npm test"), error], NOW);
            assert_eq!((ended.lead.as_str(), ended.pieces), ("Offline maps, in App. It stopped on an error.", vec!["The map loads.".to_string(), "The service is overloaded.".into()]));
        }
        // Alone, it's what there is to say.
        assert_eq!(spoken_turn(r.clone(), None, vec![item(ItemKind::Agent, "Old."), item(ItemKind::You, "Go"), error.clone()], NOW).pieces, ["The service is overloaded."]);
        // One the agent went on from didn't end its turn.
        let on = spoken_turn(r, None, vec![item(ItemKind::You, "Go"), error, item(ItemKind::Agent, "It works.")], NOW);
        assert_eq!((on.lead.as_str(), on.pieces), ("Offline maps, in App. Its turn ended.", vec!["It works.".to_string()]));
    }

    fn question(labels: &[&str]) -> Question {
        let options = labels.iter().map(|l| QuestionChoice { label: l.to_string(), description: None, preview: None }).collect();
        Question { question: "Which store?".into(), header: None, options, multi_select: false, answered: false, picked: vec![], own: vec![], only_choices: false, required: false, hint: None, secret: false }
    }

    #[test]
    fn what_needs_your_eyes_is_named_and_left() {
        let r = row("a", "Offline maps", Status::Needs, NOW);
        let ask = |p: Pending| spoken_turn(r.clone(), Some(p), vec![], NOW);
        let call = ask(Pending { label: "Run `rm -rf build`".into(), ..crate::tests::blank_pending() });
        assert_eq!((call.lead.as_str(), call.pieces.as_slice(), call.wants), ("Offline maps, in App. It needs your approval.", &["Run rm -rf build.".to_string()][..], SpokenWants::Look));
        let asks = Pending { questions: vec![question(&["SQLite"])], ..crate::tests::blank_pending() };
        assert_eq!(ask(asks.clone()).wants, SpokenWants::Answers);
        // One its Mac can't answer from here, or that wants a password, isn't for your voice.
        assert_eq!(ask(Pending { cannot: Some("It's in a terminal".into()), ..asks }).wants, SpokenWants::Look);
        let secret = Pending { questions: vec![Question { secret: true, ..question(&[]) }], ..crate::tests::blank_pending() };
        assert_eq!(ask(secret).wants, SpokenWants::Look);
        // Nor is what its harness asks: to delete a worktree as it exits, or to stop asking.
        for harness in [Pending { exiting: true, ..crate::tests::blank_pending() }, Pending { dialog: true, ..crate::tests::blank_pending() }] {
            let asks = Pending { questions: vec![question(&["Remove worktree", "Keep it"])], label: "Exiting".into(), ..harness };
            assert_eq!((ask(asks.clone()).wants, ask(asks).pieces), (SpokenWants::Look, vec!["Exiting.".to_string()]));
        }
    }

    #[test]
    fn a_review_says_its_words_and_verdict_and_how_many_comments() {
        let review = |json: &str| spoken(&format!("The retry never stops.\n\n```review-comments\n{json}\n```\n\nVerdict: request changes"));
        let one = r#"{"path": "src/retry.rs", "line": 42, "body": "It loops. Cap it."}"#;
        assert_eq!(review(&format!("[{one}, {one}]")), ["The retry never stops.", "There are 2 comments on the code here.", "Verdict: request changes."]);
        assert_eq!(review(&format!("[{one}]"))[1], "There's a comment on the code here.");
        assert_eq!(review("[]")[1], "It has no comments on the code.");
    }

    #[test]
    fn cards_never_closed_dont_nest_without_end() {
        let said = spoken(&(":::note\n".repeat(50_000) + "Hi"));
        assert!(said.len() < 10, "{}", said.len());
    }

    #[test]
    fn a_question_is_asked_with_its_choices_by_number() {
        let mut q = question(&["SQLite", "Postgres"]);
        q.options[1].description = Some("On its **own** server".into());
        assert_eq!(spoken_question(q.clone()), ["Which store?", "1: SQLite.", "2: Postgres. On its own server."]);
        assert_eq!(spoken_question(Question { multi_select: true, ..q }).last().unwrap(), "You can pick more than one.");
    }

    #[test]
    fn only_words_that_are_nothing_else_are_commands() {
        let is = |s: &str| spoken_command(s.into());
        assert_eq!(is("Next."), Some(SpokenCommand::Next));
        assert_eq!(is("Say that again?"), Some(SpokenCommand::Repeat));
        assert_eq!(is("Tell me more"), Some(SpokenCommand::More));
        assert_eq!(is("That’s all."), Some(SpokenCommand::Stop));
        assert_eq!(is("Open it"), Some(SpokenCommand::Open));
        for told in ["Next, add tests", "Continue", "Go ahead", "Yes", "Done", "Stop using SQLite", ""] {
            assert_eq!(is(told), None, "{told}");
        }
    }

    #[test]
    fn words_read_back_go_only_when_you_say_so() {
        for yes in ["Send it.", "Yes, send it.", "Okay", "Go ahead"] {
            assert_eq!(spoken_yes(yes.into()), SpokenYes::Send, "{yes}");
        }
        assert_eq!(spoken_yes("Don't send.".into()), SpokenYes::Again);
        assert_eq!(spoken_yes("Add tests too".into()), SpokenYes::Instead);
    }

    #[test]
    fn a_choice_is_picked_by_number_or_name_and_anything_else_is_your_own_words() {
        let q = question(&["SQLite", "Postgres", "Neither one"]);
        let picked = |ls: &[&str]| SpokenAnswer::Picked { labels: ls.iter().map(|l| l.to_string()).collect() };
        let say = |s: &str| spoken_answer(s.into(), q.clone());
        for two in ["Two.", "2", "The second one", "Option two", "number 2 please", "postgres"] {
            assert_eq!(say(two), picked(&["Postgres"]), "{two}");
        }
        assert_eq!(say("neither one"), picked(&["Neither one"]));
        assert_eq!(say("Postgres, but keep SQLite for tests"), SpokenAnswer::Own { text: "Postgres, but keep SQLite for tests".into() });
        assert_eq!(say("four"), SpokenAnswer::Own { text: "four".into() });
        let only = Question { only_choices: true, ..q.clone() };
        assert_eq!(spoken_answer("I think postgres is best".into(), only.clone()), picked(&["Postgres"]));
        for unclear in ["postgres or sqlite", "Don't use Postgres", "not postgres", "anything but Postgres", "I wouldn't pick Postgres", "Postgres is wrong"] {
            assert_eq!(spoken_answer(unclear.into(), only.clone()), SpokenAnswer::Unclear, "{unclear}");
        }
        // Two that sound alike are told apart by number alone.
        let alike = question(&["deploy-1a2b3c4d", "deploy-5e6f7a8b"]);
        assert_eq!(spoken_answer("deploy".into(), Question { only_choices: true, ..alike.clone() }), SpokenAnswer::Unclear);
        assert_eq!(spoken_answer("two".into(), alike), picked(&["deploy-5e6f7a8b"]));
        assert_eq!(spoken_answer("four".into(), only), SpokenAnswer::Unclear);
        let many = Question { multi_select: true, ..q };
        assert_eq!(spoken_answer("One and three".into(), many.clone()), picked(&["SQLite", "Neither one"]));
        assert_eq!(spoken_answer("postgres, sqlite".into(), many.clone()), picked(&["SQLite", "Postgres"]));
        assert_eq!(spoken_answer("one two".into(), many), picked(&["SQLite", "Postgres"]));
    }
}
