//! The few HTML tags agents write in their Markdown for what Markdown has no way to say, as the
//! Mac reads them (the main repo's `src/markdownHtml.ts`): a line break (`<br>`), and a list inside
//! a table's cell (`<ul>`, `<ol>`, `<li>`). Any other tag, one with attributes, and a list that
//! doesn't read as one are left as written, since what looks like a tag is as often a word
//! (`Array<B>`) and nothing an agent says may go missing. So is all of a code span, a tag written
//! not to be one (`\<br>`), what a Codex directive holds, and all of a prompt of yours, which shows
//! as you typed it.

use crate::directives;
use crate::md::{past_code_span, MdBlock, MdPart};

/// How many lists one in another are read in a cell. One further in leaves the cell as written.
const DEEP: usize = 8;

/// A reply's words with each `<br>` in them a line break, which Swift draws as one, but for one at
/// either end, which parts them from nothing.
pub(crate) fn with_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, (), len)) = next_tag(rest, br) {
        // The spaces around it would show, as the Mac's page doesn't show them.
        out.push_str(rest[..at].trim_end_matches(' '));
        out.push('\n');
        rest = rest[at + len..].trim_start_matches(' ');
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// A line of nothing but `<br>`, which is a gap between paragraphs as a blank line is.
pub(crate) fn is_break_line(line: &str) -> bool {
    let mut rest = line.trim();
    let mut any = false;
    while let Some(((), len)) = br(rest) {
        rest = rest[len..].trim_start();
        any = true;
    }
    any && rest.is_empty()
}

/// A reply's table cell: its words with their line breaks, or the lists in it and the words around
/// them, laid out as a reply's are (`MdPart`).
pub(crate) fn cell(text: &str) -> Vec<MdPart> {
    let mut out = Vec::new();
    match lists_in(text) {
        Some(nodes) => lay(nodes, 0, &mut out),
        None => out.push(words(0, with_breaks(text))),
    }
    out
}

/// A cell of a prompt, or any other that's only its words.
pub(crate) fn words(depth: u8, text: String) -> MdPart {
    MdPart { depth, block: MdBlock::Paragraph { text } }
}

/// What a cell or an item in it holds.
enum Node {
    Words(String),
    List(List),
}

struct List {
    ordered: bool,
    items: Vec<Vec<Node>>,
    /// Whether its last item is open, for what comes next to go in.
    item: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Tag {
    List { ordered: bool },
    Item,
}

/// A cell's lists and the words around them, or none when it has none, or its tags don't make one
/// (`use <li> here`, words between two items). One that's never closed is a list all the same: a
/// reply shows as it's written.
fn lists_in(cell: &str) -> Option<Vec<Node>> {
    let mut out = Vec::new();
    // The lists open where it's read to, the innermost last.
    let mut open: Vec<List> = Vec::new();
    let mut rest = cell;
    let mut found = false;
    while let Some((at, (closes, tag), len)) = next_tag(rest, list_tag) {
        found = true;
        say(&rest[..at], &mut open, &mut out)?;
        rest = &rest[at + len..];
        match (tag, closes) {
            (Tag::Item, false) => {
                let top = open.last_mut()?;
                top.items.push(Vec::new());
                top.item = true;
            }
            (Tag::Item, true) => {
                let top = open.last_mut().filter(|l| l.item)?;
                top.item = false;
            }
            (Tag::List { ordered }, false) => {
                if open.len() == DEEP || open.last().is_some_and(|l| !l.item) {
                    return None;
                }
                open.push(List { ordered, items: Vec::new(), item: false });
            }
            (Tag::List { ordered }, true) => {
                if open.last()?.ordered != ordered {
                    return None;
                }
                close(&mut open, &mut out)?;
            }
        }
    }
    if !found {
        return None;
    }
    say(if open.is_empty() { rest } else { without_unfinished_tag(rest) }, &mut open, &mut out)?;
    while !open.is_empty() {
        close(&mut open, &mut out)?;
    }
    Some(out)
}

/// Where what's read next goes: the open item, or the cell outside any list. None between items.
fn place<'a>(open: &'a mut [List], out: &'a mut Vec<Node>) -> Option<&'a mut Vec<Node>> {
    match open.last_mut() {
        None => Some(out),
        Some(l) if l.item => l.items.last_mut(),
        Some(_) => None,
    }
}

fn say(text: &str, open: &mut [List], out: &mut Vec<Node>) -> Option<()> {
    let text = with_breaks(text);
    if !text.is_empty() {
        place(open, out)?.push(Node::Words(text));
    }
    Some(())
}

/// Closes the innermost list, which has to have an item.
fn close(open: &mut Vec<List>, out: &mut Vec<Node>) -> Option<()> {
    let list = open.pop().filter(|l| !l.items.is_empty())?;
    place(open, out)?.push(Node::List(list));
    Some(())
}

/// Lays a cell's words and lists out as `md::parts` does a reply's: an item's first words on its
/// row, what else it holds under it a level in, and the list going on after.
fn lay(nodes: Vec<Node>, depth: u8, out: &mut Vec<MdPart>) {
    for node in nodes {
        let list = match node {
            Node::Words(text) => {
                out.push(words(depth, text));
                continue;
            }
            Node::List(list) => list,
        };
        let ordered = list.ordered;
        let mut start = 1;
        let mut items = Vec::new();
        for (n, item) in (2..).zip(list.items) {
            let mut held = item.into_iter().peekable();
            items.push(match held.next_if(|h| matches!(h, Node::Words(_))) {
                Some(Node::Words(text)) => text,
                _ => String::new(),
            });
            if held.peek().is_some() {
                out.push(MdPart { depth, block: MdBlock::List { ordered, start, items: std::mem::take(&mut items) } });
                lay(held.collect(), depth + 1, out);
                start = n;
            }
        }
        if !items.is_empty() {
            out.push(MdPart { depth, block: MdBlock::List { ordered, start, items } });
        }
    }
}

/// The first tag in `s` as `read` reads one where it starts: where that is, what it is, and how long
/// it's written. None is read in what's whole as it's written: a code span, an escape, and a
/// directive among the words, whose prompt goes to the session's box as it's written.
fn next_tag<T>(s: &str, read: impl Fn(&str) -> Option<(T, usize)>) -> Option<(usize, T, usize)> {
    let mut i = 0;
    while let Some(at) = s[i..].find(['\\', '`', ':', '<']).map(|n| i + n) {
        let rest = &s[at..];
        i = at
            + match rest.as_bytes()[0] {
                b'\\' if rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) => 2,
                b'`' => {
                    let ticks = rest.bytes().take_while(|&b| b == b'`').count();
                    past_code_span(rest, ticks, ticks)
                }
                b':' => directives::inline_at(rest, s[..at].chars().next_back()).map_or(1, |(_, len)| len),
                _ => match read(rest) {
                    Some((tag, len)) => return Some((at, tag, len)),
                    None => 1,
                },
            };
    }
    None
}

/// `<br>`, `<br/>` or `<br />` at the start of `s`.
fn br(s: &str) -> Option<((), usize)> {
    let rest = after(s, "<br")?.trim_start();
    let rest = rest.strip_prefix('/').unwrap_or(rest).strip_prefix('>')?;
    Some(((), s.len() - rest.len()))
}

/// A list's tag at the start of `s`, and whether it closes one.
fn list_tag(s: &str) -> Option<((bool, Tag), usize)> {
    let rest = s.strip_prefix('<')?;
    let (closes, rest) = rest.strip_prefix('/').map_or((false, rest), |r| (true, r));
    let (tag, rest) = [("ul", Tag::List { ordered: false }), ("ol", Tag::List { ordered: true }), ("li", Tag::Item)].into_iter().find_map(|(name, tag)| Some((tag, after(rest, name)?)))?;
    let rest = rest.trim_start().strip_prefix('>')?;
    Some(((closes, tag), s.len() - rest.len()))
}

/// What follows `start` in `s`, in either case.
fn after<'a>(s: &'a str, start: &str) -> Option<&'a str> {
    s.get(..start.len()).filter(|h| h.eq_ignore_ascii_case(start)).map(|_| &s[start.len()..])
}

/// A cell still being written, without the one of those tags it ends partway through.
fn without_unfinished_tag(s: &str) -> &str {
    // An escaped one is a word's (`\<br`).
    let Some(at) = s.rfind('<').filter(|&at| !s[..at].ends_with('\\')) else { return s };
    let tag = &s[at + 1..];
    let name = tag.strip_prefix('/').unwrap_or(tag);
    if ["", "u", "ul", "o", "ol", "l", "li", "br", "br/", "br /"].iter().any(|n| name.trim_end().eq_ignore_ascii_case(n)) {
        &s[..at]
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(depth: u8, ordered: bool, start: u32, items: &[&str]) -> MdPart {
        MdPart { depth, block: MdBlock::List { ordered, start, items: items.iter().map(|i| i.to_string()).collect() } }
    }

    #[test]
    fn a_br_is_a_line_break_but_in_code_and_at_either_end() {
        assert_eq!(with_breaks("a<br>b <br/> c<BR />d"), "a\nb\nc\nd");
        assert_eq!(with_breaks("<br>a<br><br>"), "a");
        assert_eq!(with_breaks("the `<br>` tag, a <b"), "the `<br>` tag, a <b");
        // What's whole as it's written has none: a longer code span, an escape, a follow-up's prompt.
        for text in ["``a ` <br> b``", "Use \\<br> here", ":codex-followup[Fix]{prompt=\"Replace <br> with a newline\"}"] {
            assert_eq!(with_breaks(text), text);
            let item = text.replace("<br>", "<li>");
            assert_eq!(cell(&format!("<ul><li>{item}</li></ul>")), [list(0, false, 1, &[&item])]);
        }
        assert_eq!(with_breaks("a ` b<br>c"), "a ` b\nc");
        assert!(["<br>", "  <br/> <br>"].into_iter().all(is_break_line));
        assert!(!["", "a<br>", "`<br>`", "<br"].into_iter().any(is_break_line));
    }

    #[test]
    fn a_cells_lists_are_read_with_the_words_around_them() {
        assert_eq!(cell("<ul><li>a<br>b</li><li>`c`</li></ul>"), [list(0, false, 1, &["a\nb", "`c`"])]);
        assert_eq!(cell("Two: <ol> <li>a</li> <li>b</li> </ol> so far"), [words(0, "Two:".into()), list(0, true, 1, &["a", "b"]), words(0, "so far".into())]);
        // One in another is a level in, and the numbers go on after it.
        assert_eq!(cell("<ol><li>a<ul><li>x</li></ul></li><li>b</li></ol>"), [list(0, true, 1, &["a"]), list(1, false, 1, &["x"]), list(0, true, 2, &["b"])]);
        // HTML lets an item go unclosed.
        assert_eq!(cell("<ul><li>a<li>b</ul>"), [list(0, false, 1, &["a", "b"])]);
    }

    #[test]
    fn a_cells_list_is_one_as_its_written() {
        for end in ["", "<", "</", "</l", "</li>", "</li><", "</li></ul"] {
            assert_eq!(cell(&format!("<ul><li>a{end}")), [list(0, false, 1, &["a"])], "{end}");
        }
        // Only what could be one of its tags is left for when it's whole.
        for text in ["x<y", "x<li/", "show \\<br/"] {
            assert_eq!(cell(&format!("<ul><li>{text}")), [list(0, false, 1, &[text])]);
        }
        assert_eq!(cell("<ul><li>a<br /"), [list(0, false, 1, &["a"])]);
    }

    #[test]
    fn what_doesnt_read_as_a_list_stays_as_written() {
        let deep = "<ul><li>".repeat(300);
        for text in [
            "use <li> here",
            "the <ul>",
            "<ul>loose</ul>",
            "<ul><li>a</li>loose<li>b</li></ul>",
            "<ul><li>a</li></ol>",
            "a</li>",
            "<ul><ul><li>a</li></ul></ul>",
            "<ul></ul>",
            "<ol start=\"3\"><li>a</li></ol>",
            "`<ul><li>a</li></ul>`",
            "Array<B>",
            "",
            &deep,
        ] {
            assert_eq!(cell(text), [words(0, text.into())]);
        }
    }
}
