//! What's said aloud of a session that waits on you, which the Watch app reads out and shows
//! (`WristDesk.swift`). A reply is written to be read, so its prose is said, and what only makes sense
//! on a screen (code, a table, a picture) is named and passed over.

use crate::md::{self, MdBlock};
use crate::{Item, ItemKind, Pending, RaisedAs, SessionRow, Status};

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
    /// Answers to its questions.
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
    // Its bot asked you something and works on: what it asks is answered in its page, by its card.
    if row.asked_midturn {
        let how = "It asks you something";
        return SpokenTurn { lead: format!("{title}{place}. {how}{waited}."), ahead: format!("{how}."), pieces: row.list_detail.as_deref().map(spoken).unwrap_or_default(), wants: SpokenWants::Look };
    }
    // Why it goes ahead of the rest is why you'd hear it now.
    let ahead = row.ahead.iter().filter(|a| matches!(a.kind, RaisedAs::Paged | RaisedAs::Urgent)).map(|a| {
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
        MdBlock::Asked { questions, .. } => out.push(format!("It has {} {} for you.", questions.len(), if questions.len() == 1 { "question" } else { "questions" })),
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
    use crate::{Question, QuestionChoice};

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
        // A bot's question, open while it works on, is for its card on the screen.
        let asks = SessionRow { asked_midturn: true, list_detail: Some("2 questions \u{b7} Storage".into()), ..base.clone() };
        let said = spoken_turn(asks, None, Vec::new(), NOW);
        assert!(said.lead.contains("It asks you something"), "{}", said.lead);
        assert_eq!((said.ahead.as_str(), said.pieces.len(), said.wants), ("It asks you something.", 1, SpokenWants::Look));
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
}
