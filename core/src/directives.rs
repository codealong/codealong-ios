//! The directives Codex's app draws in a reply, as the Mac reads them (the main repo's
//! `src/directives.ts`): a finished piece of writing to use elsewhere, wrapped as
//! `:::writing{variant="email" subject="…"}` … `:::`, with `---tone <label>` before each of two or
//! three versions; a follow-up to tap (`:codex-followup[label]{prompt="…"}`); a file it cites
//! (`:codex-file-citation{path="…"}`); a mark where it answers a passage you annotated
//! (`:codex-annotation{index="2"}`); and, alone on a line, a comment on lines of a file
//! (`::code-comment{…}`), a step it took in git (`::git-push{cwd="…" branch="…"}`), an automation
//! run's inbox item, a chat it started, what it did in the browser, its run archived. md.rs reads
//! them among a reply's blocks and words; in code they're code.

use crate::md::{closes_fence, escaped, fence_ticks, is_web, pr_label, MdBlock};

/// What a wrapped block is, for its mark: a writing block's variant, else any other's.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Email,
    Message,
    Post,
    Document,
    Slides,
    Writing,
    Other,
}

/// What a directive alone on its line did, for its mark.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Staged,
    Committed,
    Branched,
    Pushed,
    Opened,
    Drafted,
    Inbox,
    Chat,
    Browser,
    Archived,
    Other,
}

/// A line over an email's body: "To", "greg@northwind.dev".
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct CardField {
    pub name: String,
    pub value: String,
}

/// One of a writing block's versions: what its button says, and its Markdown, for `markdown` to
/// read and Copy to copy.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct CardVersion {
    pub label: String,
    pub text: String,
}

/// The most of a line read for a directive's attributes, so one never closed isn't read to the
/// end of a long text each time one opens.
const ATTRS_MAX: usize = 32 * 1024;

/// The attributes in braces at the start of `s`, and how long they are with their braces: they end
/// at the first `}` outside quotes. None where they don't start there, or never end.
fn braces(s: &str) -> Option<(&str, usize)> {
    let rest = s.strip_prefix('{')?;
    let b = rest.as_bytes();
    let mut quoted = false;
    let mut i = 0;
    while i < b.len().min(ATTRS_MAX) {
        match b[i] {
            b'\\' if quoted => i += 1,
            b'"' => quoted = !quoted,
            b'}' if !quoted => return Some((&rest[..i], i + 2)),
            _ => {}
        }
        i += 1;
    }
    None
}

/// How long the name at the start of `s` is (`[A-Za-z][\w-]*`); 0 for none.
fn name_len(s: &str) -> usize {
    if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return 0;
    }
    s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(s.len())
}

/// A directive's attributes in the order they're written: quoted, where Codex escapes a quote and
/// a backslash and nothing else (`\d` in a prompt stays `\d`), or bare (`start=10`).
#[derive(Clone, Debug, Default, PartialEq)]
struct Attrs {
    of: Vec<(String, String)>,
    /// Nothing but attributes is written there, each apart from the last.
    only: bool,
}

impl Attrs {
    fn of(src: &str) -> Attrs {
        let mut out = Attrs { of: Vec::new(), only: true };
        let mut i = 0;
        // Whether a space, or nothing yet, comes before what's next.
        let mut apart = true;
        while let Some(c) = src[i..].chars().next() {
            if c.is_whitespace() {
                apart = true;
                i += c.len_utf8();
                continue;
            }
            let name = name_len(&src[i..]);
            let value = src[i + name..].strip_prefix('=').filter(|_| name > 0).and_then(value_at);
            let Some((value, len, plain)) = value else {
                out.only = false;
                apart = false;
                i += name.max(c.len_utf8());
                continue;
            };
            out.only &= apart && plain;
            apart = false;
            out.of.push((src[i..i + name].to_string(), value));
            i += name + 1 + len;
        }
        out
    }

    /// The last written of that name, as the Mac's has it; none when it's empty.
    fn get(&self, name: &str) -> Option<&str> {
        self.of.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
    }

    /// The first of `names` it has.
    fn first(&self, names: &[&str]) -> Option<String> {
        names.iter().find_map(|n| self.get(n)).map(str::to_string)
    }
}

/// The attribute's value at the start of `s`, how long it is as written, and whether it's one as a
/// directive writes it (a bare one holds no `=`).
fn value_at(s: &str) -> Option<(String, usize, bool)> {
    if let Some(rest) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Some((out, i + 2, true)),
                '\\' => match chars.next()?.1 {
                    n @ ('"' | '\\') => out.push(n),
                    n => out.extend(['\\', n]),
                },
                c => out.push(c),
            }
        }
        return None;
    }
    let end = s.find(|c: char| c.is_whitespace() || c == '"' || c == '}').unwrap_or(s.len());
    (end > 0).then(|| (s[..end].to_string(), end, !s[..end].contains('=')))
}

/// The leaves Codex's app knows, read however their attributes are written.
const KNOWN_LEAVES: [&str; 12] = ["code-comment", "git-stage", "git-commit", "git-create-branch", "git-push", "git-create-pr", "inbox-item", "created-thread", "browser-complete", "archive-thread", "thread-purpose-changed", "pr-auto-fix-progress"];

/// A directive alone on its line.
#[derive(Clone, Debug, PartialEq)]
struct Leaf {
    name: String,
    attrs: Attrs,
}

impl Leaf {
    /// The one `line` is, alone on it: a name Codex isn't known to use is one only with attributes
    /// as a directive writes them, so CSS's `::selection{color:red}` stays text.
    fn of(line: &str) -> Option<Leaf> {
        let rest = line.trim().strip_prefix("::")?;
        let name = name_len(rest);
        let (inner, len) = braces(&rest[name..]).filter(|_| name > 0)?;
        let attrs = Attrs::of(inner);
        (name + len == rest.len() && (KNOWN_LEAVES.contains(&&rest[..name]) || attrs.only)).then(|| Leaf { name: rest[..name].to_string(), attrs })
    }

    fn is_git(&self) -> bool {
        self.name.starts_with("git-")
    }

    /// What it shows, as Codex's app shows it near enough: its mark, its words as inline Markdown
    /// with what it names (a branch, a link, a chat), and a line under it.
    fn shown(&self) -> (StepKind, String, Option<String>) {
        let get = |name: &str| self.attrs.get(name);
        let draft = get("isDraft") == Some("true");
        let with = |words: &str, what: Option<String>| what.map_or_else(|| words.to_string(), |w| format!("{words} {w}"));
        match self.name.as_str() {
            "git-stage" => (StepKind::Staged, "Staged".into(), None),
            "git-commit" => (StepKind::Committed, "Committed".into(), None),
            "git-create-branch" => (StepKind::Branched, with("Created branch", get("branch").map(code)), None),
            "git-push" => (StepKind::Pushed, with("Pushed", get("branch").map(code)), None),
            "git-create-pr" => (if draft { StepKind::Drafted } else { StepKind::Opened }, with(if draft { "Opened draft" } else { "Opened" }, get("url").map(link)), None),
            "inbox-item" => (StepKind::Inbox, escaped(get("title").unwrap_or("Inbox item")), self.attrs.first(&["summary"])),
            "created-thread" if get("kind") == Some("chatgpt") => (StepKind::Chat, "Started a ChatGPT chat".into(), None),
            // Its id names the session, which the link opens where its Mac lists it.
            "created-thread" => (StepKind::Chat, get("threadId").filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))).map_or_else(|| "Started a chat".into(), |id| format!("[Started a chat]({}{id})", crate::md::SESSION_LINK)), None),
            "browser-complete" => (StepKind::Browser, escaped(get("title").unwrap_or("Done in the browser")), None),
            "archive-thread" => (StepKind::Archived, "Archived this chat".into(), None),
            name => (StepKind::Other, escaped(&named(name)), self.attrs.first(&["title", "summary", "display_name", "description"])),
        }
    }
}

/// A directive's name as words: `thread-purpose-changed` is "Thread purpose changed".
fn named(name: &str) -> String {
    let words = name.split(['-', '_']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut chars = words.chars();
    chars.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(chars).collect()
}

/// Words as inline code; none for none.
pub(crate) fn code(s: &str) -> String {
    if s.is_empty() || s.contains('`') { escaped(s) } else { format!("`{s}`") }
}

/// A web address as a link, a PR's named as GitHub shortens it; anything else as its words.
fn link(url: &str) -> String {
    if !is_web(url) || url.contains(char::is_whitespace) {
        return escaped(url);
    }
    let to = if url.contains(['(', ')', '<', '>']) { format!("<{}>", url.replace('<', "%3C").replace('>', "%3E")) } else { url.to_string() };
    format!("[{}]({to})", escaped(&pr_label(url).unwrap_or_else(|| url.to_string())))
}

/// Whether a line is a directive alone on it, which ends a paragraph.
fn opens_leaf(line: &str) -> bool {
    Leaf::of(line).is_some()
}

/// The name and attributes of a line that opens a block a directive wraps: `:::name{attributes}`
/// alone on it, its attributes left out or anything in braces.
fn card_open(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix(":::")?;
    let name = name_len(rest);
    let attrs = rest[name..].trim_start();
    let inner = if attrs.is_empty() { "" } else { attrs.strip_prefix('{')?.strip_suffix('}')? };
    (name > 0).then_some((&rest[..name], inner))
}

/// Whether a line starts a block of its own: one a directive wraps, or a directive alone on it.
pub(crate) fn opens(line: &str) -> bool {
    line.trim_start().starts_with("::") && (card_open(line).is_some() || opens_leaf(line))
}

/// The code fence open so far down a text read by the line, by how many backticks opened it: one of
/// four can hold one of three, which the Mac's reading takes for its end.
#[derive(Default)]
struct Fence(Option<usize>);

impl Fence {
    /// Reads `line`, and whether it's code: in a fence, or one's own line.
    fn read(&mut self, line: &str) -> bool {
        match self.0 {
            Some(ticks) if closes_fence(line, ticks) => self.0 = None,
            Some(_) => {}
            None => self.0 = fence_ticks(line),
        }
        self.0.is_some()
    }
}

/// The blocks the directives at line `i` are, and the line after them; none where there's none.
/// A block one wraps holds what's up to its `:::`, or, still being written, all that's left; a
/// `:::` inside a code block in it is the code's. Codex's steps in git one after another in one
/// folder, blank lines between them too, are one line.
pub(crate) fn blocks_at(lines: &[&str], i: usize) -> Option<(MdBlock, usize)> {
    if !lines[i].trim_start().starts_with("::") {
        return None;
    }
    if let Some((name, attrs)) = card_open(lines[i]) {
        let mut fence = Fence::default();
        let mut j = i + 1;
        while j < lines.len() && (fence.read(lines[j]) || lines[j].trim() != ":::") {
            j += 1;
        }
        return Some((card(name, &Attrs::of(attrs), &lines[i + 1..j]), j + 1));
    }
    let first = Leaf::of(lines[i])?;
    if first.name == "code-comment" {
        return Some((comment(&first.attrs), i + 1));
    }
    let mut next = i + 1;
    let (mut icon, mut text, detail) = first.shown();
    for (j, line) in lines.iter().enumerate().skip(next).filter(|(_, l)| !l.trim().is_empty()) {
        let Some(step) = Leaf::of(line).filter(|s| first.is_git() && s.is_git() && s.attrs.get("cwd") == first.attrs.get("cwd")) else { break };
        let (kind, words, _) = step.shown();
        // The line's mark is the last step's.
        icon = kind;
        text = format!("{text} \u{b7} {words}");
        next = j + 1;
    }
    Some((MdBlock::Step { icon, text, detail }, next))
}

/// A comment Codex attached to lines of a file: its title, where, and what it says.
fn comment(attrs: &Attrs) -> MdBlock {
    let place = attrs.get("file").map(|file| {
        let lines = attrs.get("start").map(|start| match attrs.get("end").filter(|end| *end != start) {
            Some(end) => format!(":{start}\u{2013}{end}"),
            None => format!(":{start}"),
        });
        format!("{}{}", crate::home_as_tilde(file), lines.unwrap_or_default())
    });
    MdBlock::Comment { title: attrs.get("title").unwrap_or("Comment").to_string(), place, text: attrs.first(&["body"]) }
}

/// A block a directive wraps, as a card: what it is (a writing block's title or variant, another's
/// name), an email's recipients and subject, and its versions.
fn card(name: &str, attrs: &Attrs, body: &[&str]) -> MdBlock {
    let (kind, label) = match (name, attrs.get("variant")) {
        ("writing", Some("email")) => (CardKind::Email, "Email".to_string()),
        ("writing", Some("chat_message")) => (CardKind::Message, "Message".to_string()),
        ("writing", Some("social_post")) => (CardKind::Post, "Post".to_string()),
        ("writing", Some("document")) => (CardKind::Document, "Document".to_string()),
        ("writing", Some("slides")) => (CardKind::Slides, "Presentation outline".to_string()),
        ("writing", _) => (CardKind::Writing, "Writing".to_string()),
        (name, _) => (CardKind::Other, named(name)),
    };
    let fields = if name == "writing" { &[("To", "recipient"), ("Cc", "cc"), ("Bcc", "bcc"), ("Subject", "subject")][..] } else { &[] };
    MdBlock::Card {
        kind,
        label: attrs.get("title").map_or(label, str::to_string),
        fields: fields.iter().filter_map(|(name, attr)| attrs.get(attr).map(|value| CardField { name: name.to_string(), value: value.to_string() })).collect(),
        versions: versions(body),
    }
}

/// A writing block's versions, each led by `---tone <label>` alone on its line: a block with none
/// is one without a label. A line in a code block is the code's.
fn versions(body: &[&str]) -> Vec<CardVersion> {
    let mut out: Vec<CardVersion> = Vec::new();
    let mut label = String::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut fence = Fence::default();
    let mut end = |label: &str, lines: &mut Vec<&str>| {
        let text = std::mem::take(lines).join("\n").trim().to_string();
        if !label.is_empty() || !text.is_empty() {
            out.push(CardVersion { label: label.to_string(), text });
        }
    };
    for line in body {
        let fenced = fence.read(line);
        let tone = line.trim_start().strip_prefix("---tone").filter(|r| !fenced && r.starts_with(char::is_whitespace)).map(str::trim).filter(|t| !t.is_empty());
        match tone {
            Some(tone) => {
                end(&label, &mut lines);
                label = tone.to_string();
            }
            None => lines.push(line),
        }
    }
    end(&label, &mut lines);
    let several = out.len() > 1;
    for (j, v) in out.iter_mut().enumerate().filter(|(_, v)| several && v.label.is_empty()) {
        v.label = format!("Version {}", j + 1);
    }
    out
}

/// A directive among a line's words.
pub(crate) enum Inline {
    /// A follow-up Codex offers: its words, and the prompt they stand for.
    FollowUp { label: String, prompt: String },
    /// A file it cites, by its path.
    File(String),
    /// A mark where it answers a passage you annotated, as it numbers them.
    Annotation(String),
}

/// The directive at the start of `rest`, and how long it is, `before` being the character before
/// it: none after a word's character or another colon.
pub(crate) fn inline_at(rest: &str, before: Option<char>) -> Option<(Inline, usize)> {
    let after = rest.strip_prefix(":codex-").filter(|_| !before.is_some_and(|c| c == ':' || c == '_' || c.is_ascii_alphanumeric()))?;
    let whole = |from: &str| braces(from).map(|(inner, len)| (Attrs::of(inner), rest.len() - from.len() + len));
    if let Some(label) = after.strip_prefix("followup[") {
        let (label, from) = label.split_once(']')?;
        let (attrs, len) = whole(from)?;
        return Some((Inline::FollowUp { label: label.to_string(), prompt: attrs.get("prompt").unwrap_or_default().trim().to_string() }, len));
    }
    for name in ["file-citation", "annotation"] {
        let Some((attrs, len)) = after.strip_prefix(name).and_then(whole) else { continue };
        let what = if name == "annotation" { Inline::Annotation(format!("Annotation {}", attrs.get("index").unwrap_or_default()).trim().to_string()) } else { Inline::File(attrs.get("path").unwrap_or_default().to_string()) };
        return Some((what, len));
    }
    None
}

/// Where the directives among a line's words are (`inline_at`), in order: what's in one is its own
/// (a follow-up's prompt can show a picture), and nothing to draw.
pub(crate) fn spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(":codex-").map(|at| from + at) {
        let len = inline_at(&text[at..], text[..at].chars().next_back()).map(|(_, len)| len);
        out.extend(len.map(|len| at..at + len));
        from = at + len.unwrap_or(1);
    }
    out
}

/// How a link to a follow-up starts: the phone's own, which puts its prompt in the box.
const FOLLOW_UP_LINK: &str = "codealong://followup/";

/// A follow-up as a link that puts its prompt in the box, as a click on it does on the Mac.
pub(crate) fn follow_up_link(label: &str, prompt: &str) -> String {
    let mut to = String::from(FOLLOW_UP_LINK);
    for b in prompt.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            to.push(b as char);
        } else {
            to.push_str(&format!("%{b:02X}"));
        }
    }
    format!("[{}]({to})", escaped(label))
}

/// The prompt a link to a follow-up stands for; none for any other link.
#[uniffi::export]
pub fn follow_up_prompt(url: String) -> Option<String> {
    let rest = url.get(..FOLLOW_UP_LINK.len()).filter(|h| h.eq_ignore_ascii_case(FOLLOW_UP_LINK)).map(|h| &url[h.len()..])?;
    crate::md::percent_decode(rest).filter(|p| !p.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::md::{blocks, inline, markdown_with_files, one_line};

    fn attrs(src: &str) -> Vec<(String, String)> {
        Attrs::of(braces(src).expect("braces").0).of
    }

    fn step(icon: StepKind, text: &str, detail: Option<&str>) -> MdBlock {
        MdBlock::Step { icon, text: text.into(), detail: detail.map(String::from) }
    }

    fn version(label: &str, text: &str) -> CardVersion {
        CardVersion { label: label.into(), text: text.into() }
    }

    fn para(text: &str) -> MdBlock {
        MdBlock::Paragraph { text: text.into() }
    }

    #[test]
    fn attributes_read_quoted_and_bare_with_braces_and_quotes_inside() {
        let of = |pairs: &[(&str, &str)]| pairs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect::<Vec<_>>();
        assert_eq!(attrs(r#"{variant="standard" id="83147"}"#), of(&[("variant", "standard"), ("id", "83147")]));
        assert_eq!(
            attrs(r#"{title="[P2] Off-by-one" body="Say \"no\" {here}." file="/a/b.ts" start=10 end=11}"#),
            of(&[("title", "[P2] Off-by-one"), ("body", "Say \"no\" {here}."), ("file", "/a/b.ts"), ("start", "10"), ("end", "11")])
        );
        // A backslash that escapes nothing Codex escapes stays.
        assert_eq!(attrs(r#"{prompt="Match /\d+/ in C:\\temp, then say \"done\"."}"#), of(&[("prompt", r#"Match /\d+/ in C:\temp, then say "done"."#)]));
        assert!(braces(r#"{prompt="never closed}"#).is_none() && braces("{a=1").is_none() && braces("a=1}").is_none());
        // One never closed isn't read to the end of a long reply each time one opens.
        let open = ":codex-followup[a]{prompt=\"b ".repeat(20_000);
        assert!(!inline(&open).is_empty());
    }

    #[test]
    fn a_writing_block_is_a_card_with_its_versions_and_an_emails_fields() {
        let email = ":::writing{variant=\"email\" id=\"2\" subject=\"Pilot ready\" recipient=\"g@northwind.dev\"}\n---tone Friendly\nHi Greg!\n\n---tone Direct\nStart **Monday**.\n:::\nAnything else?";
        assert_eq!(
            blocks(email),
            [
                MdBlock::Card {
                    kind: CardKind::Email,
                    label: "Email".into(),
                    fields: vec![CardField { name: "To".into(), value: "g@northwind.dev".into() }, CardField { name: "Subject".into(), value: "Pilot ready".into() }],
                    versions: vec![version("Friendly", "Hi Greg!"), version("Direct", "Start **Monday**.")],
                },
                para("Anything else?"),
            ]
        );
        assert_eq!(one_line(email).0, "Email Friendly Direct To g@northwind.dev Subject Pilot ready Hi Greg! Anything else?");
        // Still being written, it holds what's left; with nothing in it yet, only its top.
        let card = |src: &str| match blocks(src).remove(0) {
            MdBlock::Card { label, versions, .. } => (label, versions),
            other => panic!("{other:?}"),
        };
        assert_eq!(card(":::writing{variant=\"document\" title=\"Launch plan\"}\n# One\n\n- two"), ("Launch plan".into(), vec![version("", "# One\n\n- two")]));
        assert_eq!(card(":::writing{variant=\"standard\"}"), ("Writing".into(), vec![]));
        // What's before the first version is one too, and one in a code block is the code's.
        assert_eq!(card(":::writing\nIntro\n---tone Short\nHi\n:::").1, [version("Version 1", "Intro"), version("Short", "Hi")]);
        // A fence of four holds one of three.
        let four = "````\n```\n:::\n---tone Short\n```\n````";
        assert_eq!(card(&format!(":::writing\n{four}\n:::")).1, [version("", four)]);
        assert_eq!(card(":::note\n```\n---tone Short\n:::\n```\nDone.\n:::"), ("Note".into(), vec![version("", "```\n---tone Short\n:::\n```\nDone.")]));
        // Under a list's item, as the item's.
        assert_eq!(blocks("- Draft:\n  :::writing\n  Hi\n  :::\n- Next").len(), 3);
    }

    #[test]
    fn one_that_leads_a_lists_item_is_read_as_one() {
        let list = |start: u32, items: &[&str]| MdBlock::List { ordered: true, start, items: items.iter().map(|i| i.to_string()).collect() };
        let parts = crate::md::parts("1. One\n2. ::git-stage{cwd=\"/w\"}\n3. Three\n4. :::writing\n\n   Hi\n     there\n   :::\n5. Five");
        assert_eq!(
            parts,
            [
                (0, list(1, &["One", ""])),
                (1, step(StepKind::Staged, "Staged", None)),
                (0, list(3, &["Three", ""])),
                (1, MdBlock::Card { kind: CardKind::Writing, label: "Writing".into(), fields: vec![], versions: vec![version("", "Hi\n  there")] }),
                (0, list(5, &["Five"])),
            ]
        );
    }

    #[test]
    fn cards_never_closed_dont_nest_without_end() {
        let open = ":::note\n".repeat(50_000) + "Hi";
        assert!(one_line(&open).0.starts_with("Note Note Note"));
        assert!(!crate::md::markdown_line_marked(open).is_empty());
    }

    #[test]
    fn directives_alone_on_their_lines_say_what_codex_did() {
        let reply = [
            "Shipped it.",
            "::git-stage{cwd=\"/w/app\"}",
            "",
            "::git-commit{cwd=\"/w/app\"}",
            "::git-push{cwd=\"/w/app\" branch=\"app\"}",
            "::git-create-pr{cwd=\"/w/app\" branch=\"app\" url=\"https://github.com/northwind/app/pull/871\" isDraft=true}",
            "::git-push{cwd=\"/w/other\" branch=\"main\"}",
            "::inbox-item{title=\"Review queue is empty\" summary=\"No open PRs ask for your review\"}",
            "::created-thread{threadId=\"01a2\"}",
            "::created-thread{threadId=\"01a3\" kind=\"chatgpt\"}",
            "::browser-complete{title=\"Checked *windows*\"}",
            "::thread-purpose-changed{title=\"Fix the header\"}",
            "Fixed :codex-annotation{index=\"2\" id=\"a1\"} as asked.",
        ]
        .join("\n");
        let read: Vec<MdBlock> = markdown_with_files(reply.clone(), vec![], None).into_iter().map(|p| p.block).collect();
        assert_eq!(
            read,
            [
                para("Shipped it."),
                // One folder's steps are one line, its mark the last one's.
                step(StepKind::Drafted, "Staged \u{b7} Committed \u{b7} Pushed `app` \u{b7} Opened draft [app#871](https://github.com/northwind/app/pull/871)", None),
                step(StepKind::Pushed, "Pushed `main`", None),
                step(StepKind::Inbox, "Review queue is empty", Some("No open PRs ask for your review")),
                step(StepKind::Chat, "[Started a chat](codealong://session/01a2)", None),
                step(StepKind::Chat, "Started a ChatGPT chat", None),
                step(StepKind::Browser, "Checked \\*windows\\*", None),
                step(StepKind::Other, "Thread purpose changed", Some("Fix the header")),
                para("Fixed *Annotation 2* as asked."),
            ]
        );
        assert!(one_line(&reply).0.contains("Opened draft app#871 Pushed main Review queue is empty No open PRs ask for your review Started a chat"), "{}", one_line(&reply).0);
        assert_eq!(
            blocks("::code-comment{title=\"[P1] Retry skips checks\" body=\"It bypasses `check()`.\" file=\"/Users/me/app/a.ts\" start=3 end=5}"),
            [MdBlock::Comment { title: "[P1] Retry skips checks".into(), place: Some("~/app/a.ts:3\u{2013}5".into()), text: Some("It bypasses `check()`.".into()) }]
        );
        // CSS, a path in Rust, words after one, two on a line: text, as they're written.
        for text in ["::selection{color:red}", "::std::fs", "::git-push{cwd=\"/w\"} done", "::git-stage{} ::git-commit{}", "::", ":::", "a ::git-stage{}", "::ab{a=b=c}"] {
            assert_eq!(blocks(text), [para(text)], "{text}");
        }
    }

    #[test]
    fn follow_ups_are_links_that_hold_their_prompt() {
        let link = inline("- :codex-followup[Fix *parser*]{prompt=\"Fix `parse()` & add a \\\"regression\\\". Don\u{2019}t push.\"} now");
        let url = link.split_once("](").and_then(|(_, u)| u.split_once(") now")).expect("a link").0.to_string();
        assert!(link.starts_with("- [Fix \\*parser\\*](codealong://followup/Fix%20"), "{link}");
        assert_eq!(follow_up_prompt(url), Some("Fix `parse()` & add a \"regression\". Don\u{2019}t push.".into()));
        for other in ["codealong://session/claude:work:a", "https://northwind.dev/followup/a", "codealong://followup/", "codealong://followup/%20", ""] {
            assert_eq!(follow_up_prompt(other.into()), None, "{other}");
        }
        // A picture in its prompt is the prompt's, though the reply shows it too.
        let picture = crate::SentFile { path: "/tmp/chart.png".into(), name: "chart.png".into(), folder: "/tmp".into(), kind: crate::FileKind::Picture, cursor: 5, n: 1, index: 0, shown: true, entry: String::new(), written: String::new(), changed: 0, asked: false };
        let both = "![chart](/tmp/chart.png) :codex-followup[Review]{prompt=\"Look at ![chart](/tmp/chart.png)\"}";
        let read = markdown_with_files(both.into(), vec![picture], None);
        assert!(matches!(&read[..], [a, b] if matches!(a.block, MdBlock::Picture { .. }) && matches!(&b.block, MdBlock::Paragraph { text } if text.starts_with("[Review](codealong://followup/Look"))), "{read:?}");
        // With no prompt, or on a line, it's its words.
        assert_eq!(inline(":codex-followup[Go on]{}"), "Go on");
        assert_eq!(one_line("Next: :codex-followup[Go on]{prompt=\"Go\"}"), ("Next: Go on".into(), true));
    }

    #[test]
    fn a_cited_file_is_its_name_and_opens_where_its_mac_hands_it_over() {
        let cited = "See :codex-file-citation{path=\"/Users/me/out/report.pdf\" purpose=\"output\"}.";
        assert_eq!(inline(cited), "See `report.pdf`.");
        let file = crate::SentFile { path: "/Users/me/out/report.pdf".into(), name: "report.pdf".into(), folder: "~/out".into(), kind: crate::FileKind::Other, cursor: 5, n: 1, index: 0, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false };
        assert_eq!(markdown_with_files(cited.into(), vec![file], None)[0].block, para("See [report.pdf](codealong://sent/5/1/0)."));
    }

    #[test]
    fn directives_in_code_or_half_written_stay_as_theyre_written() {
        let fenced = "```\n:::writing{variant=\"standard\" id=\"1\"}\n::git-stage{}\n:::\n```";
        assert!(matches!(blocks(fenced).as_slice(), [MdBlock::Code { .. }]));
        for text in ["`:codex-followup[a]{prompt=\"b\"}`", ":codex-followup[a", ":codex-followup[a]{prompt=\"b", "x:codex-annotation{index=\"2\"}", ":codex-other{a=1}", "::codex-annotation{"] {
            assert_eq!(inline(text), text, "{text}");
        }
    }
}
