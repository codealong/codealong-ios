//! Whether a conversation's record has the messages sent from here, so its page shows each once:
//! as sent until it's read back, then where the record has it (the Mac's inRecord.ts).
//!
//! A message is looked for by what it says, then, as a record can write its words another way (a
//! long paste cut short, a file by another path), by when it was sent alone. A step of the record
//! is one message's for good (`Thread::claimed`): by time alone, a prompt that had waited in the
//! queue was taken for the next one waiting there, which then showed nowhere from when it left
//! the queue until its own was read.
//!
//! One the record will never have (a command its harness keeps nothing of) goes once the agent has
//! gone on past it: a step of the agent's from well after its session took it, with no sign of it.

use std::collections::HashSet;

use codealong_peer::api::{self, BotEntry, BotEntryKind};

use crate::live::words_of;
use crate::{from_codealong, AnswerLine, Question, QuestionAnswer};

/// What a message sent from here was to its session.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentAs {
    /// A message, which its record has as a prompt.
    Prompt,
    /// The words of a No, or words written in place of picking an answer: a prompt there, or the
    /// answer a session Codealong runs keeps (acp/forms.rs `Form::saying`).
    Words,
    /// What you picked for its questions (`SentAt::picked`), which its record has as your answers, or,
    /// where Codex's agent asked without waiting on you, as a prompt that says them (`says_picked`).
    Picks,
}

/// A message sent from here, by when it went (this phone's clock), and what it said, which tells
/// whether its Mac records it as Codealong's message (`from_codealong`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SentAt {
    pub id: String,
    pub at: i64,
    pub text: String,
    pub sent_as: SentAs,
    /// What you answered each question with, where it was those (`SentAs::Picks`).
    pub picked: Vec<AnswerLine>,
    /// When its session took it, where that's known: as it went, for one that began a turn or
    /// answered what it waited on, or when it left what its harness holds. One the agent goes on
    /// past from then is let go (`read_back`).
    pub taken_at: Option<i64>,
    /// Its harness says only that it holds something from since this went (Antigravity's terminal
    /// UI), which may be a later one: this is looked for by its words alone.
    pub maybe_held: bool,
}

/// A prompt a little before the send still counts as it: the Mac's clock may be behind this one's.
const SLACK_MS: i64 = 3_000;
/// How long after its session took a message a step of the agent's says it went on past it (the
/// Mac's aheadModel.ts `TAKEN_MS`).
const TAKEN_MS: i64 = 5_000;
const MINUTE_MS: i64 = 60_000;
/// How much of a long message has to be the same where the rest of it isn't: its record cut it, or
/// has more around it.
const LONG: usize = 40;

/// Which step of its record an item is, for good.
pub(crate) type Place = (u64, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Prompt,
    Codealong,
    /// Your answers to questions.
    Answers,
    Agent,
}

/// A step of a record a message of yours could be, or that shows the agent went on past it.
struct Step<'a> {
    place: Place,
    at: i64,
    kind: Kind,
    /// What it says: each answer, of answers to several questions.
    says: Vec<&'a str>,
}

impl Step<'_> {
    fn of(i: &api::Item) -> Option<Step<'_>> {
        let kind = match i.kind.as_str() {
            // Another session's message, as a session that took yours as one may record it, or the
            // note Macs before 2026-10-14 sent of it.
            "you" | "peer" => Kind::Prompt,
            "note" if i.text.starts_with("From another session") => Kind::Prompt,
            "codealong" => Kind::Codealong,
            "result" if !i.answers.is_empty() => Kind::Answers,
            "agent" | "tool" => Kind::Agent,
            _ => return None,
        };
        let says = if kind == Kind::Answers { i.answers.values().flatten().map(String::as_str).collect() } else { vec![i.text.as_str()] };
        Some(Step { place: (i.cursor, i.n), at: i.at, kind, says })
    }

    /// A step of a bot's conversation: what you wrote, but for your answers to its asks, and the
    /// replies that end its turns, which what it says along one (`along`) doesn't.
    fn of_bot(e: &BotEntry) -> Option<Step<'_>> {
        let kind = match e.kind {
            BotEntryKind::You if e.reply_to.is_none() => Kind::Prompt,
            BotEntryKind::Reply if e.along.is_none() => Kind::Agent,
            _ => return None,
        };
        Some(Step { place: (e.at.try_into().ok()?, 0), at: e.at, kind, says: vec![&e.text] })
    }

    /// Whether it could be `s`; `ours`: its Mac records `s` as Codealong's (one of Codealong's own
    /// that its harness held, sent into the turn with Send now); `worded`: by what it says.
    fn could_be(&self, s: &SentAt, ours: bool, worded: bool) -> bool {
        let prompt = self.kind == if ours { Kind::Codealong } else { Kind::Prompt };
        match s.sent_as {
            SentAs::Picks => self.kind == Kind::Answers || (worded && prompt),
            SentAs::Words => prompt || (worded && self.kind == Kind::Answers),
            SentAs::Prompt => prompt,
        }
    }

    /// Whether it says what `s` did. Your answers in the record are the ones you picked, whatever
    /// they say.
    fn says(&self, s: &SentAt) -> bool {
        match s.sent_as {
            SentAs::Picks => self.kind == Kind::Answers || self.says.iter().any(|x| says_picked(&s.picked, x)),
            SentAs::Words | SentAs::Prompt => self.says.iter().any(|x| says_same(&s.text, x)),
        }
    }

    /// Whether it's from when `s` was sent, or since: one its record gives only the minute of
    /// (Cursor's command line) is by that, where it says what was sent (`worded`).
    fn since(&self, s: &SentAt, worded: bool) -> bool {
        self.at >= s.at - SLACK_MS || (worded && self.at > 0 && self.at == s.at.div_euclid(MINUTE_MS) * MINUTE_MS)
    }
}

/// The messages of `sends` a record has, each with which of its steps it is, or none for one the
/// agent went on past. Each is looked for from about when it was sent, in the order they were, by
/// what it says first, then by when it was sent alone. `claimed`: the steps that are other
/// messages' already. `header`: its Mac reads the line Codealong's messages start with now.
pub(crate) fn read_back(sends: Vec<SentAt>, items: &[api::Item], claimed: &HashSet<Place>, header: bool) -> Vec<(String, Option<Place>)> {
    read_back_in(sends, || items.iter().filter_map(Step::of).collect(), claimed, header, &[true, false])
}

/// Which of `sends`, written to a bot's session, the bot's conversation has (the Mac's inRecord.ts
/// `inBotConversation`): its Mac notes them there in the words they were sent in, so only by those.
pub(crate) fn read_back_by_bot(sends: Vec<SentAt>, entries: &[BotEntry], claimed: &HashSet<Place>) -> Vec<(String, Option<Place>)> {
    read_back_in(sends, || entries.iter().filter_map(Step::of_bot).collect(), claimed, true, &[true])
}

/// `read_back` among `steps`, by what each says (`worded`), and by when it was sent alone.
fn read_back_in<'a>(mut sends: Vec<SentAt>, steps: impl FnOnce() -> Vec<Step<'a>>, claimed: &HashSet<Place>, header: bool, worded: &[bool]) -> Vec<(String, Option<Place>)> {
    if sends.is_empty() {
        return Vec::new();
    }
    let steps = steps();
    sends.sort_by_key(|s| s.at);
    let mut used: HashSet<Place> = HashSet::new();
    let mut found: Vec<Option<Option<Place>>> = vec![None; sends.len()];
    for &worded in worded {
        for (s, found) in sends.iter().zip(found.iter_mut()) {
            if found.is_some() || (!worded && s.maybe_held) {
                continue;
            }
            let ours = s.sent_as != SentAs::Picks && from_codealong(&s.text, header);
            let step = steps.iter().find(|step| {
                step.could_be(s, ours, worded)
                    && step.since(s, worded)
                    && !used.contains(&step.place)
                    && !claimed.contains(&step.place)
                    && (!worded || step.says(s))
            });
            if let Some(step) = step {
                used.insert(step.place);
                *found = Some(Some(step.place));
            }
        }
    }
    for (s, found) in sends.iter().zip(found.iter_mut()) {
        let past = |taken: i64| steps.iter().any(|step| step.kind == Kind::Agent && step.at > taken + TAKEN_MS);
        if found.is_none() && !s.maybe_held && s.taken_at.is_some_and(past) {
            *found = Some(None);
        }
    }
    sends.into_iter().zip(found).filter_map(|(s, found)| Some((s.id, found?))).collect()
}

/// Whether a step says what was sent.
fn says_same(sent: &str, step: &str) -> bool {
    let ((a, _), (b, stands)) = (plain(sent), plain(step));
    // Only pictures, or only what stands for a paste.
    if a.is_empty() || b.is_empty() {
        return a == b || (b.is_empty() && stands);
    }
    if a == b {
        return true;
    }
    // Codealong's own comes with its line first, which its record's leaves out, and a Mac before
    // 2026-10-14 says who a message is from ahead of it.
    let ends = |whole: &str, end: &str| whole.strip_suffix(end).is_some_and(|before| before.ends_with(' '));
    if ends(&a, &b) || ends(&b, &a) {
        return true;
    }
    let start = |s: &str| -> Option<String> {
        let first: String = s.chars().take(LONG).collect();
        (first.chars().count() == LONG).then_some(first)
    };
    start(&a).is_some_and(|first| Some(first) == start(&b))
}

/// How much of a question Codex repeats with its answer (the main repo's codex/aside.rs
/// `QUESTION_BYTES`).
const QUESTION_BYTES: usize = 512;

/// Whether a prompt is the answers you picked (the Mac's inRecord.ts `saysPicked`): Codex has them as
/// your next message where its agent asked without waiting on you, each question quoted with its
/// answer under it (codex/aside.rs `reply`, `shown`). Word for word, since the same question can have
/// been answered otherwise, and can have the other answer in it.
fn says_picked(picked: &[AnswerLine], step: &str) -> bool {
    let quoted: Vec<String> = picked.iter().map(|a| format!("> {}\n\n{}", &a.question[..a.question.floor_char_boundary(a.question.len().min(QUESTION_BYTES))], a.answer)).collect();
    !quoted.is_empty() && words_of(&quoted.join("\n\n")) == words_of(step)
}

/// Words as both a box and a record would have them: without the pictures and files named in them
/// or what stands for a paste, which each writes its own way, nor the mark that leads a command.
/// With whether something stood for a paste, a picture or words cut short.
fn plain(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len());
    let (mut rest, mut stands) = (text, false);
    while let Some(c) = rest.chars().next() {
        if c == '[' || (c == '!' && rest[1..].starts_with('[')) {
            if let Some(len) = placeholder(rest) {
                stands = true;
                out.push(' ');
                rest = &rest[len..];
                continue;
            }
            if let Some(len) = linked(rest) {
                out.push(' ');
                rest = &rest[len..];
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    let words = words_of(&out);
    let bare = match words.strip_prefix(['/', '$']) {
        Some(bare) => bare,
        None => words.strip_prefix('!').map_or(words.as_str(), str::trim_start),
    };
    (bare.to_string(), stands)
}

/// How long a link or a picture at the start of `s` is (`[words](target)`, `![words](target)`).
fn linked(s: &str) -> Option<usize> {
    let open = s.find('[')? + 1;
    let words = open + s[open..].find(']')?;
    let target = s[words + 1..].strip_prefix('(')?;
    Some(words + 2 + target.find(')')? + 1)
}

/// How long what stands for a paste, a picture or words cut short at the start of `s` is
/// (`[Pasted text #1 +30 lines]`, `[Image #2]`, `[...Truncated text #1 +90 lines...]`).
fn placeholder(s: &str) -> Option<usize> {
    let named = ["[Pasted text #", "[Image #", "[...Truncated text #"].iter().any(|n| s.starts_with(n));
    named.then(|| s.find(']').map(|at| at + 1)).flatten()
}

/// What you've just answered a session's questions, as its conversation shows it until the record
/// has it (`answer_lines`, as the record's are): a line for each question answered.
#[uniffi::export]
pub fn given_answers(questions: Vec<Question>, answers: Vec<QuestionAnswer>) -> Vec<AnswerLine> {
    answers
        .into_iter()
        .filter_map(|a| {
            let picks: Vec<&str> = a.picks.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
            // One that takes a single answer goes with the first alone (`answers_json`).
            let answer = if a.multi_select { picks.join(", ") } else { picks.first()?.to_string() };
            let header = questions.iter().find(|q| q.question == a.question).and_then(|q| q.header.clone()).filter(|h| !h.trim().is_empty());
            (!answer.is_empty()).then_some(AnswerLine { question: a.question, header, answer })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::bots::BotAlong;

    const NOW: i64 = 1_790_200_000_000;

    fn send(id: &str, at: i64, text: &str) -> SentAt {
        SentAt { id: id.into(), at, text: text.into(), sent_as: SentAs::Prompt, picked: vec![], taken_at: None, maybe_held: false }
    }

    fn said(kind: &str, at: i64, text: &str) -> api::Item {
        serde_json::from_value(serde_json::json!({ "at": at, "kind": kind, "text": text, "cursor": at, "n": 0 })).unwrap()
    }

    fn answers(at: i64, says: &str) -> api::Item {
        api::Item { answers: [("What should I change?".to_string(), vec![says.to_string()])].into(), ..said("result", at, "") }
    }

    fn found(sends: Vec<SentAt>, items: &[api::Item]) -> Vec<(String, Option<Place>)> {
        read_back(sends, items, &HashSet::new(), true)
    }

    fn ids(sends: Vec<SentAt>, items: &[api::Item]) -> Vec<String> {
        found(sends, items).into_iter().map(|(id, _)| id).collect()
    }

    fn at(id: &str, place: i64) -> (String, Option<Place>) {
        (id.into(), Some((place as u64, 0)))
    }

    #[test]
    fn a_message_is_found_by_what_it_says_before_when_it_went() {
        let items = [said("you", NOW + 100, "Typed in its terminal meanwhile"), said("you", NOW + 200, "Fix the build")];
        assert_eq!(found(vec![send("a", NOW, "Fix the build")], &items), [at("a", NOW + 200)]);
        // By when alone where the record words it another way.
        assert_eq!(found(vec![send("a", NOW, "Quite other words")], &items), [at("a", NOW + 100)]);
        // Not one from before it went.
        assert!(found(vec![send("a", NOW + 60_000, "Fix the build")], &items).is_empty());
        for (kind, text) in [("peer", "Also the docs"), ("note", "From another session: Also the docs")] {
            assert_eq!(ids(vec![send("b", NOW, "Also the docs")], &[said(kind, NOW + 500, text)]), ["b"]);
        }
    }

    /// Two wait in the queue. The first goes in at a minute; once it's read back, its step is its
    /// own, so the second, out of the queue, goes on showing until its own is read.
    #[test]
    fn a_step_is_one_messages_for_good() {
        let first = said("you", NOW + 60_000, "Fix the build");
        let read = found(vec![send("first", NOW, "Fix the build")], std::slice::from_ref(&first));
        let claimed: HashSet<Place> = read.iter().filter_map(|(_, at)| *at).collect();
        let second = || vec![send("second", NOW + 2_000, "Then the docs")];
        assert!(read_back(second(), std::slice::from_ref(&first), &claimed, true).is_empty());
        let items = [first, said("you", NOW + 120_000, "Then the docs")];
        assert_eq!(read_back(second(), &items, &claimed, true), [at("second", NOW + 120_000)]);
        // One that says the same as another already read back isn't it either.
        assert!(read_back(vec![send("again", NOW, "Fix the build")], &items[..1], &claimed, true).is_empty());
    }

    #[test]
    fn one_the_record_never_has_goes_once_the_agent_went_on_past_it() {
        let compact = SentAt { taken_at: Some(NOW + 1_000), ..send("a", NOW, "/compact") };
        assert!(found(vec![compact.clone()], &[said("agent", NOW + 4_000, "x")]).is_empty());
        assert_eq!(found(vec![compact], &[said("agent", NOW + 4_000, "x"), said("tool", NOW + 9_000, "x")]), [("a".to_string(), None)]);
        // One its session isn't known to have taken waits, whatever the agent does meanwhile.
        assert!(found(vec![send("a", NOW, "Also the docs")], &[said("tool", NOW + 90_000, "x")]).is_empty());
    }

    /// What you wrote to a bot's session is in the bot's conversation once its Mac notes it there, in
    /// the same words: not one that says something else, an answer to an ask, nor one that's another
    /// message's. What the bot says along a turn doesn't say it went on past one; its reply does.
    #[test]
    fn what_was_written_to_a_bots_session_is_found_in_the_bots_conversation() {
        let entry = |kind: BotEntryKind, at: i64, text: &str| BotEntry { kind, at, text: text.into(), ..BotEntry::default() };
        let none = HashSet::new();
        let sent = || vec![send("a", NOW, "Ring me once")];
        let noted = entry(BotEntryKind::You, NOW + 300, "Ring me once");
        assert_eq!(read_back_by_bot(sent(), std::slice::from_ref(&noted), &none), [at("a", NOW + 300)]);
        assert!(read_back_by_bot(sent(), &[entry(BotEntryKind::You, NOW + 300, "Typed on its Mac")], &none).is_empty());
        assert!(read_back_by_bot(sent(), &[BotEntry { reply_to: Some("ask-1".into()), ..noted.clone() }], &none).is_empty());
        assert!(read_back_by_bot(sent(), std::slice::from_ref(&noted), &[((NOW + 300) as u64, 0)].into()).is_empty());
        let taken = || vec![SentAt { taken_at: Some(NOW), ..send("a", NOW, "Ring me once") }];
        let reply = entry(BotEntryKind::Reply, NOW + 60_000, "On it.");
        assert!(read_back_by_bot(taken(), &[BotEntry { along: Some(BotAlong::Update), ..reply.clone() }], &none).is_empty());
        assert_eq!(read_back_by_bot(taken(), &[reply], &none), [("a".to_string(), None)]);
    }

    #[test]
    fn answers_are_found_as_answers_and_a_nos_words_as_either() {
        let picks = SentAt { sent_as: SentAs::Picks, ..send("p", NOW, "") };
        assert!(found(vec![picks.clone()], &[said("you", NOW + 500, "West"), said("result", NOW + 600, "")]).is_empty());
        assert_eq!(found(vec![picks], &[said("you", NOW + 500, "West"), answers(NOW + 800, "West")]), [at("p", NOW + 800)]);
        let words = || vec![SentAt { sent_as: SentAs::Words, ..send("w", NOW, "Use staging") }];
        assert_eq!(ids(words(), &[said("you", NOW + 500, "Use staging")]), ["w"]);
        assert_eq!(ids(words(), &[answers(NOW + 500, "Use staging")]), ["w"]);
        // Answers given otherwise aren't it, nor is it theirs by when it was sent.
        assert!(ids(words(), &[answers(NOW + 500, "Phone only")]).is_empty());
        // A prompt that says what an answer says is another message.
        assert!(ids(vec![send("s", NOW, "Use staging")], &[answers(NOW + 500, "Use staging")]).is_empty());
    }

    #[test]
    fn answers_to_what_codex_asked_without_waiting_are_found_as_the_prompt_that_quotes_them() {
        let picks = |answers: &[(&str, &str)]| {
            let picked = answers.iter().map(|(q, a)| AnswerLine { question: q.to_string(), header: None, answer: a.to_string() }).collect();
            vec![SentAt { sent_as: SentAs::Picks, picked, ..send("p", NOW, "") }]
        };
        // As the main repo's codex/aside.rs `shown` words them, a question of two lines on one.
        let two = || picks(&[("Which color?", "Blue"), ("Anything else?\nSay so.", "Ship it today")]);
        let shown = said("you", NOW + 500, "> Which color?\n\nBlue\n\n> Anything else? Say so.\n\nShip it today");
        assert_eq!(found(two(), std::slice::from_ref(&shown)), [at("p", NOW + 500)]);
        // Codex cuts a long question, between letters.
        for long in ["Which of these should go first? ".repeat(40), "Où déployer d’abord ? ".repeat(40)] {
            let cut = &long[..long.floor_char_boundary(512)];
            let shown = |answer: &str| said("you", NOW + 500, &format!("> {cut}\n\n{answer}"));
            assert_eq!(ids(picks(&[(long.trim(), "Docs")]), &[shown("Docs")]), ["p"]);
            assert!(ids(picks(&[(long.trim(), "Docs")]), &[shown("Tests")]).is_empty());
        }
        // Nor the other answer to a question that has both in it, nor answers the other way round.
        let first = "Should we ship the Docs update or the Tests update first?";
        assert!(ids(picks(&[(first, "Docs")]), &[said("you", NOW + 500, &format!("> {first}\n\nTests"))]).is_empty());
        assert!(ids(picks(&[(first, "Docs"), ("And then?", "Tests")]), &[said("you", NOW + 500, &format!("> {first}\n\nTests\n\n> And then?\n\nDocs"))]).is_empty());
        // Not another answer, a prompt that only says the same, nor an answer from before.
        let blue = || picks(&[("Which color?", "Blue")]);
        assert!(ids(blue(), &[said("you", NOW + 500, "> Which color?\n\nRed"), said("you", NOW + 600, "Blue")]).is_empty());
        assert!(ids(blue(), &[said("you", NOW - 60_000, "> Which color?\n\nBlue")]).is_empty());
    }

    #[test]
    fn a_prompt_its_record_gives_only_the_minute_of_is_found_by_its_words() {
        let minute = NOW.div_euclid(MINUTE_MS) * MINUTE_MS;
        let sent = || vec![send("a", minute + 30_000, "Fix the build")];
        assert_eq!(ids(sent(), &[said("you", minute, "Fix the build")]), ["a"]);
        assert!(ids(sent(), &[said("you", minute, "Then the docs")]).is_empty());
        assert!(ids(sent(), &[said("you", minute - MINUTE_MS, "Fix the build")]).is_empty());
    }

    /// Antigravity's terminal says only when the latest it holds came: one sent before that, which
    /// the session has, is found by its words, and never by when it went.
    #[test]
    fn one_that_may_be_held_is_found_by_its_words_alone() {
        let sent = || vec![SentAt { maybe_held: true, taken_at: Some(NOW), ..send("a", NOW, "Fix the build") }];
        assert_eq!(ids(sent(), &[said("you", NOW + 100, "Fix the build")]), ["a"]);
        assert!(ids(sent(), &[said("you", NOW + 100, "Then the docs"), said("agent", NOW + 60_000, "x")]).is_empty());
    }

    #[test]
    fn words_are_the_same_whatever_their_record_did_with_them() {
        assert!(says_same("Fix  the build\n\nthen the docs ", "Fix the build\nthen the docs"));
        assert!(says_same("Look at this\n\n![shot.png](images/a.png)", "Look at this ![image](images/b.png)"));
        assert!(says_same("![shot.png](images/a.png)", "![image](images/b.png)"));
        assert!(says_same("$review the PR", "/review the PR"));
        assert!(says_same("!npm test", "! npm test"));
        let long = "Please go through every one of the failing checks and say";
        assert!(says_same(&format!("{long} what each needs"), &format!("{long} [...Truncated text #1 +90 lines...]")));
        assert!(says_same("a long log pasted in", "[Pasted text #1 +30 lines]"));
        // Codealong's line first, which its record leaves out.
        assert!(says_same("[Codealong \u{b7} PR news \u{b7} not from your user; reply here]\nken approved it.", "ken approved it."));
        assert!(!says_same("Yes", "Yes, and the docs"));
        assert!(!says_same("go", "good"));
        assert!(!says_same("![shot.png](images/a.png)", "Fix the build"));
        assert!(!says_same("Fix the build", ""));
        // Cut between letters, not bytes.
        assert!(!says_same("é[", "é]") && says_same("日本語のテストを追加してください", "日本語のテストを追加してください"));
    }

    #[test]
    fn what_you_answered_shows_as_its_record_will() {
        let q = |question: &str, header: Option<&str>| Question { question: question.into(), header: header.map(String::from), options: vec![], multi_select: false, answered: false, picked: vec![], own: vec![], only_choices: false, required: false, hint: None, secret: false };
        let a = |question: &str, picks: &[&str], multi_select: bool| QuestionAnswer { question: question.into(), picks: picks.iter().map(|p| p.to_string()).collect(), multi_select };
        let lines = given_answers(vec![q("Which region?", Some("Region")), q("And what else?", None), q("Skipped?", None)], vec![a("Which region?", &["West", "East"], false), a("And what else?", &["Docs", " Tests "], true), a("Skipped?", &[" "], false)]);
        assert_eq!(lines, [
            AnswerLine { question: "Which region?".into(), header: Some("Region".into()), answer: "West".into() },
            AnswerLine { question: "And what else?".into(), header: None, answer: "Docs, Tests".into() },
        ]);
    }
}
