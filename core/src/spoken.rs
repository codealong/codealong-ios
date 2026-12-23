//! Going through Queue hands-free: what's said aloud of a session that waits on you, and what your
//! words back come to. A reply is written to be read, so its prose is said, and what only makes
//! sense on a screen (code, a table, a picture) is named and passed over. Your words are a command
//! only where they're nothing but one ("next"), since everything else is what the session is told.

use crate::md::{self, MdBlock};
use crate::{Item, ItemKind, Pending, Question, SessionRow, Status};

/// What a session that waits on you comes to aloud.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SpokenTurn {
    /// Which it is, and how it waits: "Offline maps, in Atlas. It needs you, for 12 minutes."
    pub lead: String,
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
    let place = if row.project.is_empty() || row.project == "Elsewhere" { String::new() } else { format!(", in {}", row.project) };
    let waited = waited(now - crate::status_at(&row));
    let how = match (&pending, row.status) {
        (Some(p), _) if !p.questions.is_empty() => "It has a question for you",
        (Some(_), _) => "It needs your approval",
        (None, Status::Error) => "It stopped on an error",
        (None, Status::Needs) => "It needs you",
        _ => "Its turn ended",
    };
    let lead = format!("{}{place}. {how}{waited}.", ended_off(&words(&row.title)));
    let Some(pending) = pending else {
        let said = last_reply(&items).map(spoken).filter(|p| !p.is_empty()).unwrap_or_else(|| spoken(&times_out(&row.headline)));
        return SpokenTurn { lead, pieces: said, wants: SpokenWants::Reply };
    };
    // What its harness itself asks (whether to delete the worktree it leaves, whether to stop asking
    // before it runs things) is a decision to look at, and not in its agent's words.
    if !pending.questions.is_empty() && pending.cannot.is_none() && !pending.exiting && !pending.dialog && !pending.questions.iter().any(|q| q.secret) {
        // What it said as it asked is what the questions are about, where it's a form's own words.
        return SpokenTurn { lead, pieces: pending.says.as_deref().map(spoken).unwrap_or_default(), wants: SpokenWants::Answers };
    }
    SpokenTurn { lead, pieces: vec![sentence(&words(&pending.label))], wants: SpokenWants::Look }
}

/// The agent's last words, since what it was last told: a turn can end on a call it made after
/// them, and one that said nothing since says nothing here.
fn last_reply(items: &[Item]) -> Option<&str> {
    items.iter().rev().take_while(|i| !matches!(i.kind, ItemKind::You | ItemKind::Answers)).find(|i| i.kind == ItemKind::Agent && !i.text.trim().is_empty()).map(|i| i.text.as_str())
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
        let core = word.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '/' | '~' | '.' | '#' | '_' | '-'));
        let tail = &word[word.rfind(core).map_or(word.len(), |at| at + core.len())..];
        let said = if core.starts_with("http://") || core.starts_with("https://") {
            "a link".to_string()
        } else if let Some(n) = core.strip_prefix('#').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            format!("number {n}")
        } else if is_path(core) {
            core.trim_end_matches('/').rsplit('/').next().unwrap_or(core).to_string()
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
    let one = |part: &str| -> Option<usize> {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        if let Some(i) = labels.iter().position(|l| l == part) {
            return Some(i);
        }
        let bare: Vec<&str> = part.split(' ').filter(|w| !matches!(*w, "the" | "option" | "number" | "choice" | "please" | "go" | "with" | "pick" | "answer")).collect();
        let bare = if bare.len() == 2 && bare[1] == "one" { &bare[..1] } else { &bare[..] };
        let bare = bare.join(" ");
        labels.iter().position(|l| *l == bare).or_else(|| number(&bare).filter(|n| (1..=labels.len()).contains(n)).map(|n| n - 1))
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
        // Its choices are all it takes, so one named among other words is what's meant, if it's
        // the only one, and those don't turn it down ("don't remove it").
        if said.split([' ', ',']).any(|w| matches!(w, "not" | "dont" | "no" | "never" | "without" | "except" | "neither" | "nor" | "isnt" | "wont" | "cant" | "but")) {
            return SpokenAnswer::Unclear;
        }
        let padded = format!(" {said} ");
        let named: Vec<usize> = labels.iter().enumerate().filter(|(_, l)| !l.is_empty() && padded.contains(&format!(" {l} "))).map(|(i, _)| i).collect();
        return if named.len() == 1 { pick(named) } else { SpokenAnswer::Unclear };
    }
    if text.is_empty() { SpokenAnswer::Unclear } else { SpokenAnswer::Own { text } }
}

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
        assert_eq!(spoken_turn(r, None, vec![item(ItemKind::Agent, "Old."), item(ItemKind::You, "Go")], NOW).pieces, ["Pushed to main."]);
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
        for unclear in ["postgres or sqlite", "Don't use Postgres", "not postgres", "anything but Postgres"] {
            assert_eq!(spoken_answer(unclear.into(), only.clone()), SpokenAnswer::Unclear, "{unclear}");
        }
        assert_eq!(spoken_answer("four".into(), only), SpokenAnswer::Unclear);
        let many = Question { multi_select: true, ..q };
        assert_eq!(spoken_answer("One and three".into(), many.clone()), picked(&["SQLite", "Neither one"]));
        assert_eq!(spoken_answer("postgres, sqlite".into(), many.clone()), picked(&["SQLite", "Postgres"]));
        assert_eq!(spoken_answer("one two".into(), many), picked(&["SQLite", "Postgres"]));
    }
}
