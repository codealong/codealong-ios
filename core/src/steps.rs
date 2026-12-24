//! What a tool call says in a session's conversation, as the Mac has it since 0.61 (the main repo's
//! `src/callLine.ts`): a line of its own, and, with the calls beside it, the line their run folds
//! into. A command goes by what its agent said it's for, where its harness has it say
//! (`api::Item::about`: Claude Code does for nearly every one), with the command after it: "Ran 28
//! commands" says how many, not what they did. A Mac from before sends none, and its commands go by
//! themselves, from past their setup.

use crate::turns::{action_of, Action};
use crate::Item;

/// The parts of a call's line: `words` as inline Markdown, then the `command` it ran, when it's one,
/// or in its place what went `wrong`, for one that says what it's for.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct CallLine {
    pub words: String,
    pub command: Option<String>,
    pub wrong: Option<String>,
    /// What a failed one exited with, "1".
    pub code: Option<String>,
    /// `words` are its agent's own for what the command is for, which it goes after, quieter.
    pub about: bool,
}

/// As much of a command, or of what went wrong, as a line can show.
const LINE_MAX: usize = 240;

/// `s` cut to its first `LINE_MAX` characters; whether it was longer.
fn cut(s: &str) -> (&str, bool) {
    match s.char_indices().nth(LINE_MAX) {
        Some((at, _)) => (&s[..at], true),
        None => (s, false),
    }
}

fn blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// How long what a command starts by setting up is (callLine.ts `SETUP`): the folder it goes to,
/// its shell's options, a name it gives something, with the `&&`, `;` or line end after it. None
/// where it starts with work, a value that runs a command of its own (`$(…)`) being that.
fn setup_len(s: &str) -> Option<usize> {
    let after = |word: &str| s.strip_prefix(word).filter(|r| r.starts_with(blank)).map(|r| r.trim_start_matches(blank));
    let rest = if let Some(to) = after("cd") {
        match to.chars().next()? {
            q @ ('"' | '\'') => &to[1 + to[1..].find(q)? + 1..],
            _ => {
                let end = to.find(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|')).unwrap_or(to.len());
                (end > 0).then(|| &to[end..])?
            }
        }
    } else if let Some(options) = after("set").filter(|o| {
        let mut c = o.chars();
        matches!(c.next(), Some('-' | '+')) && c.next().is_some_and(|c| c.is_ascii_alphabetic())
    }) {
        &options[options.find(['\n', ';', '&', '|']).unwrap_or(options.len())..]
    } else {
        let named = s.strip_prefix("export").filter(|r| r.starts_with(char::is_whitespace)).map_or(s, str::trim_start);
        let name = named.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|&n| n > 0 && !named.starts_with(|c: char| c.is_ascii_digit()))?;
        past_value(named[name..].strip_prefix('=')?)?
    };
    let rest = rest.trim_start_matches(blank);
    let rest = rest.strip_prefix("&&").or_else(|| rest.strip_prefix(';')).or_else(|| rest.strip_prefix('\n'))?;
    Some(s.len() - rest.trim_start().len())
}

/// What's after a value given to a name: quoted, or a word. None for one that runs a command.
fn past_value(s: &str) -> Option<&str> {
    if let Some(quoted) = s.strip_prefix('\'') {
        return Some(&quoted[quoted.find('\'')? + 1..]);
    }
    let quoted = s.strip_prefix('"');
    let value = quoted.unwrap_or(s);
    let mut chars = value.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '`' => return None,
            '$' if chars.peek().is_some_and(|(_, n)| *n == '(') => return None,
            '"' if quoted.is_some() => return Some(&value[at + 1..]),
            '"' | '\'' | '(' | ')' if quoted.is_none() => return None,
            c if quoted.is_none() && (c.is_whitespace() || matches!(c, ';' | '&' | '|')) => return Some(&value[at..]),
            _ => {}
        }
    }
    quoted.is_none().then_some("")
}

/// A command on one line, from where it starts to do something: agents open one after another with
/// the same long setup, which made a run of them read as one line over and over. The whole command
/// is in the call.
fn command_of(input: &str) -> String {
    let mut rest = input.trim();
    while let Some(len) = setup_len(rest).filter(|&n| n < rest.len()) {
        rest = &rest[len..];
    }
    let line = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    match cut(&line) {
        (start, true) => format!("{}…", start.trim_end()),
        _ => line,
    }
}

/// A word boundary each side of `word` in `line`, both in lower case.
fn has_word(line: &str, word: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.match_indices(word).any(|(at, _)| !line[..at].ends_with(part) && !line[at + word.len()..].starts_with(part))
}

/// What a line that says what went wrong has in it.
const WRONG: [&str; 19] = [
    "error", "fatal", "panicked", "failed", "failure", "not found", "no such", "no matches", "denied", "refused", "cannot", "can't", "can\u{2019}t", "couldn't", "couldn\u{2019}t", "unable", "timed out", "invalid", "unknown",
];

/// "0 errors", "no failures": a line that says none went wrong.
fn none_wrong(line: &str) -> bool {
    ["error", "errors", "failed", "failure", "failures"].iter().any(|w| has_word(line, &format!("0 {w}")) || has_word(line, &format!("no {w}")))
}

/// Why a call failed, from what it printed: the code it exited with, and the line that says what
/// went wrong. No line when none does: a command that printed what it was asked for and then exited
/// 1 (a `grep` with nothing left to find) has nothing to say.
fn why_failed(output: &str) -> (Option<String>, Option<String>) {
    let start = output.trim_start();
    let exit = start.strip_prefix("Error: ").unwrap_or(start).strip_prefix("Exit code ").and_then(|r| {
        let n = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
        (n > 0 && !r[n..].starts_with(|c: char| c.is_alphabetic() || c == '_')).then(|| (r[..n].to_string(), &r[n..]))
    });
    let (code, text) = exit.map_or((None, output), |(code, rest)| (Some(code), rest));
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    // A Python traceback says what went wrong last.
    let said = if lines.peek().is_some_and(|l| l.starts_with("Traceback (")) {
        lines.last()
    } else {
        lines.find(|l| {
            let l = l.to_lowercase();
            WRONG.iter().any(|w| has_word(&l, w)) && !none_wrong(&l)
        })
    };
    (code, said.map(|l| cut(l).0.to_string()))
}

/// The tool a call's label leads with ("Bash · `ls`"), and what comes after it.
fn labelled(text: &str) -> (&str, Option<&str>) {
    text.split_once(" \u{b7} ").map_or((text, None), |(tool, rest)| (tool, Some(rest)))
}

/// A line without what a label leaves out of it: what reads as a Markdown link is its words
/// (`[a-z](foo|bar)`, `a-z`; the engine's util.rs `strip_links`).
fn without_links(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(end) = rest[close..].find(')').map(|i| close + i) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether what went into a call, `input`, is a shell command. The Mac's windows are told so
/// (`TranscriptItem::shell`), which the feed doesn't carry, so it goes by its tool and its label: a
/// command's has its start (`cargo test --work…`), where an MCP tool with "terminal" in its name has
/// the tool's own, and its arguments are JSON. By their letters and digits alone: a label has a `'`
/// for a backtick, and is without a glob's `**` (the engine's util.rs `one_line`).
fn runs_command(text: &str, input: Option<&str>) -> bool {
    let Some(input) = input.filter(|_| action_of(text) == Action::Command) else { return false };
    let named = labelled(text).1.map(|n| n.trim().trim_matches('`').trim_end_matches('…')).unwrap_or_default();
    let line = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let arguments = input.trim_start().starts_with('{') && serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(input).is_ok();
    let named = line(named);
    !named.is_empty() && !arguments && line(&without_links(input)).contains(&named)
}

/// What a call's line shows, from its label, what it says it's for, what went in and what came out
/// (`callLine`): "Read · `main.rs`" as "Read `main.rs`", as a line that names a file reads.
pub(crate) fn call_line(text: &str, about: Option<&str>, input: Option<&str>, output: Option<&str>, failed: bool) -> CallLine {
    let (code, wrong) = if failed { why_failed(output.unwrap_or_default()) } else { (None, None) };
    let command = input.map(command_of).filter(|c| !c.is_empty());
    if let Some(about) = about.map(str::trim).filter(|a| !a.is_empty()) {
        return CallLine { words: about.to_string(), command: command.filter(|_| wrong.is_none()), wrong, code, about: true };
    }
    let (tool, named) = labelled(text);
    if let (true, Some(command)) = (runs_command(text, input), command) {
        return CallLine { words: format!("{tool} \u{b7}"), command: Some(command), wrong: None, code, about: false };
    }
    let words = match named {
        Some(named) if matches!(tool, "Read" | "Edit" | "Write") && named.starts_with('`') => format!("{tool} {named}"),
        _ => text.to_string(),
    };
    CallLine { words, command: None, wrong: None, code, about: false }
}

/// Whether a tool, by its name, runs a subagent (`runsSubagent`). Claude Code's TaskUpdate, TaskStop
/// and TaskCreate keep its task list and its background work, and ListAgents only lists: none of
/// them runs one.
pub(crate) fn runs_subagent(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    matches!(name.as_str(), "task" | "agent") || ["subagent", "sub_agent", "spawnagent", "spawn_agent"].iter().any(|w| name.contains(w))
}

/// The file a call that reads or changes one names in its label, by its name.
fn file_named(text: &str) -> Option<&str> {
    let (_, named) = labelled(text);
    named.filter(|_| matches!(action_of(text), Action::Read | Action::Edit)).and_then(|n| n.trim().strip_prefix('`')?.strip_suffix('`')).filter(|n| !n.is_empty() && !n.contains('`'))
}

/// Names as a list says them: the first two, and how many more.
fn listed(names: &[&str]) -> String {
    match names {
        [a, b, rest @ ..] if !rest.is_empty() => format!("{a}, {b} and {} more", rest.len()),
        names => names.join(" and "),
    }
}

/// What a run of calls did, in the order it did it, as phrases of inline Markdown (`phrasesOf`):
/// each command by what it was for, files read one after another as one phrase. None when most of
/// its commands don't say what they're for (Codex's, or a Mac's from before they did), whose run
/// says how many it ran instead (turns.rs `summarize`).
pub(crate) fn phrases_of(calls: &[&Item]) -> Vec<String> {
    let says = |c: &Item| c.line.as_ref().is_some_and(|l| l.about);
    let commands = calls.iter().filter(|c| says(c) || runs_command(&c.text, c.input.as_deref())).count();
    if calls.iter().filter(|c| says(c)).count() * 2 < commands {
        return Vec::new();
    }
    let mut said: Vec<String> = Vec::new();
    let mut read: Vec<&str> = Vec::new();
    fn flush(read: &mut Vec<&str>, said: &mut Vec<String>) {
        if !read.is_empty() {
            said.push(format!("Read {}", crate::md::escaped(&listed(read))));
            read.clear();
        }
    }
    for c in calls {
        let (tool, named) = labelled(&c.text);
        let file = file_named(&c.text);
        if let (Some(name), "Read") = (file, tool) {
            if !read.contains(&name) {
                read.push(name);
            }
            continue;
        }
        let phrase = match (&c.line, file, named) {
            (Some(l), _, _) if l.about => l.words.clone(),
            (_, Some(name), _) => format!("{} {}", crate::md::escaped(tool), crate::md::escaped(name)),
            // A subagent's line is what it was asked for.
            (_, _, Some(asked)) if runs_subagent(tool) => asked.to_string(),
            _ => continue,
        };
        flush(&mut read, &mut said);
        if said.last() != Some(&phrase) {
            said.push(phrase);
        }
    }
    flush(&mut read, &mut said);
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As callLine.test.ts has them.
    #[test]
    fn a_command_goes_from_past_its_setup() {
        for (input, line) in [
            ("cd /Users/me/projects/northwind-app && cargo test", "cargo test"),
            ("cd \"/Users/me/my app\"; ls -la", "ls -la"),
            ("set -euo pipefail\ncd app\nnpm test", "npm test"),
            ("export PATH=\"$HOME/bin:$PATH\" && make", "make"),
            ("KEY='a b'; N=3; echo $KEY", "echo $KEY"),
            // A value that runs a command of its own is work, and stays.
            ("SHA=$(git rev-parse HEAD); echo $SHA", "SHA=$(git rev-parse HEAD); echo $SHA"),
            ("SHA=\"$(git rev-parse HEAD)\" && echo", "SHA=\"$(git rev-parse HEAD)\" && echo"),
            // Setup alone is what it does; so are a bare `cd` and `set -- a b`.
            ("cd app", "cd app"),
            ("cd && ls", "cd && ls"),
            ("set -- a b; echo $1", "set -- a b; echo $1"),
            ("cdk deploy && ls", "cdk deploy && ls"),
            ("FOO=1 make", "FOO=1 make"),
            ("ls\n  -la   src", "ls -la src"),
        ] {
            assert_eq!(command_of(input), line, "{input}");
        }
        let long = command_of(&"x".repeat(400));
        assert_eq!((long.chars().count(), long.ends_with('…')), (LINE_MAX + 1, true));
    }

    #[test]
    fn a_failure_says_its_line_and_code() {
        let why = |s: &str| why_failed(s);
        assert_eq!(why("Exit code 101\n   Compiling app\nerror[E0425]: cannot find value `x`\nwarning: unused"), (Some("101".into()), Some("error[E0425]: cannot find value `x`".into())));
        assert_eq!(why("Error: Exit code 2\nls: /nope: No such file or directory"), (Some("2".into()), Some("ls: /nope: No such file or directory".into())));
        // It printed what it was asked for, and says nothing went wrong.
        assert_eq!(why("Exit code 1\nsrc/a.rs\nsrc/b.rs"), (Some("1".into()), None));
        assert_eq!(why("0 errors, 3 warnings\nno failures"), (None, None));
        assert_eq!(why("terror and unerring"), (None, None));
        assert_eq!(why("Traceback (most recent call last):\n  File \"a.py\", line 1\nKeyError: 'x'"), (None, Some("KeyError: 'x'".into())));
        assert_eq!(why(""), (None, None));
    }

    #[test]
    fn a_calls_line_says_what_its_for() {
        let line = |text: &str, about: Option<&str>, input: Option<&str>, output: Option<&str>, failed: bool| call_line(text, about, input, output, failed);
        let said = line("Bash \u{b7} `cd app && cargo test`", Some("Run the tests"), Some("cd app && cargo test"), Some("ok"), false);
        assert_eq!((said.words.as_str(), said.command.as_deref(), said.wrong, said.code, said.about), ("Run the tests", Some("cargo test"), None, None, true));
        // Failed, what went wrong takes the command's place, where a line says it.
        let failed = line("Bash \u{b7} `cargo test`", Some("Run the tests"), Some("cargo test"), Some("Exit code 101\nerror: no such crate"), true);
        assert_eq!((failed.command, failed.wrong.as_deref(), failed.code.as_deref()), (None, Some("error: no such crate"), Some("101")));
        let quiet = line("Bash \u{b7} `grep x`", Some("Look for x"), Some("grep x"), Some("Exit code 1"), true);
        assert_eq!((quiet.command.as_deref(), quiet.wrong, quiet.code.as_deref()), (Some("grep x"), None, Some("1")));
        // One that doesn't say, from past its setup.
        let bare = line("Bash \u{b7} `cd app && cargo…`", None, Some("cd app && cargo test"), None, false);
        assert_eq!((bare.words.as_str(), bare.command.as_deref(), bare.about), ("Bash \u{b7}", Some("cargo test"), false));
        // A tool that only has "terminal" in its name keeps its own, as does a command given as
        // arguments.
        for (text, input) in [("terminal \u{b7} `list_tabs`", "{}"), ("run_command \u{b7} `ls`", "{\"CommandLine\": \"ls\"}"), ("terminal \u{b7} list_tabs", "main")] {
            let tool = line(text, None, Some(input), None, false);
            assert_eq!((tool.words.as_str(), tool.command), (text, None));
        }
        for (text, input) in [("Bash \u{b7} `echo 'hi' && cargo te…`", "echo `hi` &&\n  cargo test"), ("Bash \u{b7} `rg --glob '/*.swift' needle`", "rg --glob '**/*.swift' needle"), ("Bash \u{b7} `grep -rn 'see the notes' docs`", "grep -rn 'see [the notes](notes.md)' docs"), ("Bash \u{b7} `rg 'a-z' src`", "rg '[a-z](foo|bar)' src")] {
            assert!(runs_command(text, Some(input)), "{input}");
        }
        assert_eq!(line("Read \u{b7} `main.rs`", None, Some("/a/main.rs"), None, false).words, "Read `main.rs`");
        assert_eq!(line("Grep \u{b7} `x`", None, Some("x"), None, false), CallLine { words: "Grep \u{b7} `x`".into(), command: None, wrong: None, code: None, about: false });
    }

    #[test]
    fn only_what_runs_a_subagent_is_one() {
        for (name, is) in [("Task", true), ("Agent", true), ("spawn_agent", true), ("SubAgent", true), ("TaskUpdate", false), ("TaskCreate", false), ("ListAgents", false)] {
            assert_eq!(runs_subagent(name), is, "{name}");
        }
    }
}
