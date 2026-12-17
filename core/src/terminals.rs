//! A session's terminals of Codealong's own on its Mac (codealong-peer's `terminal`): listed,
//! watched and typed into from here, as the drawer under the session's box does there. Its Mac
//! sends the screen as frames of what changed while it's watched (`terminal_watch`, said again
//! before `terminal::WATCH_FOR` is up), which the client keeps; Swift polls `terminal_rev` and
//! draws `terminal_screen` when it moves. What's typed goes as keys the Mac's key encoder takes
//! (`TerminalPress`), so a program's modes (application cursor keys, the Kitty keyboard
//! protocol) are its Mac's to apply. Reading needs nothing; typing, opening a shell and sizing
//! one need remote control there (`api::TERMINAL_INPUT`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use codealong_peer::api::{self, params};
use codealong_peer::terminal::{self as term, Input, KeyAction, Mods, Screen, Tab};

use crate::{older_mac, Conversation, CoreError};

/// A terminal under a session, as the phone lists it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TerminalTab {
    pub id: String,
    /// What its tab says, as the Mac's drawer names it (terminals.ts `terminalName`): the title
    /// its program set, else the program in front, else the command it was opened for, else its
    /// shell.
    pub name: String,
    /// Where it is, and how it ended once it has.
    pub detail: String,
    pub running: bool,
    /// What's typed reaches its process: it runs, and isn't one Codealong runs commands in that's
    /// between them, whose Mac drops what's typed then.
    pub takes_input: bool,
    /// The session waits on you for its question: the one to answer.
    pub waits: bool,
    /// What its program waits on you to type, as it asks it.
    pub asks: Option<String>,
    /// The session's own process runs in it.
    pub hosts: bool,
}

/// A terminal's screen, to draw: each row's spans at their columns, in their colors.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TerminalScreen {
    pub cols: u16,
    pub rows: u16,
    /// The default colors, as 0xRRGGBB.
    pub fg: u32,
    pub bg: u32,
    /// The rows drawn, from `top`.
    pub lines: Vec<TerminalRow>,
    /// The row of the screen the first of `lines` is.
    pub top: u16,
    /// Where the cursor shows, by row of `lines`; none while it's hidden or off them.
    pub cursor: Option<TerminalCursor>,
    /// The view is back in the scrollback, off the screen's bottom.
    pub scrolled_back: bool,
    /// A password is being typed: its terminal doesn't show it.
    pub password: bool,
    /// What's typed for it is kept out of sight here: it reads a password, or its cursor can't
    /// be seen (scrolled off on its Mac, say), so nothing says it doesn't.
    pub hides_typing: bool,
    /// Its program takes the mouse: a drag scrolls it rather than the scrollback.
    pub mouse: bool,
    /// Goes up with each frame taken in.
    pub rev: u64,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TerminalRow {
    pub spans: Vec<TerminalSpan>,
}

/// Cells drawn alike: `text` from column `x`, `width` cells wide.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TerminalSpan {
    pub x: u16,
    pub width: u16,
    pub text: String,
    /// 0xRRGGBB; none for the screen's default.
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub faint: bool,
    pub underline: bool,
    pub strike: bool,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct TerminalCursor {
    pub x: u16,
    /// By row of `TerminalScreen::lines`.
    pub y: u16,
    pub shape: TerminalCursorShape,
    pub color: Option<u32>,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalCursorShape {
    Block,
    Bar,
    Underline,
    Hollow,
}

/// A key that types no character of its own.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKey {
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// One thing typed: a key (`key`), or `text` (a character, with Ctrl or Option held, is that
/// key with them), with the modifiers held.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TerminalPress {
    pub key: Option<TerminalKey>,
    pub text: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// How long closing a terminal is given: its Mac hangs up on what runs there and answers.
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// How many of a screen's rows a card shows (`TerminalScreen` from `terminal_tail`).
const TAIL: u16 = 6;

/// A tab as the phone lists it.
pub(crate) fn tab_of(t: Tab) -> TerminalTab {
    let name = [t.title.trim(), t.program.as_deref().unwrap_or(""), t.command.as_deref().unwrap_or(""), t.shell.as_str()].into_iter().find(|n| !n.is_empty()).unwrap_or("Terminal").to_string();
    let detail = match (t.running, t.exit) {
        (true, _) => t.folder.clone(),
        (false, Some(0)) | (false, None) => format!("{} \u{b7} ended", t.folder),
        (false, Some(code)) => format!("{} \u{b7} ended, exit {code}", t.folder),
    };
    let takes_input = t.running && !(t.runner && !t.busy);
    TerminalTab { id: t.id, name, detail, running: t.running, takes_input, waits: t.waits, asks: t.asks, hosts: t.hosts }
}

/// How many views on this phone watch each terminal, by its Mac and id. The client keeps one
/// screen of each, so a terminal is let go only once the last of them stops: two windows of a
/// session on an iPad, say.
static HELD: Mutex<Option<HashMap<(String, String), usize>>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<HashMap<(String, String), usize>>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn hold(device: &str, id: &str) {
    *held().get_or_insert_default().entry((device.to_string(), id.to_string())).or_default() += 1;
}

/// One view stops watching: true when it was the last.
pub(crate) fn release(device: &str, id: &str) -> bool {
    let mut held = held();
    let map = held.get_or_insert_default();
    let key = (device.to_string(), id.to_string());
    match map.get_mut(&key) {
        Some(n) if *n > 1 => {
            *n -= 1;
            false
        }
        _ => {
            map.remove(&key);
            true
        }
    }
}

pub(crate) fn is_held(device: &str, id: &str) -> bool {
    held().as_ref().is_some_and(|m| m.contains_key(&(device.to_string(), id.to_string())))
}

/// Each terminal's watch changes take turns (`turn`): a watch said again as the last view lets
/// it go would otherwise reach its Mac after the stop, and have it send to nobody until it
/// lapses.
static TURNS: Mutex<Option<HashMap<(String, String), Arc<Mutex<()>>>>> = Mutex::new(None);

fn turns() -> MutexGuard<'static, Option<HashMap<(String, String), Arc<Mutex<()>>>>> {
    TURNS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Does `f` in terminal `id`'s turn, then forgets the turn if nobody else waits on it, so one
/// isn't kept for every terminal ever watched.
pub(crate) fn in_turn<T>(device: &str, id: &str, f: impl FnOnce() -> T) -> T {
    let key = (device.to_string(), id.to_string());
    let turn = turns().get_or_insert_default().entry(key.clone()).or_default().clone();
    let done = {
        let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
        f()
    };
    drop(turn);
    // A turn is only had under this lock, so one the map alone holds has nobody waiting.
    let mut turns = turns();
    if let Some(map) = turns.as_mut() {
        if map.get(&key).is_some_and(|t| Arc::strong_count(t) == 1) {
            map.remove(&key);
        }
    }
    done
}

/// A kept screen to draw: every row, or with `tail` only the last rows down to the cursor or the
/// last that isn't blank, whichever is lower, as a card shows what a command asks.
pub(crate) fn screen_of(s: &Screen, tail: Option<u16>) -> TerminalScreen {
    let text = s.text();
    let last = text.iter().rposition(|r| !r.is_empty()).unwrap_or(0) as u16;
    let bottom = s.cursor.as_ref().map_or(last, |c| c.y.max(last)).min(s.rows.saturating_sub(1));
    let top = tail.map_or(0, |n| bottom.saturating_sub(n.saturating_sub(1)));
    let end = if tail.is_some() { bottom + 1 } else { s.rows };
    let lines = s.lines.iter().skip(top as usize).take(end.saturating_sub(top) as usize).map(|row| TerminalRow { spans: row.iter().map(span).collect() }).collect();
    let scrolled_back = s.scroll.offset + s.scroll.len < s.scroll.total;
    let cursor = s.cursor.as_ref().filter(|c| !scrolled_back && c.y >= top && c.y < end).map(|c| TerminalCursor {
        x: c.x,
        y: c.y - top,
        shape: match c.shape.as_str() {
            "bar" => TerminalCursorShape::Bar,
            "underline" => TerminalCursorShape::Underline,
            "hollow" => TerminalCursorShape::Hollow,
            _ => TerminalCursorShape::Block,
        },
        color: c.color,
    });
    TerminalScreen { cols: s.cols, rows: s.rows, fg: s.fg, bg: s.bg, lines, top, cursor, scrolled_back, password: s.cursor.as_ref().is_some_and(|c| c.password), hides_typing: s.cursor.as_ref().is_none_or(|c| c.password), mouse: s.mouse, rev: s.rev }
}

fn span(c: &term::Cells) -> TerminalSpan {
    let f = c.look.flags;
    TerminalSpan {
        x: c.x,
        width: c.cells.len() as u16,
        // The second half of a wide character is "" and draws nothing of its own.
        text: c.cells.concat(),
        fg: c.look.fg,
        bg: c.look.bg,
        bold: f & term::BOLD != 0,
        italic: f & term::ITALIC != 0,
        faint: f & term::FAINT != 0,
        underline: (f >> term::UNDERLINE_SHIFT) & 0b111 != 0,
        strike: f & term::STRIKE != 0,
    }
}

/// What a press types, as the Mac's drawer sends a key (`KeyboardEvent.code`, with its text): a
/// key by its name; a character with Ctrl as the key it's on (a US layout's), so the Mac's
/// encoder makes the control code, and with Option alone as that key and its character, which
/// the encoder types as the Mac does with Option on its own (Ghostty's `macos-option-as-alt`
/// off); any other text as typed.
pub(crate) fn input_of(p: &TerminalPress) -> Option<Input> {
    let mods = Mods { shift: p.shift, ctrl: p.ctrl, alt: p.alt, meta: false };
    if let Some(k) = p.key {
        let text = (k == TerminalKey::Space && !p.ctrl).then(|| " ".to_string());
        return Some(key(code_of(k).into(), text, mods));
    }
    if p.text.is_empty() {
        return None;
    }
    let mut chars = p.text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if p.ctrl || p.alt => match code_of_char(c) {
            Some(code) => Some(key(code, (!p.ctrl).then(|| c.to_string()), Mods { shift: p.shift || c.is_ascii_uppercase(), ..mods })),
            None => Some(Input::Text { text: p.text.clone() }),
        },
        _ => Some(Input::Text { text: p.text.clone() }),
    }
}

/// A key pressed, as the phone's keyboard sends one: it has no key let go or held, and no layout
/// of its own to say a key's unshifted character by, which only a Mac's window sends.
fn key(code: String, text: Option<String>, mods: Mods) -> Input {
    Input::Key { code, text, unshifted: None, mods, action: KeyAction::Press }
}

fn code_of(k: TerminalKey) -> &'static str {
    match k {
        TerminalKey::Enter => "Enter",
        TerminalKey::Escape => "Escape",
        TerminalKey::Tab => "Tab",
        TerminalKey::Backspace => "Backspace",
        TerminalKey::Delete => "Delete",
        TerminalKey::Space => "Space",
        TerminalKey::Up => "ArrowUp",
        TerminalKey::Down => "ArrowDown",
        TerminalKey::Left => "ArrowLeft",
        TerminalKey::Right => "ArrowRight",
        TerminalKey::Home => "Home",
        TerminalKey::End => "End",
        TerminalKey::PageUp => "PageUp",
        TerminalKey::PageDown => "PageDown",
    }
}

/// The key a character is on, on a US layout, as `KeyboardEvent.code` names it.
fn code_of_char(c: char) -> Option<String> {
    let punct = match c {
        '`' | '~' => "Backquote",
        '\\' | '|' => "Backslash",
        '[' | '{' => "BracketLeft",
        ']' | '}' => "BracketRight",
        ',' | '<' => "Comma",
        '=' | '+' => "Equal",
        '-' | '_' => "Minus",
        '.' | '>' => "Period",
        '\'' | '"' => "Quote",
        ';' | ':' => "Semicolon",
        '/' | '?' => "Slash",
        ' ' => "Space",
        _ => "",
    };
    if !punct.is_empty() {
        return Some(punct.into());
    }
    if c.is_ascii_alphabetic() {
        return Some(format!("Key{}", c.to_ascii_uppercase()));
    }
    c.is_ascii_digit().then(|| format!("Digit{c}"))
}

#[uniffi::export]
impl Conversation {
    /// Whether its Mac answers about its terminals (`proto::TERMINALS`), as far as its connection
    /// says: false while it isn't connected, and from Macs before them.
    pub fn knows_terminals(&self) -> bool {
        self.client.knows_terminals(&self.device)
    }

    /// Its terminals of Codealong's own on its Mac, the one whose question it waits on marked.
    pub fn terminals(&self) -> Result<Vec<TerminalTab>, CoreError> {
        let tabs = self.client.terminals(&self.device, &self.key).map_err(|e| older_mac(e, &self.client, &self.device, "use its terminals from here"))?;
        Ok(tabs.into_iter().map(tab_of).collect())
    }

    /// Watches its terminal `id`: said again every few seconds while it shows
    /// (`terminal::WATCH_FOR`), or its Mac stops sending it. A view that shows it holds it first
    /// (`terminal_hold`), and lets it go (`terminal_release`) rather than saying to stop.
    pub fn terminal_watch(&self, id: String, on: bool) -> Result<(), CoreError> {
        in_turn(&self.device, &id, || {
            // Said again after the last view let it go: nothing shows it any more.
            if on && !is_held(&self.device, &id) {
                return Ok(());
            }
            Ok(self.client.terminal_watch(&self.device, &self.key, &id, on).map_err(|e| older_mac(e, &self.client, &self.device, "use its terminals from here"))?)
        })
    }

    /// A view here shows its terminal `id`, until it lets it go.
    pub fn terminal_hold(&self, id: String) {
        hold(&self.device, &id);
    }

    /// A view here no longer shows its terminal `id`: once none does, its Mac stops sending it.
    /// Waits on its Mac, so it's called off the main thread.
    pub fn terminal_release(&self, id: String) {
        if !release(&self.device, &id) {
            return;
        }
        in_turn(&self.device, &id, || {
            // Held again before its turn came: it's still shown, and said again as it is.
            if !is_held(&self.device, &id) {
                let _ = self.client.terminal_watch(&self.device, &self.key, &id, false);
            }
        });
    }

    /// How many frames of a watched terminal have come: its screen is read again when this moves.
    pub fn terminal_rev(&self, id: String) -> Option<u64> {
        self.client.terminal_rev(&self.device, &id)
    }

    /// A watched terminal's screen, every row; none before its first whole frame has come.
    pub fn terminal_screen(&self, id: String) -> Option<TerminalScreen> {
        self.client.terminal_screen(&self.device, &id).filter(|s| s.whole).map(|s| screen_of(&s, None))
    }

    /// The last rows of a watched terminal's screen, down to its cursor, as a card shows what its
    /// command asks.
    pub fn terminal_tail(&self, id: String) -> Option<TerminalScreen> {
        self.client.terminal_screen(&self.device, &id).filter(|s| s.whole).map(|s| screen_of(&s, Some(TAIL)))
    }

    /// Types into its terminal `id`, in order. Needs remote control on its Mac.
    pub fn terminal_press(&self, id: String, presses: Vec<TerminalPress>) -> Result<(), CoreError> {
        let inputs: Vec<Input> = presses.iter().filter_map(input_of).collect();
        if inputs.is_empty() {
            return Ok(());
        }
        self.client.terminal_input(&self.device, &self.key, &id, inputs, None, false).map_err(|e| older_mac(e, &self.client, &self.device, "type into its terminals from here"))?;
        Ok(())
    }

    /// Pastes into its terminal `id`: false when it was held back because it would run commands
    /// as it's pasted, which `force` pastes anyway.
    pub fn terminal_paste(&self, id: String, text: String, force: bool) -> Result<bool, CoreError> {
        Ok(self.client.terminal_input(&self.device, &self.key, &id, vec![], Some(text), force).map_err(|e| older_mac(e, &self.client, &self.device, "type into its terminals from here"))?)
    }

    /// Turns the wheel over its terminal `id`, `rows` up (negative) or down: its program has it
    /// where it takes the mouse, else its view moves in the scrollback.
    pub fn terminal_wheel(&self, id: String, rows: f64) -> Result<(), CoreError> {
        self.client.terminal_input(&self.device, &self.key, &id, vec![Input::Wheel { rows, x: 0.0, y: 0.0, mods: Mods::default() }], None, false).map_err(|e| older_mac(e, &self.client, &self.device, "type into its terminals from here"))?;
        Ok(())
    }

    /// Takes its terminal `id`'s view back to the bottom of the scrollback.
    pub fn terminal_to_bottom(&self, id: String) -> Result<(), CoreError> {
        self.client.terminal_input(&self.device, &self.key, &id, vec![Input::Scroll { to: term::ScrollTo::Bottom }], None, false).map_err(|e| older_mac(e, &self.client, &self.device, "type into its terminals from here"))?;
        Ok(())
    }

    /// Opens a new shell under it on its Mac, in the folder it works in, `cols` by `rows`.
    pub fn terminal_open(&self, cols: u16, rows: u16) -> Result<TerminalTab, CoreError> {
        let tab = self.client.terminal_open(&self.device, &self.key, Some(term::Size { cols, rows })).map_err(|e| older_mac(e, &self.client, &self.device, "open terminals from here"))?;
        Ok(tab_of(tab))
    }

    /// Sizes its terminal `id` to `cols` by `rows`, as a window showing it on its Mac does.
    pub fn terminal_resize(&self, id: String, cols: u16, rows: u16) -> Result<(), CoreError> {
        Ok(self.client.terminal_resize(&self.device, &self.key, &id, term::Size { cols, rows }).map_err(|e| older_mac(e, &self.client, &self.device, "size its terminals from here"))?)
    }

    /// Closes its terminal `id` on its Mac, hanging up on what runs in it, as the × on its tab in
    /// the Mac's drawer does (`api::TERMINAL_CLOSE`, 0.54): not the one the session runs in
    /// (`TerminalTab::hosts`), whose end is Mark as done's, which its Mac refuses too. Needs remote
    /// control there; a Mac before it says to update.
    pub fn terminal_close(&self, id: String) -> Result<(), CoreError> {
        let asked = serde_json::to_value(params::TerminalClose { key: self.key.clone(), id }).map_err(|e| CoreError::Failed(e.to_string()))?;
        self.client.ask(&self.device, api::TERMINAL_CLOSE, asked, CLOSE_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "close its terminals from here"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::terminal::{Caret, Frame, Line, Look, Run};

    fn press(key: Option<TerminalKey>, text: &str, ctrl: bool) -> TerminalPress {
        TerminalPress { key, text: text.into(), ctrl, alt: false, shift: false }
    }

    #[test]
    fn a_tab_is_named_as_the_macs_drawer_names_it() {
        let t = Tab { id: "t-1".into(), shell: "zsh".into(), folder: "~/northwind".into(), running: true, ..Default::default() };
        assert_eq!(tab_of(t.clone()).name, "zsh");
        assert_eq!(tab_of(Tab { command: Some("./scripts/restore.sh".into()), ..t.clone() }).name, "./scripts/restore.sh");
        assert_eq!(tab_of(Tab { program: Some("psql".into()), command: Some("./x".into()), ..t.clone() }).name, "psql");
        assert_eq!(tab_of(Tab { title: "  vim notes.md ".into(), program: Some("vim".into()), ..t.clone() }).name, "vim notes.md");
        assert_eq!(tab_of(t.clone()).detail, "~/northwind");
        assert_eq!(tab_of(Tab { running: false, exit: Some(0), ..t.clone() }).detail, "~/northwind \u{b7} ended");
        assert_eq!(tab_of(Tab { running: false, exit: Some(2), ..t.clone() }).detail, "~/northwind \u{b7} ended, exit 2");
        // One Codealong runs commands in drops what's typed between them.
        assert!(tab_of(t.clone()).takes_input);
        assert!(!tab_of(Tab { runner: true, busy: false, ..t.clone() }).takes_input);
        assert!(tab_of(Tab { runner: true, busy: true, ..t.clone() }).takes_input);
        assert!(!tab_of(Tab { running: false, ..t }).takes_input);
    }

    #[test]
    fn a_terminal_is_let_go_once_the_last_view_of_it_does() {
        hold("mini", "t-held");
        hold("mini", "t-held");
        hold("studio", "t-held");
        assert!(!release("mini", "t-held"), "another view still shows it");
        assert!(is_held("mini", "t-held"));
        assert!(release("mini", "t-held"));
        assert!(!is_held("mini", "t-held"));
        assert!(is_held("studio", "t-held"), "another Mac's is its own");
        assert!(release("studio", "t-held"));
        // Let go again, it's nobody's: said once more to stop does no harm.
        assert!(release("studio", "t-held"));
        // One terminal's watch changes take turns; another's don't wait on them.
        let kept = || turns().as_ref().is_some_and(|m| m.contains_key(&("mini".to_string(), "t-held".to_string())));
        let (one, other) = (in_turn("mini", "t-held", || turns().as_ref().unwrap()[&("mini".into(), "t-held".into())].clone()), in_turn("mini", "t-other", || turns().as_ref().unwrap()[&("mini".into(), "t-other".into())].clone()));
        assert!(!Arc::ptr_eq(&one, &other));
        // One a caller still has is kept, so the next to come waits on the same.
        assert!(kept());
        drop((one, other));
        // Once nobody has it, it's forgotten when its next turn ends.
        in_turn("mini", "t-held", || ());
        assert!(!kept());
    }

    #[test]
    fn keys_type_as_the_drawer_sends_them() {
        assert_eq!(input_of(&press(Some(TerminalKey::Enter), "", false)), Some(key("Enter".into(), None, Mods::default())));
        assert_eq!(input_of(&press(Some(TerminalKey::Up), "", false)), Some(key("ArrowUp".into(), None, Mods::default())));
        assert_eq!(input_of(&press(Some(TerminalKey::Space), "", false)), Some(key("Space".into(), Some(" ".into()), Mods::default())));
        // Ctrl and a letter: the key it's on, so the Mac makes the control code.
        let ctrl = Mods { ctrl: true, ..Default::default() };
        assert_eq!(input_of(&press(None, "c", true)), Some(key("KeyC".into(), None, ctrl)));
        assert_eq!(input_of(&press(None, "[", true)), Some(key("BracketLeft".into(), None, ctrl)));
        // Option and a letter keeps its text, which the encoder types as the Mac does with Option.
        let alt = TerminalPress { alt: true, ..press(None, "b", false) };
        assert_eq!(input_of(&alt), Some(key("KeyB".into(), Some("b".into()), Mods { alt: true, ..Default::default() })));
        // Anything else as typed; nothing for nothing.
        assert_eq!(input_of(&press(None, "q", false)), Some(Input::Text { text: "q".into() }));
        assert_eq!(input_of(&press(None, "yes please", false)), Some(Input::Text { text: "yes please".into() }));
        assert_eq!(input_of(&press(None, "é", true)), Some(Input::Text { text: "é".into() }));
        assert_eq!(input_of(&press(None, "", false)), None);
    }

    fn screen(rows: &[&str], cursor: Option<(u16, u16)>) -> Screen {
        let lines = rows.iter().enumerate().map(|(y, t)| Line { y: y as u16, runs: vec![Run { x: 0, look: 0, cells: t.chars().map(String::from).collect() }] }).collect();
        let mut s = Screen::default();
        s.apply(Frame { id: "t-1".into(), cols: 20, rows: rows.len() as u16, full: true, lines, looks: vec![Look::default()], cursor: cursor.map(|(x, y)| Caret { x, y, shape: "block".into(), ..Default::default() }), ..Default::default() });
        s
    }

    #[test]
    fn a_card_shows_the_last_rows_down_to_the_cursor() {
        let rows = ["$ psql", "month | n", "------+--", "08    | 131", "09    | 142", "10    | 155", "11    | 163", ":", "", ""];
        let s = screen(&rows, Some((1, 7)));
        let tail = screen_of(&s, Some(TAIL));
        assert_eq!((tail.top, tail.lines.len()), (2, 6));
        assert_eq!(tail.lines.last().unwrap().spans[0].text, ":");
        assert_eq!(tail.cursor.as_ref().map(|c| (c.x, c.y)), Some((1, 5)));
        // The whole screen, every row.
        let whole = screen_of(&s, None);
        assert_eq!((whole.top, whole.lines.len(), whole.cursor.map(|c| c.y)), (0, 10, Some(7)));
        // A screen shorter than a card's rows shows from the top.
        let short = screen_of(&screen(&["Continue? [y/N]"], Some((16, 0))), Some(TAIL));
        assert_eq!((short.top, short.lines.len()), (0, 1));
        // What's typed shows while the cursor shows it isn't a password, and only then.
        assert!(!short.hides_typing && !short.password);
        let unseen = screen_of(&screen(&["Password: "], None), Some(TAIL));
        assert!(unseen.hides_typing && !unseen.password);
    }

    #[test]
    fn a_span_says_how_its_cells_look() {
        let mut s = Screen::default();
        let look = Look { fg: Some(0xff0000), bg: None, ul: None, flags: term::BOLD | (1 << term::UNDERLINE_SHIFT) };
        s.apply(Frame { cols: 4, rows: 1, full: true, lines: vec![Line { y: 0, runs: vec![Run { x: 1, look: 0, cells: vec!["界".into(), "".into()] }] }], looks: vec![look], ..Default::default() });
        let sp = &screen_of(&s, None).lines[0].spans[0];
        assert_eq!((sp.x, sp.width, sp.text.as_str(), sp.fg, sp.bold, sp.underline, sp.italic), (1, 2, "界", Some(0xff0000), true, true, false));
    }
}
