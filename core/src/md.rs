//! What agents write, read as the Mac's conversation reads it (the main repo's
//! `src/ui/Markdown.tsx`): headings, lists, quotes, fenced code, tables and rules, with each
//! block's text left as inline Markdown for Swift's `AttributedString` to draw (emphasis, code
//! spans, links). Links are settled here, as the Mac settles them: a web link, written as a link or
//! bare, opens; a bare link to a GitHub PR reads `name#123`, as GitHub shortens it; a local file
//! link matching one of the item's `SentFile`s becomes a `codealong://sent/…` link; a link to
//! anything else shows as its text. Bold and italics open where the Mac's emphasis.ts has them
//! open, so a glob or a path written without backticks (`apps/*, libs/*`, `*.ts`) reads as written
//! (`emphasis_at`). Your prompts are read as Markdown too, kept as you typed them: their line breaks
//! and indentation stay (`prompt_markdown`), and the images Codealong kept for them are shown apart
//! (`prompt_parts`). A tool's output isn't Markdown, but its web links open too (`linked_output`).
//! A picture a reply shows from its Mac (`![alt](/full/path.png)`) is a block of its own where its
//! Mac answers for it by its path (`SentFile::shown`, `shown_pictures`), else its words. What
//! Codex's app draws in a reply (a piece of writing to use elsewhere, a step it took in git, a
//! follow-up to tap) is read by directives.rs, and a review an agent wrote for Codealong by
//! review_reply.rs. A PR or a commit named without a link is one in a session's conversation
//! (refs.rs).

use crate::directives::{self, CardField, CardKind, CardVersion, StepKind};
use crate::md_html;
use crate::named;
use crate::refs::{self, RepoHere};
use crate::review_reply::{self, ReviewComment, ReviewVerdict, SuggestedAnswer};
use crate::run::{code_run, fence_lang, CodeRun};

/// A block of what an agent wrote.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    Paragraph { text: String },
    /// `start`: an ordered list's first number, which goes on after a code block in the list.
    List { ordered: bool, start: u32, items: Vec<String> },
    Quote { text: String },
    /// `run`: whether it runs as commands for the session on its Mac (`run::code_run`).
    Code { text: String, run: CodeRun },
    /// Rows have as many cells as the header, as GitHub pads or trims them.
    /// A cell is a paragraph, or the lists an agent wrote in it as HTML and the words around them
    /// (`md_html::cell`).
    Table { align: Vec<MdAlign>, head: Vec<Vec<MdPart>>, rows: Vec<Vec<Vec<MdPart>>> },
    Rule,
    /// Slides to go through one at a time, as Antigravity's artifacts write them (a `carousel`
    /// fence, `<!-- slide -->` between slides: light and dark mocks, a walkthrough's steps), each
    /// its own Markdown, for `markdown` to read in turn (the Mac's Markdown.tsx `Carousel`).
    Carousel { slides: Vec<String> },
    /// A picture a reply shows from its session's Mac (`![alt](/full/path.png)`), read from there
    /// (`SentFile::shown`) and shown in its place, as the Mac's LocalImage.tsx shows one from
    /// another machine, with what it's called (`alt`) under it. A paragraph is cut around it.
    Picture { file: crate::SentFile, alt: String },
    /// A piece of writing to use elsewhere, as Codex wraps one, or another block it wraps, as a
    /// card (the Mac's Markdown.tsx `DirectiveCard`): what it is, an email's recipients and
    /// subject, and its versions, the first shown; none of those while nothing's in it yet.
    Card { kind: CardKind, label: String, fields: Vec<CardField>, versions: Vec<CardVersion> },
    /// A comment Codex attached to lines of a file: its title, where (`~/app/retry.rs:3–5`), and
    /// what it says.
    Comment { title: String, place: Option<String>, text: Option<String> },
    /// A review an agent wrote for Codealong, as a card (review_reply.rs, the Mac's Markdown.tsx
    /// `Review`): the verdict it ends on, once it's written, how many comments it has, and each.
    Review { verdict: Option<ReviewVerdict>, count: String, comments: Vec<ReviewComment> },
    /// What the PR it reviews asks you, as its reviewer passes it on (Markdown.tsx
    /// `SuggestedAnswers`): how many questions there are, and each with the answer it would pick.
    Asked { count: String, questions: Vec<SuggestedAnswer> },
    /// What Codex says it did, on a line of its own: its steps in git as one, an inbox item, a
    /// chat it started, with a line under it (plain words).
    Step { icon: StepKind, text: String, detail: Option<String> },
}

/// How a table's column lines up, as its delimiter row says (`:--`, `:-:`, `--:`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MdAlign {
    Plain,
    Left,
    Center,
    Right,
}

/// A piece of a tool's output: text, or a web link in it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TextSpan {
    pub text: String,
    pub url: Option<String>,
}

/// A block, and how deep in lists it is: 0 at the top, 1 for what's indented under an item of a
/// top-level list, and so on. The windows indent it that far, so lists nest as the Mac's do.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MdPart {
    pub depth: u8,
    pub block: MdBlock,
}

/// Markdown's blocks, each one's text as inline Markdown with its links settled (`inline`).
#[uniffi::export]
pub fn markdown(text: String) -> Vec<MdPart> {
    markdown_with_files(text, Vec::new(), None)
}

/// What a text's links are settled by: the files its session's Mac hands over for it, and the repo
/// it's about, where it's said in a session's conversation.
#[derive(Clone, Copy, Default)]
struct Settle<'a> {
    files: &'a [crate::SentFile],
    here: Option<&'a RepoHere>,
    /// What's written ahead of the text in its line, which can say whose PR a number in it is.
    ahead: &'a str,
}

/// Markdown's blocks, settling local file links that match one of `files` (from an agent reply's
/// `Item::sent`) into `codealong://sent/<cursor>/<n>/<index>` links the phone can download and
/// preview (`sent_link`), and the PRs and commits it names in the repo it's about, `here`, into
/// links to them (refs.rs).
#[uniffi::export]
pub fn markdown_with_files(text: String, files: Vec<crate::SentFile>, here: Option<RepoHere>) -> Vec<MdPart> {
    let by = Settle { files: &files, here: here.as_ref(), ahead: "" };
    reply_parts(&text)
        .into_iter()
        .flat_map(|(depth, b)| match b {
            MdBlock::Paragraph { text } => with_pictures(&text, by).into_iter().map(|block| MdPart { depth, block }).collect(),
            MdBlock::List { ordered, start, items } => list_with_pictures(depth, ordered, start, &items, by),
            b => vec![MdPart { depth, block: settled(b, by) }],
        })
        .collect()
}

/// A reply's blocks (`parts`), the verdict it ends on drawn on its review's card, or on one of its
/// own when it has no comments on lines, and a line all in bold over what it's about as the heading
/// agents write that way as often (the Mac's Markdown.tsx `replyBlocks`).
fn reply_parts(text: &str) -> Vec<(u8, MdBlock)> {
    let (words, verdict) = review_reply::verdict_of(text);
    let mut out = parts(words);
    let last = out.len().saturating_sub(1);
    for (_, b) in out.iter_mut().take(last).filter(|(depth, _)| *depth == 0) {
        if let MdBlock::Paragraph { text } = b {
            if let Some(said) = bold_heading(text) {
                *b = MdBlock::Heading { level: 3, text: said };
            }
        }
    }
    if let Some(said) = verdict {
        match out.iter_mut().find_map(|(_, b)| if let MdBlock::Review { verdict, .. } = b { Some(verdict) } else { None }) {
            Some(verdict) => *verdict = Some(said),
            None => out.push((0, MdBlock::Review { verdict: Some(said), count: review_reply::comments_said(0), comments: Vec::new() })),
        }
    }
    out
}

/// The words of a paragraph that's only a few in bold, and not a sentence: `**What changed**`,
/// `**Still to do:**` (`boldHeading`).
fn bold_heading(text: &str) -> Option<String> {
    let text = text.trim();
    let (text, colon) = text.strip_suffix("**:").map(|t| (t, ":")).or_else(|| Some((text.strip_suffix("**")?, "")))?;
    let words = text.strip_prefix("**").filter(|w| !w.is_empty() && !w.contains(['*', '\n']) && w.chars().count() <= 80 && !w.ends_with(['.', '!', '?']))?;
    Some(format!("{words}{colon}"))
}

/// A paragraph, cut around the pictures in it that its Mac answers for (`SentFile`s of pictures:
/// one it shows, asked for by path, or one it links too, by its place): each one a `Picture` block
/// where it was, the words before and after it paragraphs of their own. One inside a link
/// (`[![alt](…)](url)`) stays as its words, since the link around it would be cut.
fn with_pictures(text: &str, by: Settle) -> Vec<MdBlock> {
    let files = by.files;
    let mut out = Vec::new();
    if files.iter().any(|f| f.kind == crate::FileKind::Picture) {
        let mut from = 0;
        let directives = directives::spans(text);
        for (at, len, alt, path) in pictures_at(text, picture_named) {
            if directives.iter().any(|d| d.contains(&at)) {
                continue;
            }
            let Some(file) = files.iter().find(|f| f.kind == crate::FileKind::Picture && (f.path == path || f.written == path)) else { continue };
            if text[..at].ends_with('[') {
                continue;
            }
            let words = text[from..at].trim();
            if !words.is_empty() {
                out.push(MdBlock::Paragraph { text: inline_with(words, by) });
            }
            out.push(MdBlock::Picture { file: file.clone(), alt: alt.trim().to_string() });
            from = at + len;
        }
        let words = text[from..].trim();
        if from > 0 && !words.is_empty() {
            out.push(MdBlock::Paragraph { text: inline_with(words, by) });
        }
        if from > 0 {
            return out;
        }
    }
    vec![MdBlock::Paragraph { text: inline_with(text, by) }]
}

/// A list whose items show pictures (`with_pictures`): cut after each such item, which keeps the
/// words it starts with, what follows them (its pictures and the words between) under it a level
/// in, in their order, and the list going on after them where it was, its numbers too.
fn list_with_pictures(depth: u8, ordered: bool, start: u32, items: &[String], by: Settle) -> Vec<MdPart> {
    let mut out = Vec::new();
    let mut run: Vec<String> = Vec::new();
    let mut run_start = start;
    for (k, item) in items.iter().enumerate() {
        let mut pieces = with_pictures(item, by).into_iter();
        let first = pieces.next();
        let rest: Vec<MdBlock> = pieces.collect();
        match first {
            Some(MdBlock::Paragraph { text }) if rest.is_empty() => {
                run.push(text);
                continue;
            }
            Some(MdBlock::Paragraph { text }) => {
                run.push(text);
                out.push(MdPart { depth, block: MdBlock::List { ordered, start: run_start, items: std::mem::take(&mut run) } });
                out.extend(rest.into_iter().map(|block| MdPart { depth: depth + 1, block }));
            }
            first => {
                // It starts with a picture: its row has no words.
                run.push(String::new());
                out.push(MdPart { depth, block: MdBlock::List { ordered, start: run_start, items: std::mem::take(&mut run) } });
                out.extend(first.into_iter().chain(rest).map(|block| MdPart { depth: depth + 1, block }));
            }
        }
        run_start = start.saturating_add(k as u32).saturating_add(1);
    }
    if !run.is_empty() {
        out.push(MdPart { depth, block: MdBlock::List { ordered, start: run_start, items: run } });
    }
    out
}

fn settled(b: MdBlock, by: Settle) -> MdBlock {
    match b {
        MdBlock::Heading { level, text } => MdBlock::Heading { level, text: inline_with(&text, by) },
        MdBlock::Paragraph { text } => MdBlock::Paragraph { text: inline_with(&text, by) },
        MdBlock::List { ordered, start, items } => MdBlock::List { ordered, start, items: items.iter().map(|i| inline_with(i, by)).collect() },
        MdBlock::Quote { text } => MdBlock::Quote { text: inline_with(&text, by) },
        MdBlock::Step { icon, text, detail } => MdBlock::Step { icon, text: inline_with(&text, by), detail },
        MdBlock::Comment { title, place, text } => MdBlock::Comment { title: inline_with(&title, by), place, text: text.map(|t| inline_with(&t, by)) },
        MdBlock::Review { verdict, count, comments } => MdBlock::Review { verdict, count, comments: comments.into_iter().map(|c| ReviewComment { says: c.says.into_iter().map(|p| MdPart { block: settled(p.block, by), ..p }).collect(), ..c }).collect() },
        MdBlock::Asked { count, questions } => MdBlock::Asked { count, questions: questions.into_iter().map(|q| SuggestedAnswer { question: q.question.into_iter().map(|p| MdPart { block: settled(p.block, by), ..p }).collect(), ..q }).collect() },
        MdBlock::Table { align, head, rows } => {
            let cells = |row: Vec<Vec<MdPart>>| row.into_iter().map(|cell| cell.into_iter().map(|p| MdPart { block: settled(p.block, by), ..p }).collect()).collect();
            MdBlock::Table { align, head: cells(head), rows: rows.into_iter().map(cells).collect() }
        }
        other => other,
    }
}

/// A prompt of yours as Markdown, as the Mac's thread draws one (Markdown.tsx `written`): blocks as
/// an agent's reply has them, but a paragraph's, a quote's or an item's lines stay lines, each with
/// its indentation, as you typed them. The images Codealong kept for it are left out, with the line
/// each stood alone on, since they're shown apart (`prompt_parts`); a file it kept is its name.
/// `here`: the repo its conversation is about, whose PRs and commits it can name.
#[uniffi::export]
pub fn prompt_markdown(text: String, here: Option<RepoHere>) -> Vec<MdPart> {
    let by = Settle { here: here.as_ref(), ..Settle::default() };
    parts_as(&prompt_words(&text), true)
        .into_iter()
        .map(|(depth, b)| MdPart { depth, block: settled(b, by) })
        .collect()
}

/// A prompt's words as Markdown: the images Codealong kept for it out, and the files it kept as
/// their names.
fn prompt_words(text: &str) -> String {
    let mut words = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((part, len)) = kept_at(rest) {
            rest = &rest[len..];
            if part.kind == PromptPartKind::Image {
                // Alone on its line, the line goes with it.
                if (words.is_empty() || words.ends_with('\n')) && rest.starts_with('\n') {
                    rest = &rest[1..];
                }
            } else {
                words.push_str(&escaped(&part.text));
            }
            continue;
        }
        let c = rest.chars().next().expect("not empty");
        words.push(c);
        rest = &rest[c.len_utf8()..];
    }
    words
}

/// Markdown on one line with its marks, as inline Markdown with its links settled: a question
/// named on a line that's a button (a call's Asks you, a bot's Asked you, a card folded to its
/// head), with its bold and code, as the Mac's Markdown.tsx `MarkdownLine` draws one. Swift takes
/// its links off (`MarkdownText.label`), so they're only their words; an image is its words, and
/// a code block a code span. Its blocks run together; the view cuts it to its line.
#[uniffi::export]
pub fn markdown_line_marked(text: String) -> String {
    let mut words = Vec::new();
    for (_, b) in parts(&text) {
        marked_words(b, &mut words, 0);
    }
    words.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many cards deep one in another is read on a line: each one never closed holds the rest of
/// the reply, so a reply of nothing else would be read again for each, without end.
const CARDS_DEEP: u8 = 3;

/// The blocks of the version a card shows first, the card being `cards` deep in others; past
/// `CARDS_DEEP`, its words as they're written.
pub(crate) fn card_blocks(versions: &[CardVersion], cards: u8) -> Vec<MdBlock> {
    match versions.first() {
        Some(v) if cards < CARDS_DEEP => parts(&v.text).into_iter().map(|(_, b)| b).collect(),
        Some(v) => vec![MdBlock::Code { text: v.text.clone(), run: CodeRun::No }],
        None => Vec::new(),
    }
}

/// A block's inline Markdown, for `markdown_line_marked`, each slide's in turn, `cards` deep in
/// cards.
fn marked_words(b: MdBlock, words: &mut Vec<String>, cards: u8) {
    match b {
        MdBlock::Heading { text, .. } | MdBlock::Paragraph { text } | MdBlock::Quote { text } => words.push(inline(&text)),
        MdBlock::List { items, .. } => words.extend(items.iter().map(|i| inline(i))),
        MdBlock::Table { head, rows, .. } => {
            for p in head.into_iter().chain(rows.into_iter().flatten()).flatten() {
                marked_words(p.block, words, cards);
            }
        }
        MdBlock::Code { text, .. } => {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            // Fenced by more backticks than it holds in a row, so its own end the span.
            let most = line.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let ticks = "`".repeat(most + 1);
            if !line.is_empty() {
                words.push(format!("{ticks} {line} {ticks}"));
            }
        }
        MdBlock::Rule => {}
        MdBlock::Picture { alt, .. } => words.push(escaped(&alt)),
        MdBlock::Step { text, detail, .. } => words.extend([inline(&text)].into_iter().chain(detail.map(|d| escaped(&d)))),
        MdBlock::Comment { title, place, text } => words.extend([inline(&title)].into_iter().chain(place.map(|p| escaped(&p))).chain(text.map(|t| inline(&t)))),
        MdBlock::Review { comments, .. } => {
            for c in comments {
                words.push(escaped(&c.place()));
                for p in c.says {
                    marked_words(p.block, words, cards);
                }
            }
        }
        MdBlock::Asked { questions, .. } => {
            for q in questions {
                for p in q.question {
                    marked_words(p.block, words, cards);
                }
                words.extend(q.answer.map(|a| escaped(&a)));
            }
        }
        MdBlock::Card { label, versions, .. } => {
            words.push(escaped(&label));
            for b in card_blocks(&versions, cards) {
                marked_words(b, words, cards + 1);
            }
        }
        MdBlock::Carousel { slides } => {
            for slide in slides {
                for (_, b) in parts(&slide) {
                    marked_words(b, words, cards);
                }
            }
        }
    }
}

/// One line of inline Markdown with its links settled, for text that isn't read as blocks
/// (notes).
#[uniffi::export]
pub fn inline_markdown(text: String) -> String {
    inline(&text)
}

/// A tool's output as it was written, every character of it, with its web links as links. Output
/// is as often JSON as prose, so a link ends at a quote or a backslash too, and a PR's link reads
/// as written.
#[uniffi::export]
pub fn linked_output(text: String) -> Vec<TextSpan> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text.as_str();
    while let Some(at) = web_start(rest) {
        let Some(len) = web_len(&rest[at..], true) else {
            // Not a link after all: take the scheme as text and go on.
            let skip = at + rest[at..].find("://").map_or(1, |i| i + 3);
            plain.push_str(&rest[..skip]);
            rest = &rest[skip..];
            continue;
        };
        plain.push_str(&rest[..at]);
        if !plain.is_empty() {
            out.push(TextSpan { text: std::mem::take(&mut plain), url: None });
        }
        let url = &rest[at..at + len];
        out.push(TextSpan { text: url.to_string(), url: Some(url.to_string()) });
        rest = &rest[at + len..];
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(TextSpan { text: plain, url: None });
    }
    out
}

/// A piece of a prompt of yours, as the Mac shows one (DescriptionEditor.tsx `DescriptionView`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PromptPart {
    pub kind: PromptPartKind,
    /// The words: the text itself, a link's URL, or a file's or image's name.
    pub text: String,
    /// Where a link goes; for an image, where its Mac keeps it (`images/<hash>.<ext>`), to read
    /// it from there.
    pub url: Option<String>,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptPartKind {
    Text,
    Link,
    /// An image Codealong kept with the prompt, read from its Mac to show (`Core::read_image`).
    Image,
    /// A file Codealong kept with the prompt, as a chip on the Mac.
    File,
}

/// A prompt of yours as you wrote it, every character of it, with its web links as links and the
/// images and files Codealong kept for it (`![alt](images/<hash>.png)`,
/// `[name](files/<hash>/<name>)`, as the Mac's todos.ts reads them) as their names.
#[uniffi::export]
pub fn prompt_parts(text: String) -> Vec<PromptPart> {
    let mut out: Vec<PromptPart> = Vec::new();
    let mut plain = String::new();
    let mut rest = text.as_str();
    let push = |out: &mut Vec<PromptPart>, plain: &mut String| {
        if !plain.is_empty() {
            out.push(PromptPart { kind: PromptPartKind::Text, text: std::mem::take(plain), url: None });
        }
    };
    while !rest.is_empty() {
        if let Some((part, len)) = kept_at(rest) {
            push(&mut out, &mut plain);
            out.push(part);
            rest = &rest[len..];
            continue;
        }
        let at_word_start = plain.chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        if at_word_start && is_web(rest) {
            if let Some(len) = prompt_link_len(rest) {
                push(&mut out, &mut plain);
                out.push(PromptPart { kind: PromptPartKind::Link, text: rest[..len].to_string(), url: Some(rest[..len].to_string()) });
                rest = &rest[len..];
                continue;
            }
        }
        let c = rest.chars().next().expect("not empty");
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    push(&mut out, &mut plain);
    out
}

/// A prompt of yours, split for Edit from here: its words as written, with every file it came
/// with still referred to as it was, and apart from them the images it came with, each as the
/// prompt refers to it, to go back in front of the words unless taken out.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PromptEdit {
    pub words: String,
    pub images: Vec<PromptImage>,
}

/// An image a prompt came with: its name, where its Mac keeps it, and the prompt's reference to it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PromptImage {
    pub name: String,
    pub path: String,
    pub reference: String,
}

/// A prompt split for its edit (`PromptEdit`): the images out of its words, and the line each
/// stood alone on with it.
#[uniffi::export]
pub fn prompt_edit(text: String) -> PromptEdit {
    let mut words = String::new();
    let mut images = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        if let Some((part, len)) = kept_at(rest).filter(|(p, _)| p.kind == PromptPartKind::Image) {
            images.push(PromptImage { name: part.text, path: part.url.unwrap_or_default(), reference: rest[..len].to_string() });
            rest = &rest[len..];
            // Alone on its line, the line goes with it.
            if (words.is_empty() || words.ends_with('\n')) && rest.starts_with('\n') {
                rest = &rest[1..];
            }
            continue;
        }
        let c = rest.chars().next().expect("not empty");
        words.push(c);
        rest = &rest[c.len_utf8()..];
    }
    PromptEdit { words: words.trim().to_string(), images }
}

/// An image or a file Codealong kept, written as a link at the start of `s`, and how long it is.
fn kept_at(s: &str) -> Option<(PromptPart, usize)> {
    let hex16 = |h: &str| h.len() == 16 && h.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    let image = s.starts_with("![");
    let (words, target, len) = link_at(if image { &s[1..] } else { s }, true)?;
    if words.contains('\n') {
        return None;
    }
    let len = len + usize::from(image);
    if image {
        let name = target.strip_prefix("images/")?;
        let (hash, ext) = name.split_once('.')?;
        if !hex16(hash) || !matches!(ext, "png" | "jpg" | "gif" | "webp") {
            return None;
        }
        let alt = if words.is_empty() { "image" } else { words };
        return Some((PromptPart { kind: PromptPartKind::Image, text: alt.to_string(), url: Some(target.to_string()) }, len));
    }
    let rest = target.strip_prefix("files/")?;
    let (hash, name) = rest.split_once('/')?;
    if !hex16(hash) || name.is_empty() || name.contains('/') {
        return None;
    }
    let shown = if words.is_empty() { name } else { words };
    Some((PromptPart { kind: PromptPartKind::File, text: shown.to_string(), url: None }, len))
}

/// How long the web link at the start of a prompt's text is, as the Mac's todos.ts takes one: up
/// to a space, angle bracket or parenthesis, less the punctuation that ends a sentence.
fn prompt_link_len(s: &str) -> Option<usize> {
    let scheme = scheme_len(s);
    let end = s[scheme..].find(|c: char| c.is_whitespace() || "<>()".contains(c)).map_or(s.len(), |i| scheme + i);
    let body = s[..end].trim_end_matches(|c: char| ".,;:!?'\"".contains(c));
    (body.len() > scheme).then_some(body.len())
}

// ---- blocks ----

/// A list item's marker and text: `- x`, `* x`, `+ x`, `1. x`, `1) x`; the number for an ordered
/// one.
fn item(line: &str) -> Option<(Option<u32>, &str)> {
    let s = line.trim_start();
    let (number, after) = match s.chars().next()? {
        '-' | '*' | '+' => (None, &s[1..]),
        c if c.is_ascii_digit() => {
            let digits = s.find(|c: char| !c.is_ascii_digit())?;
            let rest = &s[digits..];
            if !(rest.starts_with('.') || rest.starts_with(')')) {
                return None;
            }
            (Some(s[..digits].parse().ok()?), &rest[1..])
        }
        _ => return None,
    };
    // At least one space after the marker, and something after that.
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let text = after.trim_start();
    if text.is_empty() { None } else { Some((number, text)) }
}

/// How far a line is indented, a tab counting as four spaces.
fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// How many spaces a line starts with, to cut them off it.
fn leading_spaces(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// A line that starts a block of its own, rather than going on with the text before it.
fn starts_block(line: &str) -> bool {
    item(line).is_some() || is_fence(line) || heading(line.trim_start()).is_some() || is_quote(line) || is_rule(line) || directives::opens(line)
}

/// A line that opens a fenced code block: three backticks or more.
fn is_fence(line: &str) -> bool {
    fence_ticks(line).is_some()
}

/// How many backticks open a fence on this line, three or more (the Mac's since 2026-11-23): a
/// fence of four can hold one of three, as a reply that shows Markdown writes it.
pub(crate) fn fence_ticks(line: &str) -> Option<usize> {
    let ticks = line.trim_start().chars().take_while(|&c| c == '`').count();
    (ticks >= 3).then_some(ticks)
}

/// A line that closes a fence `ticks` backticks opened: at least as many, and nothing after them.
pub(crate) fn closes_fence(line: &str, ticks: usize) -> bool {
    let t = line.trim();
    t.len() >= ticks && t.chars().all(|c| c == '`')
}

/// A `carousel` fence's slides: what's between its `<!-- slide -->` lines, each trimmed, empty
/// ones left out.
fn slides(text: &str) -> Vec<String> {
    let divider = |l: &str| {
        let t = l.trim();
        t.strip_prefix("<!--").and_then(|r| r.strip_suffix("-->")).is_some_and(|w| w.trim() == "slide")
    };
    let mut out = vec![String::new()];
    for l in text.split('\n') {
        if divider(l) {
            out.push(String::new());
        } else {
            let last = out.last_mut().expect("never empty");
            if !last.is_empty() {
                last.push('\n');
            }
            last.push_str(l);
        }
    }
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// A heading's level and text: one to six hashes at the line's start, then whitespace.
fn heading(line: &str) -> Option<(u8, &str)> {
    let level = line.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some((level as u8, rest.trim_start()))
}

/// Three or more of one of `-`, `*`, `_`, spaces between allowed.
fn is_rule(line: &str) -> bool {
    let marks: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3 && matches!(marks[0], '-' | '*' | '_') && marks.iter().all(|&c| c == marks[0])
}

fn is_quote(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

/// A table row's cells: split on pipes that aren't escaped or inside `code`.
fn cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    s = s.strip_prefix('|').unwrap_or(s);
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }
    let mut out = Vec::new();
    let mut cell = String::new();
    let mut tick = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '`' => {
                tick = !tick;
                cell.push(c);
            }
            '|' if !tick => out.push(std::mem::take(&mut cell).trim().to_string()),
            _ => cell.push(c),
        }
    }
    out.push(cell.trim().to_string());
    out
}

/// A table's delimiter row, under its header: `| --- | :-: |`.
fn is_delimiter(line: &str) -> bool {
    let mut s = line.trim();
    s = s.strip_prefix('|').unwrap_or(s);
    s = s.strip_suffix('|').unwrap_or(s);
    s.split('|').all(|cell| {
        let d = cell.trim();
        let d = d.strip_prefix(':').unwrap_or(d);
        let d = d.strip_suffix(':').unwrap_or(d);
        !d.is_empty() && d.chars().all(|c| c == '-')
    })
}

/// Whether a table starts at line `i`: a row with a pipe, then a delimiter row with as many cells.
fn table_at(lines: &[&str], i: usize) -> bool {
    lines[i].contains('|') && i + 1 < lines.len() && is_delimiter(lines[i + 1]) && cells(lines[i]).len() == cells(lines[i + 1]).len()
}

fn align_of(delimiter: &str) -> MdAlign {
    match (delimiter.starts_with(':'), delimiter.ends_with(':')) {
        (true, true) => MdAlign::Center,
        (true, false) => MdAlign::Left,
        (false, true) => MdAlign::Right,
        (false, false) => MdAlign::Plain,
    }
}

/// The text's blocks, as the Mac's `blocks` reads them, without how deep in lists each is.
#[cfg(test)]
pub(crate) fn blocks(src: &str) -> Vec<MdBlock> {
    parts(src).into_iter().map(|(_, b)| b).collect()
}

/// An agent's reply's blocks (`parts_as`).
pub(crate) fn parts(src: &str) -> Vec<(u8, MdBlock)> {
    parts_as(src, false)
}

/// The text's blocks, as the Mac's `blocks` reads them, each with how deep in lists it is. A
/// paragraph's lines are joined with spaces, as Markdown joins them, or `written` (a prompt's),
/// kept as lines; a blank line, or the start of another kind of block, ends it.
pub(crate) fn parts_as(src: &str, written: bool) -> Vec<(u8, MdBlock)> {
    let src = src.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    read_blocks(&src, 0, written, &mut out);
    out
}

/// Reads `src`'s blocks into `out` at `depth`: what's indented under a list's item is read the
/// same way, a level deeper. `written`: a paragraph's, a quote's or an item's lines stay lines,
/// a paragraph's with their indentation.
fn read_blocks(src: &str, depth: u8, written: bool, out: &mut Vec<(u8, MdBlock)>) {
    let lines: Vec<&str> = src.split('\n').collect();
    let joint = if written { "\n" } else { " " };
    // A tag in a prompt is what you typed, where a reply's `<br>` is a line break.
    let said = |text: String| if written { text } else { md_html::with_breaks(&text) };
    let cell = |text: &str| if written { vec![md_html::words(0, text.to_string())] } else { md_html::cell(text) };
    let blank = |line: &str| line.trim().is_empty() || (!written && md_html::is_break_line(line));
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if blank(line) {
            i += 1;
            continue;
        }
        if let Some(ticks) = fence_ticks(line) {
            // A fence in a list is indented with the list, and so are the lines inside it.
            let indent = line.len() - line.trim_start_matches(' ').len();
            let lang = fence_lang(line);
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !closes_fence(lines[i], ticks) {
                let l = lines[i];
                let spaces = (l.len() - l.trim_start_matches(' ').len()).min(indent);
                body.push(&l[spaces..]);
                i += 1;
            }
            // A block still being written (a reply as it streams) has no closing fence yet.
            let closed = i < lines.len();
            i += 1;
            let text = body.join("\n");
            if closed && lang == "carousel" {
                let slides = slides(&text);
                if !slides.is_empty() {
                    out.push((depth, MdBlock::Carousel { slides }));
                    continue;
                }
            }
            // Not in a prompt, which shows as it was typed: one can quote a review whole, for an
            // agent to check.
            if let Some(comments) = (closed && !written && lang == review_reply::FENCE).then(|| review_reply::comments_in(&text)).flatten() {
                out.push((depth, MdBlock::Review { verdict: None, count: review_reply::comments_said(comments.len()), comments }));
                continue;
            }
            if let Some(questions) = (closed && !written && lang == review_reply::QUESTIONS_FENCE).then(|| review_reply::questions_in(&text)).flatten() {
                out.push((depth, MdBlock::Asked { count: review_reply::questions_said(questions.len()), questions }));
                continue;
            }
            let run = code_run(&lang, &text, closed);
            out.push((depth, MdBlock::Code { text, run }));
            continue;
        }
        if let Some((block, next)) = directives::blocks_at(&lines, i) {
            out.push((depth, block));
            i = next;
            continue;
        }
        if let Some((level, text)) = heading(line) {
            out.push((depth, MdBlock::Heading { level, text: said(text.to_string()) }));
            i += 1;
            continue;
        }
        if is_rule(line) {
            out.push((depth, MdBlock::Rule));
            i += 1;
            continue;
        }
        if table_at(&lines, i) {
            let head = cells(line);
            let delims = cells(lines[i + 1]);
            let align = (0..head.len()).map(|j| delims.get(j).map_or(MdAlign::Plain, |d| align_of(d))).collect();
            let mut rows = Vec::new();
            i += 2;
            while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') {
                let r = cells(lines[i]);
                rows.push((0..head.len()).map(|j| cell(r.get(j).map_or("", String::as_str))).collect());
                i += 1;
            }
            out.push((depth, MdBlock::Table { align, head: head.iter().map(|c| cell(c)).collect(), rows }));
            continue;
        }
        if let Some((number, _)) = item(line) {
            // A list's items are the items at its first one's indent and of its kind: a list of
            // another kind starts a new one, and items a blank line apart stay one list. What's
            // indented under an item (further than its marker, blank lines between included) is
            // read as Markdown of its own, a level deeper: a nested list, a paragraph, a code
            // block, which is the item's whole however its lines are indented. The list goes on
            // after it, numbered on, as the Mac's Markdown.tsx reads it.
            let ordered = number.is_some();
            let at = indent_of(line);
            let mut start = number.unwrap_or(1);
            let mut items: Vec<String> = Vec::new();
            let sibling = |l: &str| item(l).is_some_and(|(n, _)| n.is_some() == ordered) && indent_of(l).abs_diff(at) <= 1;
            while i < lines.len() {
                let l = lines[i];
                if l.trim().is_empty() {
                    match (i..lines.len()).find(|&j| !lines[j].trim().is_empty()) {
                        Some(j) if sibling(lines[j]) => {
                            i = j;
                            continue;
                        }
                        _ => break,
                    }
                }
                if !sibling(l) {
                    break;
                }
                let (_, text) = item(l).expect("a sibling is an item");
                // One that starts as what a directive draws is read as that, with what's under it,
                // under its own marker.
                let drawn = directives::opens(text);
                let mut own = if drawn { String::new() } else { text.to_string() };
                i += 1;
                // Its wrapped lines: indented under it, and no block of their own.
                while !drawn && i < lines.len() && !lines[i].trim().is_empty() && indent_of(lines[i]) > at && !starts_block(lines[i]) {
                    own.push_str(joint);
                    own.push_str(lines[i].trim());
                    i += 1;
                }
                items.push(said(own));
                let mut under: Vec<&str> = Vec::new();
                // How many backticks opened the fence it's in, while it's in one.
                let mut fence = 0;
                while i < lines.len() {
                    let m = lines[i];
                    if fence > 0 {
                        if closes_fence(m, fence) {
                            fence = 0;
                        }
                    } else if m.trim().is_empty() {
                        match (i..lines.len()).find(|&j| !lines[j].trim().is_empty()) {
                            Some(j) if indent_of(lines[j]) > at => {}
                            _ => break,
                        }
                    } else if indent_of(m) > at {
                        fence = fence_ticks(m).unwrap_or(0);
                    } else {
                        break;
                    }
                    under.push(m);
                    i += 1;
                }
                if drawn || under.iter().any(|m| !m.trim().is_empty()) {
                    // The items so far, then what's under the last of them; the list goes on
                    // after it, numbered on.
                    let n = items.len() as u32;
                    out.push((depth, MdBlock::List { ordered, start, items: std::mem::take(&mut items) }));
                    if ordered {
                        // A list numbered as far as numbers go stays there.
                        start = start.saturating_add(n);
                    }
                    let cut = under.iter().filter(|m| !m.trim().is_empty()).map(|m| leading_spaces(m)).min().unwrap_or(0);
                    let inner: Vec<&str> = drawn.then_some(text).into_iter().chain(under.iter().map(|m| &m[leading_spaces(m).min(cut)..])).collect();
                    read_blocks(&inner.join("\n"), depth + 1, written, out);
                }
            }
            if !items.is_empty() {
                out.push((depth, MdBlock::List { ordered, start, items }));
            }
            continue;
        }
        if is_quote(line) {
            let mut body = Vec::new();
            while i < lines.len() && is_quote(lines[i]) {
                let l = lines[i].trim_start().trim_start_matches('>');
                body.push(l.strip_prefix(' ').unwrap_or(l));
                i += 1;
            }
            out.push((depth, MdBlock::Quote { text: said(body.join(joint)) }));
            continue;
        }
        let mut body = Vec::new();
        while i < lines.len() {
            let l = lines[i];
            if blank(l) || heading(l).is_some() || is_fence(l) || is_quote(l) || item(l).is_some() || table_at(&lines, i) || directives::opens(l) {
                break;
            }
            body.push(if written { l.trim_end() } else { l.trim() });
            i += 1;
        }
        out.push((depth, MdBlock::Paragraph { text: said(body.join(joint)) }));
    }
}

// ---- links ----

/// Where the next `http://` or `https://` starts, if anywhere.
fn web_start(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    match (lower.find("http://"), lower.find("https://")) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// How long the web link at the start of `s` is, as the Mac's patterns take one: up to a space,
/// angle bracket, parenthesis or backtick (in output, a quote or backslash too), less the
/// punctuation that ends a sentence around it. None when there's nothing after the scheme.
fn web_len(s: &str, output: bool) -> Option<usize> {
    let scheme = scheme_len(s);
    let stops = |c: char| if output { ends_output_link(c) } else { c.is_whitespace() || "<>()`".contains(c) };
    let end = s[scheme..].find(stops).map_or(s.len(), |i| scheme + i);
    let trailing: &str = if output { ".,;:!?*_" } else { ".,;:!?'\"*_" };
    let body = s[..end].trim_end_matches(|c: char| trailing.contains(c));
    (body.len() > scheme).then_some(body.len())
}

/// Where the link that runs across the byte `at` of `s` starts and ends, as `linked_output` finds
/// the links in `s`; none where `at` isn't inside one.
pub(crate) fn output_link_across(s: &str, at: usize) -> Option<(usize, usize)> {
    let mut from = 0;
    while from < at {
        let start = from + web_start(&s[from..at])?;
        match web_len(&s[start..], true) {
            Some(len) if start + len > at => return Some((start, start + len)),
            Some(len) => from = start + len,
            None => from = start + s[start..].find("://").map_or(1, |i| i + 3),
        }
    }
    None
}

/// Whether `c` ends a link in what a command printed (`linked_output`): none runs across it.
pub(crate) fn ends_output_link(c: char) -> bool {
    c.is_whitespace() || "<>()`\"'\\".contains(c)
}

/// How long the scheme is of the web link `s` starts with (`http://` or `https://`), read by bytes:
/// the character after `http://` may take more than one, and a cut through it would panic.
fn scheme_len(s: &str) -> usize {
    if s.as_bytes().get(..8).is_some_and(|b| b.eq_ignore_ascii_case(b"https://")) {
        8
    } else {
        7
    }
}

pub(crate) fn is_web(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// A link to a GitHub PR as GitHub shortens it: `name#123`, with what in it the link goes to when
/// that isn't the PR itself (the Mac's prLinks.ts `prLabel`). None for any other link.
pub(crate) fn pr_label(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = rest.get(..11).filter(|h| h.eq_ignore_ascii_case("github.com/")).map(|_| &rest[11..])?;
    let (path, hash) = rest.split_once('#').map_or((rest, ""), |(p, h)| (p, h));
    let path = path.split_once('?').map_or(path, |(p, _)| p);
    let parts: Vec<&str> = path.split('/').collect();
    let name_ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c));
    let [owner, name, "pull", number, sub @ ..] = parts.as_slice() else { return None };
    if !name_ok(owner) || !name_ok(name) || number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hash = hash.to_ascii_lowercase();
    let part = if hash.starts_with("issuecomment") || hash.starts_with("discussion_r") {
        Some("comment")
    } else if hash.starts_with("pullrequestreview") {
        Some("review")
    } else {
        match sub.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("files") => Some("files"),
            Some("commits") => Some("commits"),
            Some("checks") => Some("checks"),
            _ => None,
        }
    };
    Some(format!("{name}#{number}{}", part.map(|p| format!(" ({p})")).unwrap_or_default()))
}

/// Text written into a link's words, with what Markdown would read as marks escaped: entities
/// (`&lt;`) and strikethrough (`~~`) among them, which the phone's Markdown reads too.
pub(crate) fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\`*_[]<>&~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// How a link to a session starts (the Mac's codealongLinks.ts `sessionLink`).
pub(crate) const SESSION_LINK: &str = "codealong://session/";

/// How a link to a bot starts (the Mac's codealongLinks.ts `botLink`, since 2026-12-06): it names
/// the bot by its slug or its id, and opens the session it keeps going now (`Core::session_named`).
pub(crate) const BOT_LINK: &str = "codealong://bot/";

/// How a link to one of the shown session's side conversations starts: the phone's own, for the
/// head of a message one sent (`peer_title`), which the session's page opens as its side sheet.
const SIDE_LINK: &str = "codealong://side/";

/// A link to the shown session's side conversation `id`.
pub(crate) fn side_link_to(id: &str) -> String {
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).collect();
    format!("{SIDE_LINK}{safe}")
}

/// A link to the shown session's side conversation that sent a message at `at` (ms), for one that
/// didn't say which.
pub(crate) fn side_link_at(at: i64) -> String {
    format!("{SIDE_LINK}?at={}", at.max(0))
}

/// Which of the shown session's side conversations a link names (`side_link_to`, `side_link_at`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SideLink {
    /// Its id, where the link names one.
    pub id: Option<String>,
    /// When the message that links to it came (ms), where the link names none: the side sheet
    /// goes by it (`side_for_message`). 0 when unknown.
    pub at: i64,
}

/// How a link to a file an agent linked in its reply starts: the phone's own, for
/// `markdown_with_files`, which opens the file from its Mac via `session-sent-file`.
const SENT_LINK: &str = "codealong://sent/";

/// Which file in the shown conversation a `codealong://sent/<cursor>/<n>/<index>` link names, and the
/// line of it the reply points at (`?line=42`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SentLink {
    pub cursor: u64,
    pub n: u32,
    pub index: u32,
    pub line: Option<u32>,
}

/// The link to `file` in the shown conversation, for a test to open it as a tap on it does.
#[uniffi::export]
pub fn sent_link_to(file: crate::SentFile) -> String {
    link_to(&file, "")
}

/// The link to `file`, at the line that what names it (`raw`, as it's written) points at.
fn link_to(file: &crate::SentFile, raw: &str) -> String {
    let line = line_named(raw).map(|line| format!("?line={line}")).unwrap_or_default();
    format!("{SENT_LINK}{}/{}/{}{line}", file.cursor, file.n, file.index)
}

/// The line a path points at, the first of several: `src/pay.rs:42`, `:42:7`, `#L42`, `#L12-L20`.
fn line_named(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    let raw = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')).unwrap_or(raw);
    let line = match raw.split_once('#') {
        Some((_, frag)) if is_line_anchor(frag) => frag.trim_start_matches(['L', 'l']).split('-').next()?,
        _ => {
            let path = raw.split(['#', '?']).next()?;
            path.strip_prefix(strip_line_suffix(path, is_windows_abs(path)))?.strip_prefix(':')?.split(':').next()?
        }
    };
    line.parse().ok().filter(|line| *line > 0)
}

/// What a `codealong://sent/…` link names; None for any other link.
#[uniffi::export]
pub fn sent_link(url: String) -> Option<SentLink> {
    let url = url.trim();
    let head = url.get(..SENT_LINK.len()).filter(|h| h.eq_ignore_ascii_case(SENT_LINK))?;
    let (at, query) = url[head.len()..].split_once('?').unwrap_or((&url[head.len()..], ""));
    let line = query.split('&').find_map(|kv| kv.strip_prefix("line=")).and_then(|l| l.parse().ok());
    let mut parts = at.trim_end_matches('/').split('/');
    let cursor = parts.next()?.parse::<u64>().ok()?;
    let n = parts.next()?.parse::<u32>().ok()?;
    let index = parts.next()?.parse::<u32>().ok()?;
    parts.next().is_none().then_some(SentLink { cursor, n, index, line })
}

/// What a link to a side conversation names; None for any other link.
#[uniffi::export]
pub fn side_link(url: String) -> Option<SideLink> {
    let url = url.trim();
    let head = url.get(..SIDE_LINK.len()).filter(|h| h.eq_ignore_ascii_case(SIDE_LINK))?;
    let rest = &url[head.len()..];
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let id = path.trim_end_matches('/');
    let at = query.split('&').find_map(|kv| kv.strip_prefix("at=")).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    Some(SideLink { id: (!id.is_empty()).then(|| id.to_string()), at })
}

/// How long the link to a session at the start of `s` is, as the Mac's `BARE_SOURCE` takes one:
/// up to a space, angle bracket, parenthesis or backtick, less the punctuation that ends a
/// sentence around it. None when it names nothing. A todo's link isn't one, nor a schedule's: the
/// phone shows neither, so they stay words.
pub(crate) fn session_link_len(s: &str) -> Option<usize> {
    own_link_len(s, SESSION_LINK)
}

/// `session_link_len`, for a link to a bot.
pub(crate) fn bot_link_len(s: &str) -> Option<usize> {
    own_link_len(s, BOT_LINK)
}

/// How long the link that starts as `head` at the start of `s` is (`session_link_len`).
fn own_link_len(s: &str, head: &str) -> Option<usize> {
    let head = s.get(..head.len()).filter(|h| h.eq_ignore_ascii_case(head))?;
    let rest = &s[head.len()..];
    let end = rest.find(|c: char| c.is_whitespace() || "<>()`".contains(c)).unwrap_or(rest.len());
    let named = rest[..end].trim_end_matches(|c: char| ".,;:!?'\"*_".contains(c));
    (!named.trim_end_matches('/').is_empty()).then_some(head.len() + named.len())
}

/// A link to a session or a bot, the whole of `target`: one the conversation opens.
fn own_link(target: &str) -> bool {
    [session_link_len(target), bot_link_len(target)].into_iter().flatten().any(|l| l == target.len())
}

/// What a link to a session names, after its scheme, without a slash it ends on; None for any
/// other link.
pub(crate) fn session_link_name(url: &str) -> Option<String> {
    own_link_name(url, SESSION_LINK)
}

/// What a link to a bot names (its slug or id), as `session_link_name` reads a session's.
pub(crate) fn bot_link_name(url: &str) -> Option<String> {
    own_link_name(url, BOT_LINK)
}

fn own_link_name(url: &str, head: &str) -> Option<String> {
    let head = url.trim().get(..head.len()).filter(|h| h.eq_ignore_ascii_case(head))?;
    let named = url.trim()[head.len()..].split(['?', '#']).next()?.trim_end_matches('/');
    (!named.is_empty()).then(|| named.to_string())
}

/// What code names when it's a bot's handle (`bot:security`) or id (`b-…`) and nothing else, as
/// the command writes them (the Mac's codealongLinks.ts `codealongNameOf`): what a link to it
/// names it by.
pub(crate) fn bot_named_by(code: &str) -> Option<&str> {
    if let Some(slug) = code.strip_prefix("bot:") {
        let ok = slug.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        return ok.then_some(slug);
    }
    let id = code.strip_prefix("b-")?;
    (id.len() >= 8 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())).then_some(code)
}

/// Whether code is a session's key as Codealong writes one, alone (the Mac's codealongLinks.ts
/// `KEY_SHAPE`): its harness, account and id, after its Mac's short id (`@<short>:`) for one on
/// another of your Macs.
pub(crate) fn is_session_key(code: &str) -> bool {
    let word = |s: &str, more: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || more.contains(c));
    let key = match code.strip_prefix('@') {
        Some(rest) => match rest.split_once(':') {
            Some((device, key)) if word(device, "-") => key,
            _ => return false,
        },
        None => code,
    };
    let parts: Vec<&str> = key.split(':').collect();
    let [harness, account, id] = parts.as_slice() else { return false };
    harness.starts_with(|c: char| c.is_ascii_lowercase()) && word(harness, "-") && word(account, ".-") && word(id, ".-")
}

/// A bare web link as a Markdown link: its words are the URL, or a PR's as GitHub shortens it.
fn bare_link(url: &str) -> String {
    format!("[{}]({url})", escaped(&pr_label(url).unwrap_or_else(|| url.to_string())))
}

/// A message with the images and files kept for it after its words, a blank line between and each on a line
/// of its own, as the Mac's bot box writes them (todos.ts `withAttachments`, `mergeAttachments`):
/// each once, by where its Mac keeps it, and none the words already refer to.
#[uniffi::export]
pub fn message_with_attached(text: String, references: Vec<String>) -> String {
    let path = |r: &str| link_at(r.strip_prefix('!').unwrap_or(r), true).map(|(_, target, _)| target.to_string());
    let mut seen: Vec<String> = Vec::new();
    let mut refs: Vec<&str> = Vec::new();
    for r in references.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        let at = path(r).unwrap_or_else(|| r.to_string());
        if seen.contains(&at) || text.contains(&format!("({at})")) || text.contains(r) {
            continue;
        }
        seen.push(at);
        refs.push(r);
    }
    let words = text.trim();
    match (words.is_empty(), refs.is_empty()) {
        (_, true) => words.to_string(),
        (true, false) => refs.join("\n"),
        (false, false) => format!("{words}\n\n{}", refs.join("\n")),
    }
}

/// `[words](target …)` or `[words](<target> …)` at the start of `s`: the words, the target and
/// how long it all is. A link in what an agent wrote has words; an image Codealong kept may not
/// (`empty`, which also allows unquoted spaces in the path like `![shot](/Users/me/My Docs/a.png)`).
fn link_at(s: &str, empty: bool) -> Option<(&str, &str, usize)> {
    if !s.starts_with('[') {
        return None;
    }
    let close = s.find(']')?;
    let words = &s[1..close];
    if (words.is_empty() && !empty) || words.contains('[') {
        return None;
    }
    let rest = s[close + 1..].strip_prefix('(')?;
    let (target, end) = if let Some(inner) = rest.strip_prefix('<') {
        let gt = inner.find('>')?;
        let close_paren = close_after_title(&inner[gt + 1..])?;
        (&inner[..gt], 1 + gt + 1 + close_paren)
    } else if empty && !is_web(rest) {
        let end = rest.find(')')?;
        let target = rest[..end].split_whitespace().next()?;
        (target, end)
    } else {
        parse_bare_dest(rest)?
    };
    Some((words, target, close + 2 + end + 1))
}

/// Matches optional whitespace, an optional quoted title (`"..."` or `'...'`), optional
/// whitespace, and the closing `)` at the start of `s`, returning the byte offset of `)`.
/// Rejects arbitrary unquoted words after whitespace so `[a](docs/My File's notes.md) is done.
/// It's here (see the list) ok` does not drop reply text.
fn close_after_title(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
        let quote = b[i];
        i += 1;
        let mut closed = false;
        while i < b.len() {
            if b[i] == b'\\' && i + 1 < b.len() {
                i += 1 + s[i + 1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if b[i] == quote {
                i += 1;
                closed = true;
                break;
            }
            if b[i] == b'\n' {
                return None;
            }
            i += 1;
        }
        if !closed {
            return None;
        }
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
    }
    (i < b.len() && b[i] == b')').then_some(i)
}

/// Parses a bare link destination (allowing balanced `(...)` in the destination) followed by
/// optional whitespace + quoted title + `)`. Rejects unquoted spaces and unbalanced `(`.
pub(crate) fn parse_bare_dest(s: &str) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'(' => depth += 1,
            b')' if depth == 0 => return (!s[..i].is_empty()).then_some((&s[..i], i)),
            b')' => depth -= 1,
            b' ' | b'\t' => {
                if depth > 0 || i == 0 {
                    return None;
                }
                let close = close_after_title(&s[i..])?;
                return Some((&s[..i], i + close));
            }
            b'\n' => return None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// Percent-decodes `%XX` escapes like the Mac's `urlencoding::decode`, leaving stray `%` literal.
pub(crate) fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn is_line_anchor(frag: &str) -> bool {
    let s = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l')).unwrap_or(frag);
    match s.split_once('-') {
        Some((a, b)) => {
            let b = b.strip_prefix('L').or_else(|| b.strip_prefix('l')).unwrap_or(b);
            !a.is_empty() && !b.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit())
        }
        None => !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()),
    }
}

pub(crate) fn strip_line_suffix(path: &str, win: bool) -> &str {
    let min_prefix = if win { 3 } else { 1 };
    let Some((head, tail)) = path.rsplit_once(':') else { return path };
    if head.len() < min_prefix || tail.is_empty() || !tail.bytes().all(|c| c.is_ascii_digit()) {
        return path;
    }
    if let Some((head2, line)) = head.rsplit_once(':') {
        if head2.len() >= min_prefix && !line.is_empty() && line.bytes().all(|c| c.is_ascii_digit()) {
            return head2;
        }
    }
    head
}

fn is_windows_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// Normalizes a local file link target so it can be matched against `SentFile::path` from the Mac.
pub(crate) fn normalize_local_target(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 2048 || t.contains('\n') {
        return None;
    }
    if t.get(..7).is_some_and(|h| h.eq_ignore_ascii_case("file://")) {
        let mut rest = &t[7..];
        if rest.get(..10).is_some_and(|h| h.eq_ignore_ascii_case("localhost/")) {
            rest = &rest[9..];
        }
        if !rest.starts_with('/') {
            return None;
        }
        if let Some((head, _)) = rest.split_once('#') {
            rest = head;
        }
        if let Some((head, _)) = rest.split_once('?') {
            rest = head;
        }
        let decoded = percent_decode(rest)?;
        let mut path = decoded.as_str();
        if path.starts_with('/') && is_windows_abs(&path[1..]) {
            path = &path[1..];
        }
        let path = strip_line_suffix(path, is_windows_abs(path));
        return (!path.is_empty() && path != "/").then(|| path.to_string());
    }
    let mut rest = t;
    if let Some((head, frag)) = rest.split_once('#') {
        if is_line_anchor(frag) {
            rest = head;
        }
    }
    let win = is_windows_abs(rest);
    if !win && rest.contains("//") {
        return None;
    }
    let path = strip_line_suffix(rest, win);
    if win || path.starts_with("~/") || path.starts_with('/') {
        return Some(path.to_string());
    }
    None
}

/// Whether `tilde` (`~/rest`) matches a standard home path (`/Users/<user>/rest`,
/// `/home/<user>/rest`, or `/root/rest`).
fn standard_home_matches(full: &str, rest: &str) -> bool {
    if full.strip_prefix("/root/") == Some(rest) {
        return true;
    }
    let mut parts = full.splitn(4, '/');
    matches!((parts.next(), parts.next(), parts.next(), parts.next()), (Some(""), Some("Users" | "home"), Some(u), Some(tail)) if !u.is_empty() && u != "Shared" && tail == rest)
}

fn suffix_matches(full: &str, rest: &str) -> bool {
    full.starts_with('/') && full.len() > rest.len() + 1 && full.ends_with(rest) && full.as_bytes()[full.len() - rest.len() - 1] == b'/'
}

fn match_sent_file<'a>(target: &str, files: &'a [crate::SentFile]) -> Option<&'a crate::SentFile> {
    if files.is_empty() {
        return None;
    }
    let norm = normalize_local_target(target)?;
    if let Some(exact) = files.iter().find(|f| f.path == norm || f.written == norm) {
        return Some(exact);
    }
    let rest = norm.strip_prefix("~/")?;
    // A folder's path ends in a slash, which its link may leave off.
    if let Some(home) = files.iter().find(|f| standard_home_matches(f.path.trim_end_matches('/'), rest.trim_end_matches('/'))) {
        return Some(home);
    }
    // Non-standard home directory: fall back to suffix matching only when it identifies a single file.
    // Not one the reply only shows or names: `README.md` of its worktree isn't the one under home.
    let mut matches = files.iter().filter(|f| !f.shown && suffix_matches(&f.path, rest));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// The file among `files` that a path written as code or from a folder names, once its Mac has said
/// it's there (named.rs), or a picture its words show by that path.
fn named_file(written: Option<String>, files: &[crate::SentFile]) -> Option<&crate::SentFile> {
    let written = written.filter(|w| !w.is_empty())?;
    files.iter().find(|f| f.written == written || (f.shown && f.path == written))
}

/// Where the links in a line point, as written: not its pictures, nor what's in code.
pub(crate) fn link_targets(line: &str) -> Vec<&str> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 1 + line[i + 1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if b[i] == b'`' {
            let ticks = b[i..].iter().take_while(|&&c| c == b'`').count();
            i = past_code_span(line, i + ticks, ticks);
            continue;
        }
        if let Some((_, _, len)) = line[i..].strip_prefix('!').and_then(|picture| link_at(picture, true)) {
            i += 1 + len;
            continue;
        }
        if let Some((_, target, len)) = link_at(&line[i..], false) {
            out.push(target);
            i += len;
            continue;
        }
        i += line[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// A word's character, as JavaScript's `\w` has it, which the Mac's patterns go by.
/// The local pictures a reply shows (`![alt](/full/path.png)`, `![alt](</a path.png>)`,
/// `![alt](file:///…)`), each a full path, in first-appearance order without duplicates, as its
/// Mac finds them to be asked for by path (the main repo's sentfile.rs `shown_pictures`): a target
/// runs to the first `)`, so a bare path may hold spaces, and one written as a URL is the file its
/// escapes spell; none in a code span or a code fence, but a finished `carousel` fence's slides,
/// which are drawn, count.
pub(crate) fn shown_pictures(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut keep = |line: &str| {
        for (.., path) in pictures_at(line, picture_path) {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    };
    // The fence a line is in: how many backticks open it, and whether it's a carousel.
    let mut fence: Option<(usize, bool)> = None;
    let mut slides: Vec<&str> = Vec::new();
    for line in text.lines() {
        if let Some((ticks, carousel)) = fence {
            let trimmed = line.trim();
            if trimmed.len() >= ticks && trimmed.bytes().all(|b| b == b'`') {
                for slide in slides.drain(..) {
                    keep(slide);
                }
                fence = None;
            } else if carousel {
                slides.push(line);
            }
            continue;
        }
        let rest = line.trim_start();
        let ticks = rest.bytes().take_while(|&b| b == b'`').count();
        if ticks >= 3 {
            let lang = rest[ticks..].split_whitespace().next().unwrap_or("");
            fence = Some((ticks, lang.eq_ignore_ascii_case("carousel")));
            continue;
        }
        keep(line);
    }
    out
}

/// A picture's target as `picture_path` reads it, or written from a folder (`img/plan.png`).
fn picture_named(raw: &str) -> Option<String> {
    picture_path(raw).or_else(|| named::from_a_folder(without_title(raw.trim())).filter(|p| crate::FileKind::of(p.rsplit('/').next().unwrap_or(p)) == crate::FileKind::Picture))
}

/// The local pictures in Markdown outside its code spans, `path` reading each one's path off its
/// target (`picture_path`, as its Mac reads them): where each starts, how long it's written, what
/// it's called and its path.
fn pictures_at(text: &str, path: fn(&str) -> Option<String>) -> Vec<(usize, usize, &str, String)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            let ticks = b[i..].iter().take_while(|&&c| c == b'`').count();
            i = past_code_span(text, i + ticks, ticks);
            continue;
        }
        if text[i..].starts_with("![") {
            let label = &text[i + 2..];
            if let Some(close) = label.find(']') {
                let after = &label[close + 1..];
                if let Some(target) = after.strip_prefix('(').and_then(|t| t.find(')').filter(|&end| end > 0).map(|end| &t[..end])) {
                    let len = 2 + close + 1 + 1 + target.len() + 1;
                    if let Some(path) = path(target) {
                        out.push((i, len, &label[..close], path));
                    }
                    i += len;
                    continue;
                }
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// Past a code span opened by `ticks` backticks that end at `start`: where it closes, or `start`
/// where it never does, so its backticks are only themselves.
pub(crate) fn past_code_span(text: &str, start: usize, ticks: usize) -> usize {
    let b = text.as_bytes();
    let mut j = start;
    while j < b.len() {
        if b[j] == b'`' {
            let run = b[j..].iter().take_while(|&&c| c == b'`').count();
            if run == ticks {
                return j + run;
            }
            j += run;
            continue;
        }
        j += 1;
    }
    start
}

/// A picture's target as its Mac reads it (the main repo's filePaths.ts `localImagePath`):
/// unwrapped from `<…>`, without a quoted title, a `file://` URL's path, or a full path with its
/// escapes spelled out, when it names a picture (`FileKind::Picture`).
fn picture_path(raw: &str) -> Option<String> {
    let unwrap = |s: &str| s.strip_prefix('<').and_then(|t| t.strip_suffix('>')).filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| s.to_string());
    let target = unwrap(raw.trim());
    let target = unwrap(without_title(&target));
    let path = if target.get(..7).is_some_and(|h| h.eq_ignore_ascii_case("file://")) {
        normalize_local_target(&target)?
    } else if (target.starts_with('/') && !target.starts_with("//")) || is_windows_abs(&target) {
        // Spelled with escapes (`%20`) where the target is a URL; a `%` that starts none is a `%`.
        percent_decode(&target).unwrap_or(target)
    } else {
        return None;
    };
    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
    (crate::FileKind::of(name) == crate::FileKind::Picture).then_some(path)
}

/// A target without the quoted title after it (`/a.png "Before"`).
pub(crate) fn without_title(s: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(open) = s.strip_suffix(quote).and_then(|t| t.rfind(quote)) {
            let head = &s[..open];
            if head.ends_with(char::is_whitespace) {
                return head.trim_end();
            }
        }
    }
    s
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Bold or italics opening at the start of `rest`, as the Mac's emphasis.ts has them, `before`
/// being the character before it: the mark, what it holds, and how long it is with its marks.
/// They open where a glob or a path written without backticks can't: the marks come after no
/// slash, backslash or other mark, and what they hold starts on neither a space nor a slash and
/// ends on no space. Italics come after no word's character either (`2*3*4`) and don't start on
/// the punctuation a glob goes on with (`*, `, `*.`); underscores, which names are full of, come
/// after and close before no word's character. Bold can be part of a word (`light**house**`).
fn emphasis_at(rest: &str, before: Option<char>) -> Option<(&'static str, &str, usize)> {
    // What a mark holds: up to the next of its own character, which it doesn't hold, starting on
    // a character `starts` allows and ending on no space; then the mark again.
    fn held<'a>(rest: &'a str, mark: &str, starts: impl Fn(char) -> bool) -> Option<(&'a str, usize)> {
        let body = rest.strip_prefix(mark)?;
        let end = body.find(mark.chars().next()?)?;
        let inner = &body[..end];
        let (first, last) = (inner.chars().next()?, inner.chars().next_back()?);
        (starts(first) && !last.is_whitespace() && body[end..].starts_with(mark)).then_some((inner, inner.len() + 2 * mark.len()))
    }
    let not_after = |marks: &str, word: bool| before.is_none_or(|b| !marks.contains(b) && !(word && word_char(b)));
    if rest.starts_with("**") && not_after("/\\*", false) {
        if let Some((inner, len)) = held(rest, "**", |c| !c.is_whitespace() && c != '/') {
            return Some(("**", inner, len));
        }
    }
    if rest.starts_with("__") && not_after("/\\", true) {
        if let Some((inner, len)) = held(rest, "__", |c| !c.is_whitespace() && c != '/') {
            if !rest[len..].starts_with(word_char) {
                return Some(("__", inner, len));
            }
        }
    }
    if rest.starts_with('*') && not_after("/\\*", true) {
        if let Some((inner, len)) = held(rest, "*", |c| !c.is_whitespace() && !"/.,;:!?)]}".contains(c)) {
            return Some(("*", inner, len));
        }
    }
    None
}

/// Longer than any card's line shows (the Mac's MessageCard.tsx `LINE_MAX`).
const LINE_MAX: usize = 400;

/// A message on one line, as it reads laid out (the Mac's MessageCard.tsx `peerLine`): its marks
/// and its links' targets left out, its blocks and lines run together, and no longer than a line
/// could show; and whether it has a link (a page or a session), which works only in the message
/// itself, drawn whole.
pub(crate) fn one_line(text: &str) -> (String, bool) {
    one_line_in(text, None)
}

/// `one_line`, of a message in a conversation about the repo `here`, whose PRs and commits it names
/// are links too.
pub(crate) fn one_line_in(text: &str, here: Option<&RepoHere>) -> (String, bool) {
    let by = Settle { here, ..Settle::default() };
    let mut words = Vec::new();
    let mut links = false;
    for (_, b) in parts(text) {
        block_words(b, &mut words, &mut links, 0, by);
    }
    let line = words.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= LINE_MAX {
        return (line, links);
    }
    (format!("{}…", line.chars().take(LINE_MAX - 1).collect::<String>()), links)
}

/// A todo's description on one line, as it reads drawn as Markdown (the Mac's
/// DescriptionEditor.tsx `descriptionLine`): its words without their marks (`one_line`), but for
/// the pictures it holds, which are left out, and no longer than its row shows.
pub(crate) fn description_line(text: &str) -> String {
    const MOST: usize = 140;
    let (line, _) = one_line(&without_pictures(text));
    if line.chars().count() <= MOST {
        return line;
    }
    format!("{}…", line.chars().take(MOST - 1).collect::<String>().trim_end())
}

/// Markdown without its images (`![alt](…)`), but where they're written in code, which shows them
/// as written.
fn without_pictures(text: &str) -> String {
    let mut out = Vec::new();
    let mut fence: Option<usize> = None;
    for line in text.lines() {
        if let Some(ticks) = fence {
            if closes_fence(line, ticks) {
                fence = None;
            }
            out.push(line.to_string());
            continue;
        }
        if let Some(ticks) = fence_ticks(line) {
            fence = Some(ticks);
            out.push(line.to_string());
            continue;
        }
        let b = line.as_bytes();
        let mut kept = String::with_capacity(line.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'`' {
                let ticks = b[i..].iter().take_while(|&&c| c == b'`').count();
                let end = past_code_span(line, i + ticks, ticks);
                kept.push_str(&line[i..end]);
                i = end;
                continue;
            }
            if line[i..].starts_with("![") {
                let label = &line[i + 2..];
                if let Some(close) = label.find(']') {
                    if let Some(end) = label[close + 1..].strip_prefix('(').and_then(|t| t.find(')')) {
                        kept.push(' ');
                        i += 2 + close + 1 + 1 + end + 1;
                        continue;
                    }
                }
            }
            let c = line[i..].chars().next().map_or(1, char::len_utf8);
            kept.push_str(&line[i..i + c]);
            i += c;
        }
        // An item that only showed a picture leaves nothing, not its marker, as the Mac's line
        // takes a list's markers off.
        if without_marker(&kept).trim().is_empty() {
            kept.clear();
        }
        out.push(kept);
    }
    out.join("\n")
}

/// A line without the list marker that leads it (`- `, `* `, `+ `, `1. `, `1) `), as the Mac's
/// DescriptionEditor.tsx `LIST_MARK` takes it off.
fn without_marker(line: &str) -> &str {
    let rest = line.trim_start_matches([' ', '\t']);
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match rest.as_bytes().first() {
        Some(b'-' | b'*' | b'+') => 1,
        Some(_) if digits > 0 && matches!(rest.as_bytes().get(digits), Some(b'.' | b')')) => digits + 1,
        _ => return line,
    };
    match rest[mark..].strip_prefix([' ', '\t']) {
        Some(after) => after.trim_start_matches([' ', '\t']),
        None => line,
    }
}

/// A block's words as it reads (`one_line`), each slide's in turn, `cards` deep in cards.
fn block_words(b: MdBlock, words: &mut Vec<String>, links: &mut bool, cards: u8, by: Settle) {
    match b {
        MdBlock::Heading { text, .. } | MdBlock::Paragraph { text } | MdBlock::Quote { text } => words.push(plain(&inline_with(&text, by), links)),
        MdBlock::List { items, .. } => words.extend(items.iter().map(|i| plain(&inline_with(i, by), links))),
        MdBlock::Table { head, rows, .. } => {
            for p in head.into_iter().chain(rows.into_iter().flatten()).flatten() {
                block_words(p.block, words, links, cards, by);
            }
        }
        MdBlock::Code { text, .. } => words.push(text),
        MdBlock::Rule => {}
        MdBlock::Picture { alt, .. } => words.push(alt),
        // As it's drawn (directives.ts `plainDirectives`): a card's top, then the version it
        // shows first.
        MdBlock::Step { text, detail, .. } => words.extend([plain(&inline_with(&text, by), links)].into_iter().chain(detail)),
        MdBlock::Comment { title, place, text } => words.extend([plain(&inline_with(&title, by), links)].into_iter().chain(place).chain(text.map(|t| plain(&inline_with(&t, by), links)))),
        MdBlock::Review { comments, .. } => {
            for c in comments {
                words.push(c.place());
                for p in c.says {
                    block_words(p.block, words, links, cards, by);
                }
            }
        }
        MdBlock::Asked { questions, .. } => {
            for q in questions {
                for p in q.question {
                    block_words(p.block, words, links, cards, by);
                }
                words.extend(q.answer);
            }
        }
        MdBlock::Card { label, fields, versions, .. } => {
            words.push(label);
            if versions.len() > 1 {
                words.extend(versions.iter().map(|v| v.label.clone()));
            }
            words.extend(fields.into_iter().flat_map(|f| [f.name, f.value]));
            for b in card_blocks(&versions, cards) {
                block_words(b, words, links, cards + 1, by);
            }
        }
        MdBlock::Carousel { slides } => {
            for slide in slides {
                for (_, b) in parts(&slide) {
                    block_words(b, words, links, cards, by);
                }
            }
        }
    }
}

/// Inline Markdown as its words alone, for a voice to say (`spoken.rs`).
pub(crate) fn plain_words(text: &str) -> String {
    plain(&inline(text), &mut false)
}

/// Inline Markdown with its links settled (`inline`) as it reads: what's escaped as itself, code
/// as its text, a link as its words, and no marks; `links` set where it has a link.
fn plain(md: &str, links: &mut bool) -> String {
    let mut out = String::with_capacity(md.len());
    let mut i = 0;
    while i < md.len() {
        let rest = &md[i..];
        let c = rest.chars().next().expect("not at the end");
        if c == '\\' {
            if let Some(n) = rest[1..].chars().next().filter(|n| n.is_ascii_punctuation()) {
                out.push(n);
                i += 1 + n.len_utf8();
                continue;
            }
        } else if c == '`' {
            if let Some(end) = rest[1..].find('`') {
                out.push_str(&rest[1..end + 1]);
                i += end + 2;
                continue;
            }
        } else if c == '[' {
            if let Some((words, _, len)) = link_at(rest, false) {
                *links = true;
                out.push_str(&plain(words, links));
                i += len;
                continue;
            }
        } else if c == '*' || c == '_' {
            // Settled, any `*` or `_` left unescaped is bold's or italics' mark.
            i += 1;
            continue;
        } else if c == '&' {
            // An entity reads as the character it stands for, as the message draws it.
            if let Some((ch, len)) = entity_at(rest) {
                out.push(ch);
                i += len;
                continue;
            }
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// The longest an entity's name is (HTML's longest named one has 31 letters).
const ENTITY_MAX: usize = 32;

/// The character an HTML entity at the start of `s` stands for, and its length: the named ones
/// agents write and any numbered one. One it doesn't know stays as written (`keeps_entity`).
fn entity_at(s: &str) -> Option<(char, usize)> {
    let semi = s.bytes().skip(1).take(ENTITY_MAX + 1).position(|b| b == b';')? + 1;
    let name = s.get(1..semi)?;
    let ch = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        "deg" => '\u{b0}',
        "times" => '\u{d7}',
        "middot" => '\u{b7}',
        "bull" => '\u{2022}',
        "hellip" => '\u{2026}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "larr" => '\u{2190}',
        "rarr" => '\u{2192}',
        "harr" => '\u{2194}',
        "minus" => '\u{2212}',
        "le" => '\u{2264}',
        "ge" => '\u{2265}',
        "ne" => '\u{2260}',
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) if !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()) => u32::from_str_radix(hex, 16).ok()?,
                None if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => n.parse().ok()?,
                _ => return None,
            };
            char::from_u32(code).filter(|&c| c != '\0')?
        }
    };
    Some((ch, semi + 1))
}

/// Whether `line` still has what reads as a named entity `entity_at` doesn't know, which the
/// message itself may draw as its character: its card opens to that.
pub(crate) fn keeps_entity(line: &str) -> bool {
    line.match_indices('&').any(|(i, _)| {
        let rest = &line.as_bytes()[i + 1..];
        let name = rest.iter().take(ENTITY_MAX).take_while(|b| b.is_ascii_alphanumeric()).count();
        name > 0 && rest[0].is_ascii_alphabetic() && rest.get(name) == Some(&b';')
    })
}

/// Inline Markdown with its links settled, as the Mac's `inline` draws them: code spans as they
/// are; a link to the web kept, and its words not made links again; a local file link matching
/// `files` rewritten to `codealong://sent/…`; a link to anything else as its words; `<https://…>`
/// and bare web links as links. An image (`![alt](…)`), which the phone isn't sent, reads as its
/// words in italics. Bold and italics are kept where the Mac draws them (`emphasis_at`), and any
/// other `*` or `_` is escaped, so Swift's reading draws it as written.
pub(crate) fn inline(text: &str) -> String {
    inline_as(text, true, Settle::default())
}

fn inline_with(text: &str, by: Settle) -> String {
    inline_as(text, true, by)
}

/// `inline`, with `links` false for a link's own words, where nothing more is a link: Markdown
/// draws a link inside another as written.
fn inline_as(text: &str, links: bool, by: Settle) -> String {
    let files = by.files;
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let b = text.as_bytes();
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().expect("not at the end");
        if c == '\\' && rest[1..].starts_with(|n: char| n.is_ascii_punctuation()) {
            // Escaped already (by its writer, or `escaped`), so it reads as written: left as it is,
            // or a second backslash would show, and the mark it escaped would be drawn.
            let len = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            out.push_str(&rest[..len]);
            i += len;
            continue;
        }
        if c == '`' {
            // A code span, left as it is: nothing in it is a mark or a link. One that's a
            // session's key and nothing else, as an agent writes one it got from the command,
            // links to that session (the Mac's codealongLinks.ts `codealongNameOf`).
            if let Some(end) = rest[1..].find('`') {
                let code = &rest[1..end + 1];
                if links && is_session_key(code) {
                    out.push_str(&format!("[{}]({SESSION_LINK}{code})", &rest[..end + 2]));
                } else if let Some(bot) = bot_named_by(code).filter(|_| links) {
                    out.push_str(&format!("[{}]({BOT_LINK}{bot})", &rest[..end + 2]));
                } else if let Some(f) = links.then(|| named_file(named::in_code(code), files)).flatten() {
                    out.push_str(&format!("[{}]({})", &rest[..end + 2], link_to(f, code)));
                } else if let Some(here) = by.here.filter(|_| links && refs::is_hash(code)) {
                    out.push_str(&format!("[{}]({})", &rest[..end + 2], here.commit(code)));
                } else {
                    out.push_str(&rest[..end + 2]);
                }
                i += end + 2;
                continue;
            }
        } else if c == '!' && rest[1..].starts_with('[') {
            // An image not shown in place reads as its words in italics, or "image" for none, with
            // no `!` left over; a web one is a link that opens it in the browser, as the Mac's
            // Markdown.tsx has it since 01c8df354 (a photo icon there, then the link).
            if let Some((words, target, len)) = link_at(&rest[1..], true) {
                let words = escaped(if words.trim().is_empty() { "image" } else { words });
                if links && is_web(target) {
                    // In `<…>` where a space or a parenthesis would end it early, whichever way it
                    // was written.
                    let to = if target.contains(|c: char| c.is_whitespace() || c == '(' || c == ')') { format!("<{}>", target.replace('<', "%3C").replace('>', "%3E")) } else { target.to_string() };
                    out.push_str(&format!("*[{words}]({to})*"));
                } else {
                    out.push_str(&format!("*{words}*"));
                }
                i += 1 + len;
                continue;
            }
        } else if c == '[' {
            if let Some((words, target, len)) = link_at(rest, false) {
                if is_web(target) {
                    out.push_str(&rest[..len]);
                } else if links && own_link(target) {
                    // A session or bot an agent names, as the codealong skill has it written:
                    // `[its title](codealong://session/<key>)`, `[its name](codealong://bot/<slug>)`.
                    out.push_str(&format!("[{}]({target})", inline_as(words, false, by)));
                } else if let Some(f) = links.then(|| match_sent_file(target, files).or_else(|| named_file(named::from_a_folder(target), files))).flatten() {
                    out.push_str(&format!("[{}]({})", inline_as(words, false, by), link_to(f, target)));
                } else {
                    out.push_str(&inline_as(words, links, by));
                }
                i += len;
                continue;
            }
        } else if links && c == '<' && is_web(&rest[1..]) {
            if let Some(end) = rest.find('>') {
                let url = &rest[1..end];
                if !url.contains(char::is_whitespace) {
                    out.push_str(&bare_link(url));
                    i += end + 1;
                    continue;
                }
            }
        } else if let Some((link, len)) = by.here.filter(|_| links && (c == '#' || c.is_ascii_hexdigit())).and_then(|here| {
            // A PR by its number, or a commit by its hash, standing by itself.
            let (named, len) = refs::named_at(rest, text[..i].chars().next_back())?;
            let link = match named {
                refs::Named::Pr(number) => here.pr_link(number, &format!("{}{}", by.ahead, refs::tail(&text[..i])))?,
                refs::Named::Commit(sha) => format!("[{sha}]({})", here.commit(sha)),
            };
            Some((link, len))
        }) {
            out.push_str(&link);
            i += len;
            continue;
        } else if let Some(len) = (links && (c == 'c' || c == 'C') && (i == 0 || !(b[i - 1] as char).is_alphanumeric())).then(|| session_link_len(rest).or_else(|| bot_link_len(rest))).flatten() {
            // A session's or bot's link written bare: its words are the link.
            out.push_str(&format!("[{}]({})", escaped(&rest[..len]), &rest[..len]));
            i += len;
            continue;
        } else if links && (c == 'h' || c == 'H') && is_web(rest) && (i == 0 || !(b[i - 1] as char).is_alphanumeric()) {
            if let Some(len) = web_len(rest, false) {
                out.push_str(&bare_link(&rest[..len]));
                i += len;
                continue;
            }
        } else if let Some((directive, len)) = (c == ':').then(|| directives::inline_at(rest, text[..i].chars().next_back())).flatten() {
            match directive {
                // A tap puts its prompt in the box, as a click on it does on the Mac.
                directives::Inline::FollowUp { label, prompt } if links && !prompt.is_empty() => out.push_str(&directives::follow_up_link(&label, &prompt)),
                directives::Inline::FollowUp { label, .. } => out.push_str(&escaped(&label)),
                // One its Mac hands over too opens; else it's the file's name.
                directives::Inline::File(path) => {
                    let name = path.rsplit('/').next().unwrap_or_default();
                    match match_sent_file(&path, files).filter(|_| links) {
                        Some(f) => out.push_str(&format!("[{}]({})", escaped(name), link_to(f, &path))),
                        None => out.push_str(&directives::code(name)),
                    }
                }
                directives::Inline::Annotation(words) => out.push_str(&format!("*{}*", escaped(&words))),
            }
            i += len;
            continue;
        } else if c == '*' || c == '_' {
            if let Some((mark, inner, len)) = emphasis_at(rest, text[..i].chars().next_back()) {
                out.push_str(mark);
                let ahead = by.here.filter(|_| links).map_or_else(String::new, |_| format!("{}{}", by.ahead, refs::tail(&text[..i + mark.len()])));
                out.push_str(&inline_as(inner, links, Settle { ahead: &ahead, ..by }));
                out.push_str(mark);
                i += len;
                continue;
            }
            // A mark the Mac doesn't draw reads as it's written.
            out.push('\\');
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(s: &str) -> MdBlock {
        MdBlock::Paragraph { text: s.into() }
    }

    /// A PR by its number and a commit by its hash are links in a session's conversation, and words
    /// elsewhere.
    #[test]
    fn prs_and_commits_named_are_links_in_a_repos_conversation() {
        let here = refs::tests::here();
        let by = Settle { here: Some(&here), ..Settle::default() };
        let pr = |slug: &str, n: u64| format!("[#{n}](https://github.com/{slug}/pull/{n})");
        for (text, read) in [
            ("Merged #1075, and 732e96062.", format!("Merged {}, and [732e96062](https://github.com/acme/web/commit/732e96062).", pr("acme/web", 1075))),
            ("`732e96062` is up", "[`732e96062`](https://github.com/acme/web/commit/732e96062) is up".into()),
            ("**infra** #574 and infra **#574**", format!("**infra** {} and infra **{}**", pr("acme/acme-infra", 574), pr("acme/acme-infra", 574))),
            // A place in a list, a color, code, and a link's own words stay as they are.
            ("Step #2, #000123, `#1075`, [#1075](https://x.com)", "Step #2, #000123, `#1075`, [#1075](https://x.com)".into()),
            ("[see #1075](notes.md)", format!("see {}", pr("acme/web", 1075))),
            ("[#1075](codealong://session/claude:work:k2)", "[#1075](codealong://session/claude:work:k2)".into()),
        ] {
            assert_eq!(inline_with(text, by), read, "{text}");
        }
        assert_eq!(inline("Merged #1075, and 732e96062."), "Merged #1075, and 732e96062.");
        let first = |parts: Vec<MdPart>| parts[0].block.clone();
        assert_eq!(first(markdown_with_files("See #7".into(), vec![], Some(here.clone()))), para(&format!("See {}", pr("acme/web", 7))));
        assert_eq!(first(prompt_markdown("See #7".into(), Some(here))), para(&format!("See {}", pr("acme/web", 7))));
    }

    /// A line all in bold over what it's about is a heading; a sentence, or the last line, isn't.
    #[test]
    fn a_line_in_bold_over_what_its_about_is_a_heading() {
        let read = |s: &str| markdown(s.into()).into_iter().map(|p| p.block).collect::<Vec<_>>();
        let h = |s: &str| MdBlock::Heading { level: 3, text: s.into() };
        assert_eq!(read("**What changed**\n\nThe log.\n\n**Still to do:**\n\nTests.\n\n**Next**:\n\nMore."), [h("What changed"), para("The log."), h("Still to do:"), para("Tests."), h("Next:"), para("More.")]);
        assert_eq!(read("**It's in.**\n\n**One** and **two**\n\n**Done**"), [para("**It's in.**"), para("**One** and **two**"), para("**Done**")]);
        assert_eq!(prompt_markdown("**What changed**\n\nThe log.".into(), None)[0].block, para("**What changed**"));
    }

    #[test]
    fn a_message_on_a_line_reads_as_it_is_laid_out() {
        assert_eq!(one_line("Use the **staging** region, not `prod_eu`."), ("Use the staging region, not prod_eu.".into(), false));
        assert_eq!(one_line("# Done\n\n- one\n- two\n\n```\ncargo test\n```"), ("Done one two cargo test".into(), false));
        // Its links are their words, and it says it has one.
        assert_eq!(one_line("PR is up: https://github.com/acme/web/pull/12"), ("PR is up: web#12".into(), true));
        assert_eq!(one_line("See [the run](https://ci.example.com/1) and codealong://session/claude:work:k2"), ("See the run and codealong://session/claude:work:k2".into(), true));
        // A mark it doesn't draw reads as written.
        assert_eq!(one_line("2*3*4 and snake_case_name"), ("2*3*4 and snake_case_name".into(), false));
        // An entity reads as what it stands for, so the line isn't the message's text, and opens.
        assert_eq!(one_line("A &amp; B &#8594; C &#x2014; &lt;div&gt; &copy; &rarr; &bogus; &#+65; &"), ("A & B \u{2192} C \u{2014} <div> \u{a9} \u{2192} &bogus; &#+65; &".into(), false));
        // One it doesn't know stays, and says the message may draw it otherwise.
        assert!(keeps_entity("Pay &euro;5") && !keeps_entity("A & B; C &#+65; &1x;"));
        // Many `&` and no `;` read in a line's time.
        let (amps, _) = one_line(&"a & ".repeat(50_000));
        assert!(amps.ends_with('\u{2026}'));
        // No longer than a line could show.
        let (long, _) = one_line(&"word ".repeat(200));
        assert_eq!(long.chars().count(), LINE_MAX);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn reads_blocks_as_the_mac_does() {
        let src = "# Title\nFirst line\nsecond line\n\n- one\n  wrapped\n+ two\n3) three\n\n> quoted\n> more\n\n---\n\n```rust\nfn main() {}\n```\nAfter";
        assert_eq!(
            blocks(src),
            [
                MdBlock::Heading { level: 1, text: "Title".into() },
                para("First line second line"),
                // A list of another kind starts a new one, numbered from its own first number.
                MdBlock::List { ordered: false, start: 1, items: vec!["one wrapped".into(), "two".into()] },
                MdBlock::List { ordered: true, start: 3, items: vec!["three".into()] },
                MdBlock::Quote { text: "quoted more".into() },
                MdBlock::Rule,
                MdBlock::Code { text: "fn main() {}".into(), run: CodeRun::No },
                para("After"),
            ]
        );
        // An ordered list says where it starts, and goes on after a code block in it.
        let list = "4. four\n   ```\n   cargo test\n   ```\n5. five";
        assert_eq!(
            blocks(list),
            [
                MdBlock::List { ordered: true, start: 4, items: vec!["four".into()] },
                MdBlock::Code { text: "cargo test".into(), run: CodeRun::IfCommands },
                MdBlock::List { ordered: true, start: 5, items: vec!["five".into()] },
            ]
        );
        // A reply still being written has no closing fence yet, so it doesn't run until it has.
        assert_eq!(blocks("```\nhalf"), [MdBlock::Code { text: "half".into(), run: CodeRun::No }]);
        assert_eq!(blocks("```sh\nnpm test\n```"), [MdBlock::Code { text: "npm test".into(), run: CodeRun::Block }]);
        // Antigravity's carousel: its slides, each its own Markdown; one not closed yet is code.
        let carousel = "Mocks:\n\n````carousel\n![Light](/a/light.png)\n<!-- slide -->\n\n## Dark\n![Dark](/a/dark.png)\n  <!--slide-->\n````";
        assert_eq!(blocks(carousel), [MdBlock::Paragraph { text: "Mocks:".into() }, MdBlock::Carousel { slides: vec!["![Light](/a/light.png)".into(), "## Dark\n![Dark](/a/dark.png)".into()] }]);
        assert!(matches!(blocks("```carousel\none\n<!-- slide -->\ntwo").as_slice(), [MdBlock::Code { .. }]));
        assert!(matches!(blocks("```carousel\n<!-- slide -->\n```").as_slice(), [MdBlock::Code { .. }]));
        // A fence of four backticks holds one of three, and closes only on four or more.
        assert_eq!(blocks("````md\nSee:\n```\nls\n```\n````\nAfter"), [MdBlock::Code { text: "See:\n```\nls\n```".into(), run: CodeRun::No }, MdBlock::Paragraph { text: "After".into() }]);
        assert_eq!(blocks("- Show it:\n  ````\n  ```\n  x\n  ```\n  ````\n- Next"), [MdBlock::List { ordered: false, start: 1, items: vec!["Show it:".into()] }, MdBlock::Code { text: "```\nx\n```".into(), run: CodeRun::IfCommands }, MdBlock::List { ordered: false, start: 1, items: vec!["Next".into()] }]);
        // A hash without a space, or seven of them, isn't a heading.
        assert_eq!(blocks("#hashtag"), [para("#hashtag")]);
        assert_eq!(blocks("####### seven"), [para("####### seven")]);
    }

    fn list(ordered: bool, start: u32, items: &[&str]) -> MdBlock {
        MdBlock::List { ordered, start, items: items.iter().map(|i| i.to_string()).collect() }
    }

    #[test]
    fn nests_what_is_indented_under_an_item_as_the_mac_does() {
        // A reply that came out flat on the Mac, its sub-items beside their items and its
        // paragraph out of the list (Markdown.test.ts, 2026-10-08).
        let src = [
            "- **For a design review, effort sets how many checks the planner proposes:**",
            "  - Quick: about 10.",
            "  - Deep: also every interface.",
            "",
            "  The approval card would say what the next level adds.",
            "- **A customer's own list has no effort setting.** The list is the scope.",
            "- **\"Only P1s\" isn't effort.** It fits in two places:",
            "  - the list;",
            "  - a filter.",
        ]
        .join("\n");
        assert_eq!(
            parts(&src),
            [
                (0, list(false, 1, &["**For a design review, effort sets how many checks the planner proposes:**"])),
                (1, list(false, 1, &["Quick: about 10.", "Deep: also every interface."])),
                (1, para("The approval card would say what the next level adds.")),
                (0, list(false, 1, &["**A customer's own list has no effort setting.** The list is the scope.", "**\"Only P1s\" isn't effort.** It fits in two places:"])),
                (1, list(false, 1, &["the list;", "a filter."])),
            ]
        );
        // Items a blank line apart stay one list, and another starts where the kind changes.
        assert_eq!(parts("1. one\n\n2. two\n\n- a"), [(0, list(true, 1, &["one", "two"])), (0, list(false, 1, &["a"]))]);
        // A numbered list that starts later keeps its number, and lists nest three deep.
        assert_eq!(
            parts("3. three\n   - a\n     - b\n\nafter"),
            [(0, list(true, 3, &["three"])), (1, list(false, 1, &["a"])), (2, list(false, 1, &["b"])), (0, para("after"))]
        );
        // A code block under an item is part of it, whole however its lines are indented.
        assert_eq!(
            parts("- Run:\n  ```\nmake all\n  ```\n- Then check."),
            [(0, list(false, 1, &["Run:"])), (1, MdBlock::Code { text: "make all".into(), run: CodeRun::IfCommands }), (0, list(false, 1, &["Then check."]))]
        );
        // The numbers go on after what's under an item.
        assert_eq!(parts("1. one\n   more under it\n\n   - x\n2. two"), [(0, list(true, 1, &["one more under it"])), (1, list(false, 1, &["x"])), (0, list(true, 2, &["two"]))]);
    }

    /// A table's row of cells that are only words.
    fn cells_of(words: &[&str]) -> Vec<Vec<MdPart>> {
        words.iter().map(|w| vec![MdPart { depth: 0, block: para(w) }]).collect()
    }

    #[test]
    fn a_br_breaks_a_replys_line_and_a_cell_holds_a_list_written_as_html() {
        // The Mac's Markdown.test.ts has the same.
        let table = markdown("| Repo | Checks |\n|---|---|\n| **atlas** | <ul><li>Access review</li><li>by *cron*</li></ul> |\n| kestrel | `a`<br>`b` |".into());
        let [MdPart { block: MdBlock::Table { rows, .. }, .. }] = table.as_slice() else { panic!("{table:?}") };
        assert_eq!(rows, &vec![vec![cells_of(&["**atlas**"]).remove(0), vec![MdPart { depth: 0, block: list(false, 1, &["Access review", "by *cron*"]) }]], cells_of(&["kestrel", "`a`\n`b`"])]);
        assert_eq!(blocks("It lands once they pass.\n\n<br>"), [para("It lands once they pass.")]);
        assert_eq!(blocks("One.\n<br>\nTwo.<br/>"), [para("One."), para("Two.")]);
        assert_eq!(blocks("- a<br>b"), [list(false, 1, &["a\nb"])]);
        assert_eq!(blocks("```html\n<br>\n```"), [MdBlock::Code { text: "<br>".into(), run: CodeRun::No }]);
        // A follow-up's prompt, and code in longer marks, are as they're written.
        let follow_up = markdown(":codex-followup[Fix]{prompt=\"Replace <br> with a newline\"}".into());
        let [MdPart { block: MdBlock::Paragraph { text }, .. }] = follow_up.as_slice() else { panic!("{follow_up:?}") };
        let url = text.split_once("](").unwrap().1.trim_end_matches(')');
        assert_eq!(directives::follow_up_prompt(url.into()).as_deref(), Some("Replace <br> with a newline"));
        assert_eq!(blocks("``a ` <br> b``"), [para("``a ` <br> b``")]);
        // A prompt is as you typed it.
        let typed: Vec<_> = parts_as("| a |\n|---|\n| <ul><li>z</li></ul> |\n\nDrop the <br> here\n<br>", true).into_iter().map(|(_, b)| b).collect();
        assert_eq!(typed, [MdBlock::Table { align: vec![MdAlign::Plain], head: cells_of(&["a"]), rows: vec![cells_of(&["<ul><li>z</li></ul>"])] }, para("Drop the <br> here\n<br>")]);
        // On a line, its words.
        assert_eq!(markdown_line_marked("| a |\n|---|\n| <ul><li>x</li><li>y</li></ul> |".into()), "a x y");
    }

    #[test]
    fn reads_tables_with_their_alignment() {
        let src = "Results:\n| Name | Count | Note |\n|:-----|------:|:----:|\n| `a|b` | 2 | x \\| y |\n| short |\n\nAfter";
        assert_eq!(
            blocks(src),
            [
                para("Results:"),
                MdBlock::Table {
                    align: vec![MdAlign::Left, MdAlign::Right, MdAlign::Center],
                    head: cells_of(&["Name", "Count", "Note"]),
                    // A pipe in code or escaped stays in its cell; a short row is padded.
                    rows: vec![cells_of(&["`a|b`", "2", "x | y"]), cells_of(&["short", "", ""])],
                },
                para("After"),
            ]
        );
        // Without the edge pipes, it's a table all the same.
        assert!(matches!(&blocks("a | b\n--- | ---\n1 | 2")[0], MdBlock::Table { rows, .. } if rows == &vec![cells_of(&["1", "2"])]));
        // A header with more cells than its delimiter row isn't one: as on the Mac, the lines go
        // on as a paragraph.
        assert_eq!(blocks("a | b\n---\nc"), [para("a | b --- c")]);
    }

    #[test]
    fn settles_links_as_the_mac_does() {
        // Bare web links open, without the punctuation that ends a sentence around them.
        assert_eq!(inline("See https://example.com/a_b."), "See [https://example.com/a\\_b](https://example.com/a_b).");
        // A PR's reads as GitHub shortens it, with what in it a link goes to.
        assert_eq!(inline("Opened https://github.com/acme/app/pull/12"), "Opened [app#12](https://github.com/acme/app/pull/12)");
        assert_eq!(pr_label("https://github.com/acme/app/pull/12/files").as_deref(), Some("app#12 (files)"));
        assert_eq!(pr_label("https://github.com/acme/app/pull/12#issuecomment-9").as_deref(), Some("app#12 (comment)"));
        assert_eq!(pr_label("https://github.com/acme/app/issues/12"), None);
        // A written link to the web stays; one to anything else is its words.
        assert_eq!(inline("[the docs](https://example.com) and [main.rs](src/main.rs)"), "[the docs](https://example.com) and main.rs");
        assert_eq!(inline("<https://example.com>"), "[https://example.com](https://example.com)");
        // Nothing in a code span is a link.
        assert_eq!(inline("`curl https://example.com`"), "`curl https://example.com`");
        // An image the phone isn't sent reads as its words; a web one is a link that opens it,
        // and one with no words is called an image, with no `!` left over.
        assert_eq!(inline("![image](images/a.png) here"), "*image* here");
        assert_eq!(inline("See ![Router (H2D)](https://a.io/r.jpg)."), "See *[Router (H2D)](https://a.io/r.jpg)*.");
        assert_eq!(inline("![](https://a.io/c.png) and ![](images/elsewhere.png)"), "*[image](https://a.io/c.png)* and *image*");
        assert_eq!(inline("![a *b*](<https://a.io/my chart.png> \"Chart\")"), "*[a \\*b\\*](<https://a.io/my chart.png>)*");
        // A bot's message has its images after its words, each once, and none its words name.
        let shot = "![image](images/0123456789abcdef.jpg)".to_string();
        let other = "![image](images/fedcba9876543210.jpg)".to_string();
        assert_eq!(message_with_attached(" Look at this \n".into(), vec![shot.clone(), other.clone(), "![copy](images/0123456789abcdef.jpg)".into()]), format!("Look at this\n\n{shot}\n{other}"));
        assert_eq!(message_with_attached(String::new(), vec![shot.clone()]), shot);
        assert_eq!(message_with_attached(format!("See {shot}"), vec![shot.clone(), other.clone()]), format!("See {shot}\n\n{other}"));
        assert_eq!(message_with_attached("Just words".into(), vec![]), "Just words");
        // Any other file goes the same way, once, after the picture picked before it.
        let log = "[Crash report.log](files/0123456789abcdef/Crash-report.log)".to_string();
        assert_eq!(message_with_attached("Why?".into(), vec![shot.clone(), log.clone(), "[again](files/0123456789abcdef/Crash-report.log)".into()]), format!("Why?\n\n{shot}\n{log}"));
        // A web image's target is read as a link's is, its parentheses balanced.
        assert_eq!(inline("![chart](https://a.io/chart_(2).png) here"), "*[chart](<https://a.io/chart_(2).png>)* here");
        assert_eq!(inline("![chart](<https://a.io/a)b.png>)"), "*[chart](<https://a.io/a)b.png>)*");
        // Emphasis is left for Swift to draw.
        assert_eq!(inline("**bold** and *it*"), "**bold** and *it*");
        // A word that runs into the scheme isn't a link.
        assert_eq!(inline("xhttps://a.b"), "xhttps://a.b");
        // A host that isn't ASCII is read by its characters, not cut through one.
        assert_eq!(inline("See http://ü.example/x"), "See [http://ü.example/x](http://ü.example/x)");
        assert_eq!(linked_output("http://ü.example".into())[0].text, "http://ü.example");
        assert!(prompt_parts("Look at http://é.example".into()).iter().any(|p| p.url.as_deref() == Some("http://é.example")));
        // Words that Markdown would read as an entity or a strike keep their marks in a link.
        assert_eq!(escaped("&lt;title&gt; ~~old~~"), "\\&lt;title\\&gt; \\~\\~old\\~\\~");
    }

    #[test]
    fn a_session_an_agent_names_is_a_link_to_it() {
        // Written as the skill has it, with its title for words.
        assert_eq!(inline("See [Fix the *login*](codealong://session/claude:claude:abc-1)."), "See [Fix the *login*](codealong://session/claude:claude:abc-1).");
        // Bare, without the punctuation that ends a sentence around it.
        assert_eq!(inline("Open codealong://session/codex:work:7f3a."), "Open [codealong://session/codex:work:7f3a](codealong://session/codex:work:7f3a).");
        // A key alone in code, on this Mac or another of yours.
        assert_eq!(inline("`claude:claude:abc-1` and `@4f2a9c0e1b:codex:work:7f.3`"), "[`claude:claude:abc-1`](codealong://session/claude:claude:abc-1) and [`@4f2a9c0e1b:codex:work:7f.3`](codealong://session/@4f2a9c0e1b:codex:work:7f.3)");
        // Code that isn't only a key, a todo's link and its id, and a link that names nothing stay
        // as they were.
        assert_eq!(inline("`run claude:claude:abc` and `a:b`"), "`run claude:claude:abc` and `a:b`");
        assert_eq!(inline("[Ship it](codealong://todo/t-abcdefgh1) `t-abcdefgh1`"), "Ship it `t-abcdefgh1`");
        assert_eq!(inline("codealong://session/ and codealong://session/."), "codealong://session/ and codealong://session/.");
        // What a link's words hold is no link of its own, or Markdown would draw the outer one
        // as written.
        assert_eq!(inline("[`claude:work:abc`](codealong://session/claude:work:abc)"), "[`claude:work:abc`](codealong://session/claude:work:abc)");
        assert_eq!(inline("[see codealong://session/codex:work:9 or https://example.com](codealong://session/claude:work:abc)"), "[see codealong://session/codex:work:9 or https://example.com](codealong://session/claude:work:abc)");
        assert_eq!(session_link_name("codealong://session/claude:claude:abc/"), Some("claude:claude:abc".into()));
        assert_eq!(session_link_name("codealong://todo/t-1"), None);
        assert_eq!(session_link_name("codealong://link/cal1abc"), None);
        assert_eq!(side_link(side_link_to("s-7f3a")), Some(SideLink { id: Some("s-7f3a".into()), at: 0 }));
        assert_eq!(side_link(side_link_at(1_700_000)), Some(SideLink { id: None, at: 1_700_000 }));
        assert_eq!(side_link("codealong://side/".into()), Some(SideLink { id: None, at: 0 }));
        assert_eq!(side_link(side_link_to("a/b?c")), Some(SideLink { id: Some("abc".into()), at: 0 }));
        assert_eq!(side_link("codealong://session/claude:work:k".into()), None);
    }

    #[test]
    /// A todo's row reads its description as drawn: no marks, links as their words, lists
    /// without markers, code as written, pictures left out (the Mac's `descriptionLine` tests).
    fn a_todos_line_is_its_description_as_it_reads() {
        let description = "## Plan\n\nShip **the parser** with `handlers[key](event)` and [docs](https://example.com).\n\n- one\n2. two\n\n```diff\n+ added\n- removed\n```\n![shot](images/0123456789abcdef.png) after `![code](/tmp/a.png)`";
        assert_eq!(description_line(description), "Plan Ship the parser with handlers[key](event) and docs. one two + added - removed after ![code](/tmp/a.png)");
        let long = "word ".repeat(60);
        let line = description_line(&long);
        assert!(line.ends_with('…') && line.chars().count() <= 140, "{line}");
        assert_eq!(description_line(""), "");
        // An item that only shows a picture leaves nothing, not its marker.
        assert_eq!(description_line("- ![shot](images/0123456789abcdef.png)"), "");
        assert_eq!(description_line("* ![a](images/a.png)\n1. Next step"), "Next step");
        // An item's words that look like a marker of their own stay.
        assert_eq!(description_line("- 2025. Revenue doubled"), "2025. Revenue doubled");
    }

    #[test]
    /// A question named on one line keeps its bold and code, its links settled for Swift to take
    /// off, an image as its words, as the Mac's MarkdownLine (QuestionList.dom.test.tsx).
    fn a_question_on_one_line_keeps_its_marks() {
        let question = "Merge **[#42](https://github.com/o/r/pull/42)** with `--squash`?\n\n![diagram](/tmp/d.png)\n\n```\nnpm test\n```";
        assert_eq!(markdown_line_marked(question.into()), "Merge **[#42](https://github.com/o/r/pull/42)** with `--squash`? *diagram* ` npm test `");
        assert_eq!(markdown_line_marked("Plain words".into()), "Plain words");
        assert_eq!(markdown_line_marked("- one\n- two".into()), "one two");
    }

    #[test]
    /// The pictures a reply shows are those its Mac answers for by path (the main repo's
    /// sentfile.rs `shown_pictures_are_a_replys_local_images_and_are_asked_for_by_path`).
    fn the_pictures_a_reply_shows_are_found_as_its_mac_finds_them() {
        let md = [
            "[**Open the interactive mockup**](</Users/me/Library/Application Support/Codealong/files/Team.html>)",
            "![Team channel](</Users/me/Library/Application Support/Codealong/files/Team-Channel.png>)",
            "![](/Users/me/Library/Application%20Support/Codealong/files/Team-DM.png \"In the dark\")",
            "![again](</Users/me/Library/Application Support/Codealong/files/Team-Channel.png>) ![web](https://example.com/a.png) ![rel](shots/a.png)",
            "![url](file:///tmp/kestrel%20after.png) `![code](/tmp/in-code.png)` ![doc](/tmp/notes.pdf)",
            "![bare spaces](/tmp/two words.jpg)",
            "```",
            "![fenced](/tmp/in-fence.png)",
            "```",
            "```carousel",
            "![Light](/tmp/light.png)",
            "<!-- slide -->",
            "![Dark](/tmp/dark.png)",
            "```",
            "```carousel",
            "![Unfinished](/tmp/unfinished.png)",
        ]
        .join("\n");
        assert_eq!(
            shown_pictures(&md),
            vec![
                "/Users/me/Library/Application Support/Codealong/files/Team-Channel.png",
                "/Users/me/Library/Application Support/Codealong/files/Team-DM.png",
                "/tmp/kestrel after.png",
                "/tmp/two words.jpg",
                "/tmp/light.png",
                "/tmp/dark.png",
            ]
        );
    }

    #[test]
    /// What a reply names that its Mac has said is there opens on a tap where it's written: as code,
    /// or as a link or a picture from a folder; what isn't there reads as it did.
    fn a_reply_links_to_the_files_it_names_once_they_are_there() {
        let named = |written: &str, path: &str, index: u32| crate::SentFile { index, cursor: 40, n: 1, shown: true, written: written.into(), ..crate::SentFile::of(path) };
        let files = vec![
            named("src/pay.rs", "/w/shop/src/pay.rs", 0),
            named("~/notes.md", "/Users/me/notes.md", 1),
            named("docs/plan b.md", "/w/shop/docs/plan b.md", 2),
            named("img/hero.png", "/w/shop/img/hero.png", 3),
            named("out/", "/w/shop/out/", 4),
        ];
        let says = |md: &str| markdown_with_files(md.into(), files.clone(), None).into_iter().map(|p| p.block).collect::<Vec<_>>();
        assert_eq!(says("In `src/pay.rs:42`, as `~/notes.md` and [the plan](docs/plan%20b.md#L4) say; `src/gone.rs` and `out/` too."), [para(
            "In [`src/pay.rs:42`](codealong://sent/40/1/0?line=42), as [`~/notes.md`](codealong://sent/40/1/1) and [the plan](codealong://sent/40/1/2?line=4) say; `src/gone.rs` and [`out/`](codealong://sent/40/1/4) too."
        )]);
        assert_eq!(says("Now: ![Hero](./img/hero.png \"Hero\") and ![gone](img/gone.png)."), [
            para("Now:"),
            MdBlock::Picture { file: files[3].clone(), alt: "Hero".into() },
            para("and *gone*."),
        ]);
        // One under home isn't the project's own of that name, and a folder opens linked by its path.
        let two = vec![named("README.md", "/w/shop/README.md", 0), named("/tmp/build", "/tmp/build/", 1)];
        let under_home = vec![named("/Users/me/build", "/Users/me/build/", 0), crate::SentFile { index: 1, cursor: 40, n: 1, shown: true, ..crate::SentFile::of("/tmp/plot.png") }];
        assert_eq!(markdown_with_files("[Build](~/build), [Home](~/plot.png), `/tmp/plot.png`".into(), under_home, None)[0].block, para("[Build](codealong://sent/40/1/0), Home, [`/tmp/plot.png`](codealong://sent/40/1/1)"));
        let shared = vec![named("/Users/Shared/build", "/Users/Shared/build/", 0), named("/Users/me/build", "/Users/me/build/", 1)];
        assert_eq!(markdown_with_files("[Shared](/Users/Shared/build), [Mine](~/build)".into(), shared, None)[0].block, para("[Shared](codealong://sent/40/1/0), [Mine](codealong://sent/40/1/1)"));
        assert_eq!(markdown_with_files("[Home](~/README.md), `README.md`, [Build](/tmp/build)".into(), two, None)[0].block, para("Home, [`README.md`](codealong://sent/40/1/0), [Build](codealong://sent/40/1/1)"));
        assert_eq!(says("[see `src/pay.rs`](https://example.com)"), [para("[see `src/pay.rs`](https://example.com)")], "no link inside another");
        assert_eq!(markdown("In `src/pay.rs`.".into())[0].block, para("In `src/pay.rs`."));
        assert_eq!(link_targets("[a](/tmp/a.md) ![b](/tmp/b.png) `[c](/tmp/c)` \\[d](/tmp/d) [e](<my notes/e.md> \"E\")"), ["/tmp/a.md", "my notes/e.md"]);
    }

    #[test]
    /// A paragraph is cut around the pictures its Mac answers for, each a block in its place with
    /// what it's called; one its Mac doesn't (no `shown` file: a Mac from before 0.53), or one in a
    /// link, stays as its words.
    fn a_reply_shows_its_pictures_in_their_places() {
        let channel = "/Users/me/Library/Application Support/Codealong/files/Team-Channel.png";
        let dm = "/tmp/Team DM.png";
        let picture = |path: &str, index: u32| crate::SentFile { index, cursor: 40, n: 1, shown: true, ..crate::SentFile::of(path) };
        let files = vec![picture(channel, 0), picture(dm, 1)];
        let src = format!("Here it is: ![Team channel](<{channel}>) and **after** it.\n\n![](/tmp/Team%20DM.png)\n\n[![linked](<{channel}>)](https://example.com) `![code](<{channel}>)`");
        let blocks: Vec<MdBlock> = markdown_with_files(src.clone(), files.clone(), None).into_iter().map(|p| p.block).collect();
        assert_eq!(
            blocks[..4],
            [
                MdBlock::Paragraph { text: "Here it is:".into() },
                MdBlock::Picture { file: files[0].clone(), alt: "Team channel".into() },
                MdBlock::Paragraph { text: "and **after** it.".into() },
                MdBlock::Picture { file: files[1].clone(), alt: String::new() },
            ]
        );
        // The linked one and the one in code are words of the last paragraph, as before.
        assert!(matches!(&blocks[4..], [MdBlock::Paragraph { text }] if text.contains("*linked*") && text.contains("`![code]")));
        // One it links too is drawn in place all the same, asked for by its place among its files.
        let linked = crate::SentFile { shown: false, ..picture(channel, 0) };
        let drawn: Vec<MdBlock> = markdown_with_files(format!("![Team channel](<{channel}>) [Download](<{channel}>)"), vec![linked.clone()], None).into_iter().map(|p| p.block).collect();
        assert_eq!(drawn[0], MdBlock::Picture { file: linked, alt: "Team channel".into() });
        // Without its files (a Mac from before 0.53), each is its words.
        assert!(markdown(src).iter().all(|p| !matches!(p.block, MdBlock::Picture { .. })));
        // In a list, an item keeps its words and its pictures go under it, the list going on after.
        let list = format!("1. Before: ![Team channel](<{channel}>)\n2. ![](/tmp/Team%20DM.png)\n3. The rest");
        let parts = markdown_with_files(list, files.clone(), None);
        let said: Vec<(u8, MdBlock)> = parts.into_iter().map(|p| (p.depth, p.block)).collect();
        assert_eq!(
            said,
            vec![
                (0, MdBlock::List { ordered: true, start: 1, items: vec!["Before:".into()] }),
                (1, MdBlock::Picture { file: files[0].clone(), alt: "Team channel".into() }),
                (0, MdBlock::List { ordered: true, start: 2, items: vec![String::new()] }),
                (1, MdBlock::Picture { file: files[1].clone(), alt: String::new() }),
                (0, MdBlock::List { ordered: true, start: 3, items: vec!["The rest".into()] }),
            ]
        );
        // Words between its pictures stay between them, under the item's first words.
        let between = format!("- Before: ![](<{channel}>) After: ![](/tmp/Team%20DM.png)\n- Next");
        let said: Vec<(u8, MdBlock)> = markdown_with_files(between, files.clone(), None).into_iter().map(|p| (p.depth, p.block)).collect();
        assert_eq!(
            said,
            vec![
                (0, MdBlock::List { ordered: false, start: 1, items: vec!["Before:".into()] }),
                (1, MdBlock::Picture { file: files[0].clone(), alt: String::new() }),
                (1, MdBlock::Paragraph { text: "After:".into() }),
                (1, MdBlock::Picture { file: files[1].clone(), alt: String::new() }),
                (0, MdBlock::List { ordered: false, start: 2, items: vec!["Next".into()] }),
            ]
        );
        // A list numbered as far as it goes doesn't overflow.
        let last = markdown_with_files(format!("4294967295. ![x](<{channel}>)"), files.clone(), None);
        assert!(matches!(last[0].block, MdBlock::List { start: 4294967295, .. }));
        // So does one with an item under its last number.
        assert!(matches!(markdown("4294967295. Parent\n   - Child\n4294967296. Next".into())[0].block, MdBlock::List { start: 4294967295, .. }));
        assert_eq!(description_line("4294967295. Parent\n  - Child"), "Parent Child");
    }

    #[test]
    fn local_file_links_resolve_against_sent_files_and_stay_plain_without_them() {
        let brief = "/Users/me/Library/Application Support/Codealong/files/northwind/brief (final).pdf";
        let zip = "/Users/me/Library/Application Support/Codealong/files/northwind/datasets.zip";
        let guide = "/Users/me/guides/setup.md";
        let files = vec![
            crate::SentFile { path: brief.into(), name: "brief (final).pdf".into(), folder: "~/Library/Application Support/Codealong/files/northwind".into(), kind: crate::FileKind::Other, cursor: 500, n: 0, index: 0, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: zip.into(), name: "datasets.zip".into(), folder: "~/Library/Application Support/Codealong/files/northwind".into(), kind: crate::FileKind::Other, cursor: 500, n: 0, index: 1, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: guide.into(), name: "setup.md".into(), folder: "~/guides".into(), kind: crate::FileKind::Other, cursor: 500, n: 0, index: 2, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
        ];
        let src = format!(
            "**[View comparison](<{brief}>)**\n[Download](<{zip}> \"ZIP\")\n[Notes](file:///Users/me/Library/Application%20Support/Codealong/files/northwind/brief%20(final).pdf#L1)\n[Guide](~/guides/setup.md)\n[Other](/Users/me/not-sent.pdf)"
        );
        // With `files`, matching local links rewrite to `codealong://sent/<cursor>/<n>/<index>`.
        let parts = markdown_with_files(src.clone(), files.clone(), None);
        assert_eq!(
            parts,
            vec![MdPart {
                depth: 0,
                block: MdBlock::Paragraph {
                    text: "**[View comparison](codealong://sent/500/0/0)** [Download](codealong://sent/500/0/1) [Notes](codealong://sent/500/0/0?line=1) [Guide](codealong://sent/500/0/2) Other".into(),
                },
            }]
        );
        // Without `files` (e.g. an older Mac), local file links stay plain text.
        assert_eq!(
            markdown(src),
            vec![MdPart { depth: 0, block: MdBlock::Paragraph { text: "**View comparison** Download Notes Guide Other".into() } }]
        );
        // `sent_link` parses `codealong://sent/<cursor>/<n>/<index>` and rejects everything else.
        assert_eq!(sent_link("codealong://sent/500/0/1".into()), Some(SentLink { cursor: 500, n: 0, index: 1, line: None }));
        assert_eq!(sent_link("codealong://sent/500/0/1?line=42".into()), Some(SentLink { cursor: 500, n: 0, index: 1, line: Some(42) }));
        for (raw, line) in [("src/pay.rs:42", Some(42)), ("/w/pay.rs:42:7", Some(42)), ("docs/plan%20b.md#L4", Some(4)), ("</w/a b.md#L12-L20>", Some(12)), ("docs/plan.md#rooms", None), ("a.md:0", None), ("a.md", None), ("C:/w/a.md", None)] {
            assert_eq!(line_named(raw), line, "{raw}");
        }
        assert_eq!(sent_link_to(files[1].clone()), "codealong://sent/500/0/1");
        assert_eq!(sent_link("codealong://sent/500/0".into()), None);
        assert_eq!(sent_link("codealong://session/claude:work:k".into()), None);
    }

    #[test]
    fn local_file_links_handle_unicode_percent_titles_root_home_and_blocks() {
        let jp = "/tmp/日本.pdf";
        let accented = "/tmp/aé.pdf";
        let pct = "/tmp/100%.pdf";
        let root_doc = "/root/docs/spec.md";
        let src_file = "/Users/me/app/src/main.rs";
        let files = vec![
            crate::SentFile { path: jp.into(), name: "日本.pdf".into(), folder: "/tmp".into(), kind: crate::FileKind::Other, cursor: 10, n: 0, index: 0, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: accented.into(), name: "aé.pdf".into(), folder: "/tmp".into(), kind: crate::FileKind::Other, cursor: 10, n: 0, index: 1, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: pct.into(), name: "100%.pdf".into(), folder: "/tmp".into(), kind: crate::FileKind::Other, cursor: 10, n: 0, index: 2, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: root_doc.into(), name: "spec.md".into(), folder: "/root/docs".into(), kind: crate::FileKind::Other, cursor: 10, n: 0, index: 3, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: src_file.into(), name: "main.rs".into(), folder: "~/app/src".into(), kind: crate::FileKind::Other, cursor: 10, n: 0, index: 4, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
        ];
        // Non-ASCII targets (both matched and unmatched), stray `%`, titles with `)`, `/root` home,
        // `:line:col` suffixes, and unbalanced `(` inside titles or destinations must never panic.
        let md = [
            "# [Spec](~/docs/spec.md)",
            "",
            "- [JP](/tmp/日本.pdf) and [Rel](docs/日本語.md)",
            "- [Accented](</tmp/aé.pdf> \"Data (v2)\")",
            "- [Pct](file:///tmp/100%.pdf)",
            "- [Web](https://example.com \"a (b\") and [Unbal](/tmp/a(1.pdf)",
            "",
            "| File | Link |",
            "| --- | --- |",
            "| Code | [main.rs](/Users/me/app/src/main.rs:12:4) |",
        ]
        .join("\n");
        let got = markdown_with_files(md, files, None);
        assert_eq!(
            got,
            vec![
                MdPart { depth: 0, block: MdBlock::Heading { level: 1, text: "[Spec](codealong://sent/10/0/3)".into() } },
                MdPart {
                    depth: 0,
                    block: MdBlock::List {
                        ordered: false,
                        start: 1,
                        items: vec![
                            "[JP](codealong://sent/10/0/0) and Rel".into(),
                            "[Accented](codealong://sent/10/0/1)".into(),
                            "[Pct](codealong://sent/10/0/2)".into(),
                            "[Web](https://example.com \"a (b\") and [Unbal](/tmp/a(1.pdf)".into(),
                        ],
                    },
                },
                MdPart {
                    depth: 0,
                    block: MdBlock::Table {
                        align: vec![MdAlign::Plain, MdAlign::Plain],
                        head: cells_of(&["File", "Link"]),
                        rows: vec![cells_of(&["Code", "[main.rs](codealong://sent/10/0/4?line=12)"])],
                    },
                },
            ]
        );
    }

    #[test]
    fn malformed_links_preserve_reply_text_and_tilde_prefers_home_directory() {
        // Unquoted spaces and unbalanced `(` must not swallow subsequent reply text.
        assert_eq!(
            inline("[a](docs/My File's notes.md) is done. It's here (see the list) ok"),
            "[a](docs/My File's notes.md) is done. It's here (see the list) ok"
        );
        assert_eq!(
            inline("[a](/tmp/a(1.pdf) and the rest (see below) ok"),
            "[a](/tmp/a(1.pdf) and the rest (see below) ok"
        );
        // An image whose path contains spaces still renders its alt text in italics.
        assert_eq!(inline("![shot](/Users/me/My Docs/shot.png) ok"), "*shot* ok");
        // `~/README.md` must match `/Users/me/README.md`, not `/Users/me/projects/app/README.md`.
        let app_readme = "/Users/me/projects/app/README.md";
        let home_readme = "/Users/me/README.md";
        let files = vec![
            crate::SentFile { path: app_readme.into(), name: "README.md".into(), folder: "~/projects/app".into(), kind: crate::FileKind::Other, cursor: 20, n: 0, index: 0, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
            crate::SentFile { path: home_readme.into(), name: "README.md".into(), folder: "~".into(), kind: crate::FileKind::Other, cursor: 20, n: 0, index: 1, shown: false, entry: String::new(), written: String::new(), changed: 0, asked: false },
        ];
        assert_eq!(
            inline_with("[App](/Users/me/projects/app/README.md) and [Home](~/README.md)", Settle { files: &files, ..Settle::default() }),
            "[App](codealong://sent/20/0/0) and [Home](codealong://sent/20/0/1)"
        );
    }

    /// A bot an agent names, as the codealong skill has it written since 2026-12-06: a link to it,
    /// bare, or its handle or id alone in code. A schedule's link stays words, as a todo's does.
    #[test]
    fn a_bot_an_agent_names_is_a_link_to_it() {
        assert_eq!(inline("Ask [Ops watch](codealong://bot/ops-watch)."), "Ask [Ops watch](codealong://bot/ops-watch).");
        assert_eq!(inline("Ask codealong://bot/ops-watch."), "Ask [codealong://bot/ops-watch](codealong://bot/ops-watch).");
        assert_eq!(inline("`bot:ops-watch` or `b-0a1b2c3d`"), "[`bot:ops-watch`](codealong://bot/ops-watch) or [`b-0a1b2c3d`](codealong://bot/b-0a1b2c3d)");
        assert_eq!(inline("`bot:Ops` `bot:` `b-short` `bot:a b`"), "`bot:Ops` `bot:` `b-short` `bot:a b`");
        assert_eq!(inline("[Main CI](codealong://schedule/s-0a1b2c3d) `s-0a1b2c3d`"), "Main CI `s-0a1b2c3d`");
        assert_eq!(inline("codealong://bot/ alone"), "codealong://bot/ alone");
        assert_eq!(bot_link_name("codealong://bot/ops-watch/"), Some("ops-watch".into()));
        assert_eq!(bot_link_name("codealong://session/claude:work:k"), None);
        assert!(one_line("Ask codealong://bot/ops-watch").1);
    }

    #[test]
    fn bold_and_italics_open_where_a_glob_cant() {
        // Globs and paths written without backticks read as written.
        assert_eq!(inline("apps/*, libs/*"), "apps/\\*, libs/\\*");
        assert_eq!(inline("*.ts and Button*.tsx"), "\\*.ts and Button\\*.tsx");
        assert_eq!(inline("src/**/*.ts"), "src/\\*\\*/\\*.ts");
        assert_eq!(inline("2*3*4"), "2\\*3\\*4");
        assert_eq!(inline("snake_case and _private_"), "snake\\_case and \\_private\\_");
        // Bold can be part of a word; italics and underscores can't start after a letter.
        assert_eq!(inline("light**house** and a*b*"), "light**house** and a\\*b\\*");
        assert_eq!(inline("__init__ and a__b__"), "__init__ and a\\_\\_b\\_\\_");
        // Marks inside one another, and a bold that holds an italic, which isn't one.
        assert_eq!(inline("__very *important*__"), "__very *important*__");
        assert_eq!(inline("**the *our* part**"), "\\*\\*the *our* part\\*\\*");
        // What they hold ends on no space, and nothing in code is a mark.
        assert_eq!(inline("*not *this"), "\\*not \\*this");
        assert_eq!(inline("`a*b*c` *it*"), "`a*b*c` *it*");
        // A mark escaped already stays escaped once, so it shows as itself, without a backslash;
        // a backslash before anything else is a backslash.
        assert_eq!(inline("\\*literal\\* and \\_x\\_ and \\\\"), "\\*literal\\* and \\_x\\_ and \\\\");
        assert_eq!(inline("C:\\Users\\me"), "C:\\Users\\me");
    }

    #[test]
    fn a_prompt_reads_as_markdown_kept_as_it_was_typed() {
        let shot = "![shot](images/0123456789abcdef.png)";
        let file = "[log.txt](files/0123456789abcdef/log.txt)";
        let src = format!("{shot}\nFix **this**, see {file}:\n  indented\nlast line\n\n- one\n  wrapped\n- two\n\n> said\n> twice\n\n```\nls *.ts\n```");
        let shown: Vec<MdBlock> = prompt_markdown(src, None).into_iter().map(|p| p.block).collect();
        assert_eq!(
            shown,
            [
                // Its lines stay lines, with their indentation; the image goes with its line.
                para("Fix **this**, see log.txt:\n  indented\nlast line"),
                list(false, 1, &["one\nwrapped", "two"]),
                MdBlock::Quote { text: "said\ntwice".into() },
                MdBlock::Code { text: "ls *.ts".into(), run: CodeRun::IfCommands },
            ]
        );
        // A kept file's name is escaped once, so its underscores show as they are.
        let files = "[test_result.txt](files/0123456789abcdef/test_result.txt) and [__init__.py](files/0123456789abcdef/__init__.py)";
        assert_eq!(prompt_markdown(files.into(), None).into_iter().map(|p| p.block).collect::<Vec<_>>(), [para("test\\_result.txt and \\_\\_init\\_\\_.py")]);
        // A reply's lines are joined, as before.
        assert_eq!(blocks("one\n  two"), [para("one two")]);
        // Only images: no words to show.
        assert_eq!(prompt_markdown(shot.into(), None), []);
    }

    #[test]
    fn a_prompt_to_edit_keeps_its_files_as_written_and_takes_its_images_apart() {
        let shot = "![shot](images/0123456789abcdef.png)";
        let file = "[log.txt](files/0123456789abcdef/log.txt)";
        let e = prompt_edit(format!("{shot}\nFix it, see {file}.\n{shot}\nThen https://example.com"));
        // The words as written, the file still referred to; the image's lines go with it.
        assert_eq!(e.words, format!("Fix it, see {file}.\nThen https://example.com"));
        assert_eq!(e.images.len(), 2);
        assert_eq!((e.images[0].name.as_str(), e.images[0].path.as_str(), e.images[0].reference.as_str()), ("shot", "images/0123456789abcdef.png", shot));
        // One in the middle of a line leaves the rest of the line as it was.
        assert_eq!(prompt_edit(format!("Before {shot} after")).words, "Before  after");
    }

    #[test]
    fn a_prompt_shows_as_written_with_its_links_and_what_was_kept_for_it() {
        let parts = prompt_parts("Fix **this**:\n```\nls\n```\nSee https://example.com/a. ![shot](images/0123456789abcdef.png) [log.txt](files/0123456789abcdef/log.txt) [x](src/x.rs)".into());
        let kinds: Vec<(PromptPartKind, &str)> = parts.iter().map(|p| (p.kind, p.text.as_str())).collect();
        assert_eq!(
            kinds,
            [
                // Markdown in a prompt stays as written; only what Codealong kept and web links
                // are anything else.
                (PromptPartKind::Text, "Fix **this**:\n```\nls\n```\nSee "),
                (PromptPartKind::Link, "https://example.com/a"),
                (PromptPartKind::Text, ". "),
                (PromptPartKind::Image, "shot"),
                (PromptPartKind::Text, " "),
                (PromptPartKind::File, "log.txt"),
                (PromptPartKind::Text, " [x](src/x.rs)"),
            ]
        );
        // An image link that isn't one Codealong kept is text.
        assert_eq!(prompt_parts("![a](images/b.png)".into())[0].kind, PromptPartKind::Text);
        assert_eq!(prompt_parts("![](images/0123456789abcdef.jpg)".into())[0].text, "image");
        // An image says where its Mac keeps it, to read it from there.
        assert_eq!(parts[3].url.as_deref(), Some("images/0123456789abcdef.png"));
    }

    #[test]
    fn a_tools_output_keeps_every_character_with_its_links() {
        let spans = linked_output(r#"{"url":"https://example.com/x","ok":true} see http://a.b/c."#.into());
        let urls: Vec<&str> = spans.iter().filter_map(|s| s.url.as_deref()).collect();
        assert_eq!(urls, ["https://example.com/x", "http://a.b/c"]);
        assert_eq!(spans.iter().map(|s| s.text.as_str()).collect::<String>(), r#"{"url":"https://example.com/x","ok":true} see http://a.b/c."#);
        // A PR's link in output reads as written.
        assert_eq!(linked_output("https://github.com/acme/app/pull/3".into())[0].text, "https://github.com/acme/app/pull/3");
        assert_eq!(linked_output("no links".into()), [TextSpan { text: "no links".into(), url: None }]);
        assert_eq!(linked_output("http://".into()), [TextSpan { text: "http://".into(), url: None }]);
    }
}
