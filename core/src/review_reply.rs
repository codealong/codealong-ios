//! A review as an agent writes one for Codealong (the main repo's `src/reviewReply.ts`, since
//! 0.61): what it makes of the PR, its comments on lines in a `review-comments` block of JSON, and
//! its verdict on the last line. Its Mac's engine reads it to post the review or hand it back; in
//! the reviewer's own conversation it's drawn as the review it is (`MdBlock::Review`), not as the
//! JSON it was asked for.

use crate::md::{self, MdPart};

/// The language its block of comments names on its fence.
pub(crate) const FENCE: &str = "review-comments";

/// The language its block of what the PR asks you names on its fence (autoreview/questions.rs, since
/// 0.66), which its Mac takes out of the review for you alone (asked.rs).
pub(crate) const QUESTIONS_FENCE: &str = "questions-for-you";

/// A question of such a block, and the answer its reviewer would pick.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SuggestedAnswer {
    pub question: Vec<MdPart>,
    pub answer: Option<String>,
}

/// The questions in a `questions-for-you` block (reviewReply.ts `questionsIn`); None when it doesn't
/// read, so it shows as written.
pub(crate) fn questions_in(json: &str) -> Option<Vec<SuggestedAnswer>> {
    let items: serde_json::Value = serde_json::from_str(json).ok()?;
    let said = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_str()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    items
        .as_array()?
        .iter()
        .map(|it| {
            let picked = it.get("options").and_then(|o| o.as_array()).and_then(|o| o.iter().find(|o| o.get("recommended").and_then(|r| r.as_bool()) == Some(true)));
            let question = md::parts(&said(it.get("question"))?).into_iter().map(|(depth, block)| MdPart { depth, block }).collect();
            Some(SuggestedAnswer { question, answer: said(picked.and_then(|o| o.get("label"))) })
        })
        .collect()
}

/// "2 questions for you, shown over the PR\u{2019}s box".
pub(crate) fn questions_said(n: usize) -> String {
    format!("{n} {} for you, shown over the PR\u{2019}s box", if n == 1 { "question" } else { "questions" })
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewVerdict {
    Approve,
    Comment,
    RequestChanges,
}

/// A comment on a line of a file.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct ReviewComment {
    /// The folders its file is in, with the `/` after them; empty at the repo's top.
    pub dir: String,
    /// Its file's name and the line: `retry.rs:42`.
    pub name: String,
    /// What it says, its first sentence, which says what's wrong, in bold.
    pub says: Vec<MdPart>,
}

impl ReviewComment {
    /// Where it is, whole: `src/retry.rs:42`.
    pub(crate) fn place(&self) -> String {
        format!("{}{}", self.dir, self.name)
    }
}

/// The comments in a `review-comments` block; None when it doesn't read as the engine reads it
/// (autoreview/format.rs `parse_reply`), so the block shows as written and nothing in it is lost.
pub(crate) fn comments_in(json: &str) -> Option<Vec<ReviewComment>> {
    let items: serde_json::Value = serde_json::from_str(json).ok()?;
    items
        .as_array()?
        .iter()
        .map(|it| {
            let text = |k: &str| it.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|t| !t.is_empty());
            let line = match it.get("line") {
                Some(serde_json::Value::Number(n)) => n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64))?,
                _ => text("line").filter(|l| l.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()?,
            };
            let mut path = text("path")?;
            while let Some(rest) = path.strip_prefix("b/") {
                path = rest;
            }
            let (dir, name) = path.rfind('/').map_or(("", path), |at| path.split_at(at + 1));
            let says = md::parts(&with_lead(text("body")?)).into_iter().map(|(depth, block)| MdPart { depth, block }).collect();
            Some(ReviewComment { dir: dir.into(), name: format!("{name}:{line}"), says })
        })
        .collect()
}

/// A line that says a verdict, Markdown's emphasis and all, as the engine reads one (autoreview.rs
/// `verdict_line`); None for any other.
fn verdict_line(line: &str) -> Option<ReviewVerdict> {
    let mark = |c: char| matches!(c, '*' | '_' | '`');
    let line = line.trim().trim_matches(mark).trim();
    let says = line.get(..8).filter(|h| h.eq_ignore_ascii_case("verdict:")).map(|_| &line[8..])?;
    match says.trim().trim_matches(|c| mark(c) || c == '.').trim().to_lowercase().replace('-', " ").as_str() {
        "approve" => Some(ReviewVerdict::Approve),
        "comment" => Some(ReviewVerdict::Comment),
        "request changes" => Some(ReviewVerdict::RequestChanges),
        _ => None,
    }
}

/// A reply's words and the verdict it ends on. The engine takes the last such line wherever it is;
/// here only a reply's last line is one, since any agent's reply is drawn this way: a line in the
/// middle of one stays where it was written, and reads as it did.
pub(crate) fn verdict_of(reply: &str) -> (&str, Option<ReviewVerdict>) {
    let said = reply.trim_end();
    let at = said.rfind('\n').map_or(0, |n| n + 1);
    match verdict_line(&said[at..]) {
        Some(verdict) => (&said[..at], Some(verdict)),
        None => (reply, None),
    }
}

pub(crate) fn comments_said(n: usize) -> String {
    match n {
        0 => "No comments".into(),
        1 => "1 comment".into(),
        n => format!("{n} comments"),
    }
}

/// The longest first sentence that's put in bold.
const LEAD_MAX: usize = 220;

/// A comment with its first sentence, which says what's wrong, in bold, so a review can be read down
/// its findings. As it's written where its first line isn't words, has marks of its own, or is one
/// long sentence.
fn with_lead(body: &str) -> String {
    let first = body.split('\n').next().unwrap_or("");
    let words = first.trim_start();
    let digits = words.trim_start_matches(|c: char| c.is_ascii_digit());
    let numbered = digits.len() < words.len() && digits.strip_prefix(['.', ')']).is_some_and(|r| r.starts_with(char::is_whitespace));
    if words.starts_with(['-', '*', '+', '>', '#', '|']) || words.starts_with("```") || numbered || ["**", "__", "*_", "_*", "]("].iter().any(|m| first.contains(m)) {
        return body.to_string();
    }
    match lead_len(first).filter(|&n| first[..n].chars().count() <= LEAD_MAX) {
        Some(n) => format!("**{}**{}", &body[..n], &body[n..]),
        None => body.to_string(),
    }
}

/// How long the first sentence of `line` is: to the first full stop that ends one, passing over
/// code, whose dots don't.
fn lead_len(line: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        if c == '`' {
            at += line[at + 1..].find('`')? + 2;
            continue;
        }
        let next = at + c.len_utf8();
        if c == '.' && line[next..].chars().next().is_none_or(char::is_whitespace) {
            return (at > 0).then_some(next);
        }
        at = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::md::{markdown, prompt_markdown, MdBlock};

    const REVIEW: &str = "Two things.\n\n```review-comments\n[{\"path\": \"b/src/retry.rs\", \"line\": 42, \"body\": \"The delay isn't capped at `1.5` s. It grows forever.\"}, {\"path\": \"a.rs\", \"line\": \"7\", \"body\": \"**Unused.**\"}]\n```\n\n**Verdict: Request-changes.**";

    #[test]
    fn what_a_pr_asks_you_is_a_card_of_its_questions() {
        let block = "```questions-for-you\n[{\"question\": \"Five **retries**?\", \"options\": [{\"label\": \"Three\"}, {\"label\": \"Five\", \"recommended\": true}]}, {\"question\": \"Ship today?\"}]\n```";
        let parts = markdown(format!("Looks right.\n\n{block}\n\nVerdict: approve"));
        let MdBlock::Asked { count, questions } = &parts[1].block else { panic!("{:?}", parts[1]) };
        assert_eq!((count.as_str(), questions.iter().map(|q| q.answer.as_deref()).collect::<Vec<_>>()), ("2 questions for you, shown over the PR\u{2019}s box", vec![Some("Five"), None]));
        assert_eq!(questions[0].question.len(), 1);
        assert!(matches!(parts[2].block, MdBlock::Review { verdict: Some(ReviewVerdict::Approve), .. }), "its verdict is a card of its own under it");
        // One that doesn't read shows as it was written, and so does one in a prompt.
        assert!(matches!(markdown("```questions-for-you\n[{\"question\": \" \"}]\n```".into())[0].block, MdBlock::Code { .. }));
        assert!(matches!(prompt_markdown(block.into(), None)[0].block, MdBlock::Code { .. }));
    }

    #[test]
    fn a_review_is_a_card_of_its_verdict_and_comments() {
        let parts = markdown(REVIEW.into());
        assert_eq!(parts.len(), 2);
        let MdBlock::Review { verdict, count, comments } = &parts[1].block else { panic!("{:?}", parts[1]) };
        assert_eq!((*verdict, count.as_str()), (Some(ReviewVerdict::RequestChanges), "2 comments"));
        assert_eq!(comments.iter().map(|c| (c.dir.as_str(), c.name.as_str())).collect::<Vec<_>>(), [("src/", "retry.rs:42"), ("", "a.rs:7")]);
        assert_eq!(comments[0].says[0].block, MdBlock::Paragraph { text: "**The delay isn't capped at `1.5` s.** It grows forever.".into() });
        assert_eq!(comments[1].says[0].block, MdBlock::Paragraph { text: "**Unused.**".into() });
        // With no comments on lines, the verdict has a card of its own; in a prompt it's as typed.
        let alone = markdown("Looks right.\n\nVerdict: approve".into());
        assert_eq!(alone[1].block, MdBlock::Review { verdict: Some(ReviewVerdict::Approve), count: "No comments".into(), comments: vec![] });
        assert!(prompt_markdown(REVIEW.into(), None).iter().all(|p| !matches!(p.block, MdBlock::Review { .. })));
    }

    #[test]
    fn what_doesnt_read_as_a_review_shows_as_written() {
        for json in ["{}", "[{\"path\": \"a\", \"line\": -1, \"body\": \"x\"}]", "[{\"path\": \"a\", \"line\": 1.5, \"body\": \"x\"}]", "[{\"path\": \"\", \"line\": 1, \"body\": \"x\"}]", "[{\"path\": \"a\", \"line\": 1}]", "[nope"] {
            assert_eq!(comments_in(json), None, "{json}");
        }
        assert_eq!(comments_in("[]"), Some(vec![]));
        // Only the last line is a verdict, and only one the engine takes.
        for (reply, verdict) in [
            ("Verdict: approve\n\nThat's all.", None),
            ("verdict: comment", Some(ReviewVerdict::Comment)),
            ("Fine.\n`Verdict:` **approve**\n", None),
            ("Fine.\n__Verdict: Request changes__\n\n", Some(ReviewVerdict::RequestChanges)),
            ("Verdict: maybe", None),
            ("Vérdict: approve", None),
        ] {
            assert_eq!(verdict_of(reply).1, verdict, "{reply}");
        }
        assert_eq!(verdict_of("Fine.\nVerdict: approve").0, "Fine.\n");
    }

    #[test]
    fn a_comments_first_sentence_is_in_bold() {
        for (body, out) in [
            ("It leaks. Close it.", "**It leaks.** Close it."),
            ("`a.b` is wrong", "`a.b` is wrong"),
            ("- one. two.", "- one. two."),
            ("1. one. two.", "1. one. two."),
            ("See [it](x). Then.", "See [it](x). Then."),
            ("v1.2 is out.\nMore.", "**v1.2 is out.**\nMore."),
        ] {
            assert_eq!(with_lead(body), out, "{body}");
        }
        let long = format!("{}. End.", "word ".repeat(60).trim_end());
        assert_eq!(with_lead(&long), long);
    }
}
