//! The reply a session is writing, as its Mac sends it, with the messages that left it before the
//! conversation read here had them (the Mac's liveReply.ts `Left`). One leaves as the next begins,
//! or as the stream lets it go, while its record's copy is read only once a feed says the session
//! changed, and Claude Code holds a reply's lines back from its record until it knows how the
//! reply ended. It's kept where it was until the conversation has it or its turn is over, so it no
//! longer goes and comes back, and the record is read for it at once.

use codealong_peer::api;
use codealong_peer::client::Device;

/// The reply a session Codealong runs is writing: what it said since its last tool call, and the
/// tool it's running.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Live {
    /// The messages before it that the conversation doesn't have yet, the oldest first, each shown
    /// as the reply is, over it.
    pub left: Vec<LeftReply>,
    pub text: String,
    pub tool: Option<String>,
    /// It's writing now, or running a tool: false for messages left alone, with nothing after them.
    pub writing: bool,
    /// One left just now: the conversation is to be read for it, not once a feed says it changed.
    /// Said once.
    pub read: bool,
}

/// A message that left the live reply (`Live::left`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct LeftReply {
    pub id: u64,
    pub text: String,
}

/// How many that left are kept at most, while the conversation doesn't have them.
const LEFT_KEPT: usize = 8;

/// The newest items a message from before the turn's prompt is looked for in (liveReply.ts
/// `RECORD_PAGE`).
const RECORD_PAGE: usize = 40;

/// A turn, by where the prompt that began it is in what's read: none before any.
type Turn = Option<(u64, u32)>;

/// When a message was first shown: in which turn, and whether that's yet to be read, a message of
/// yours that starts it being on its way.
#[derive(Clone, Copy, Default, PartialEq)]
struct Began {
    turn: Turn,
    coming: bool,
}

/// A message that left, when it began, and the turn it left in, whose end lets it go.
struct Kept {
    reply: LeftReply,
    began: Began,
    turn: Turn,
}

/// What a page showed last of the reply, and what left it.
#[derive(Default)]
pub(crate) struct LiveReply {
    was: String,
    /// Its Mac went away as it wrote, and it hasn't gone on since (`broke_off`).
    broke: bool,
    began: Began,
    left: Vec<Kept>,
    ids: u64,
}

impl LiveReply {
    /// The reply as the stream has it now, with what's kept of the messages before it, over a
    /// conversation read as far as `items`. `yours_on_the_way`: a message sent from here is on its
    /// way into it and not yet in what's read, so a reply like one read already may be anew.
    pub(crate) fn live(&mut self, stream: Option<api::Stream>, items: &[api::Item], yours_on_the_way: bool) -> Option<Live> {
        let read = Read::of(items);
        self.began.read(read.turn, yours_on_the_way);
        for k in &mut self.left {
            if k.began.read(read.turn, yours_on_the_way) {
                k.turn = read.turn;
            }
        }
        let (streams, now) = (stream.is_some(), stream.as_ref().map_or("", |s| s.text.as_str()));
        // The last that left, taken up again where it broke off: the connection went and came back.
        if self.broke && !now.trim().is_empty() && self.left.last().is_some_and(|k| now.starts_with(k.reply.text.trim_end())) {
            self.began = self.left.pop().map(|k| k.began).unwrap_or_default();
            self.was = now.to_string();
        }
        let mut left_now = false;
        // Growing, or going back over what it said, it's the same message.
        let was = self.was.as_str();
        if was.trim().is_empty() || !(now.starts_with(was.trim_end()) || (!now.trim().is_empty() && was.starts_with(now))) {
            let cut = !self.was.trim().is_empty();
            left_now = self.leaves(&read);
            // Not kept, as one with its words is already: that one isn't what was cut off.
            self.broke = self.broke && (left_now || !cut);
            self.began = Began { turn: read.turn, coming: yours_on_the_way };
        }
        self.was = now.to_string();
        self.broke = self.broke && !streams;
        self.left.retain(|k| k.turn == read.turn && !read.has(&k.reply.text, k.began));
        let left: Vec<LeftReply> = self.left.iter().map(|k| k.reply.clone()).collect();
        // Its agent's stream holds a reply until its next call or the turn's end, though its record
        // may have it by then: read here, it isn't written out a second time. Still being written,
        // it's that one only word for word, as another can begin alike; with a call running, it's
        // whole but for an end the stream may lack.
        let calling = stream.as_ref().is_some_and(|s| s.tool.is_some());
        let written = !now.trim().is_empty() && if calling { read.has(now, self.began) } else { read.has_whole(now, self.began) };
        let (text, tool) = match stream {
            Some(s) if written => (String::new(), s.tool),
            Some(s) => (s.text, s.tool),
            None => (String::new(), None),
        };
        let writing = tool.is_some() || (streams && !written);
        (writing || !left.is_empty()).then_some(Live { left, text, tool, writing, read: left_now })
    }

    /// Its Mac isn't connected (`away`): what it was writing isn't over, and is sent whole once
    /// it's back. With no stream while it's connected, it's between two messages, as it is where it
    /// had said nothing since its last call.
    pub(crate) fn broke_off(&mut self) {
        self.broke = self.broke || !self.was.trim().is_empty();
    }

    /// Lets go of all of it: the turn is over, or no page follows it.
    pub(crate) fn clear(&mut self) {
        self.was.clear();
        self.left.clear();
    }

    /// Keeps what was shown, which nothing goes on from, unless what's read has it: whether it did.
    fn leaves(&mut self, read: &Read) -> bool {
        if self.was.trim().is_empty() || read.has(&self.was, self.began) || self.left.iter().any(|k| k.reply.text == self.was) {
            return false;
        }
        self.ids += 1;
        self.left.push(Kept { reply: LeftReply { id: self.ids, text: self.was.clone() }, began: self.began, turn: read.turn });
        if self.left.len() > LEFT_KEPT {
            self.left.remove(0);
        }
        true
    }
}

/// What's read as far as the page shows it, `last` being the last item there: none of it for a page
/// that shows none, and all of it for one that ends on an item not read any more. So too for one
/// that ends as it would with all of it (`newest`): an orchestrator's runs that found nothing fold
/// into a line that goes by the first of what it holds. That takes reading the page anew, so it's
/// asked only where there's more than what came of its last calls.
pub(crate) fn as_shown<'a>(items: &'a [api::Item], last: Option<&str>, newest: impl FnOnce() -> Option<String>) -> &'a [api::Item] {
    let Some(last) = last else { return &[] };
    match items.iter().rposition(|i| crate::item_id(i) == last) {
        Some(at) if items[at + 1..].iter().any(|i| i.kind != "result") && newest().as_deref() != Some(last) => &items[..=at],
        _ => items,
    }
}

/// Whether the Mac `device` names, by its short ID or its key, isn't connected.
pub(crate) fn away(devices: &[Device], device: &str) -> bool {
    !devices.iter().any(|d| (d.short == device || d.key == device) && d.online)
}

impl Began {
    /// Takes up the turn a message of yours on its way was to start, once its prompt is read:
    /// whether it did.
    fn read(&mut self, turn: Turn, yours_on_the_way: bool) -> bool {
        let starts = self.coming && self.turn != turn;
        if starts {
            self.turn = turn;
        }
        self.coming = self.coming && !starts && yours_on_the_way;
        starts
    }
}

/// What the conversation read has of its agent's words, each as `words_of` has it.
struct Read {
    turn: Turn,
    /// Those of the turn going on.
    said: Vec<String>,
    /// Those of the newest items, whichever turn's.
    newest: Vec<String>,
}

impl Read {
    fn of(items: &[api::Item]) -> Read {
        let begins = |i: &api::Item| matches!(i.kind.as_str(), "you" | "peer" | "codealong");
        let words = |items: &[api::Item]| items.iter().filter(|i| i.kind == "agent").map(|i| words_of(&i.text)).collect();
        let prompt = items.iter().rposition(begins);
        Read {
            turn: prompt.map(|p| (items[p].cursor, items[p].n)),
            said: words(&items[prompt.map_or(0, |p| p + 1)..]),
            newest: words(&items[items.len().saturating_sub(RECORD_PAGE)..]),
        }
    }

    /// Where a message that began then would be: among its turn's words, since an earlier turn can
    /// have said the same; before a prompt read since it began, among the newest; and nowhere yet
    /// while the prompt it answers is on its way.
    fn words(&self, began: Began) -> &[String] {
        match began {
            Began { coming: true, .. } => &[],
            Began { turn, .. } if turn == self.turn => &self.said,
            _ => &self.newest,
        }
    }

    /// `text`, or a reply that goes on from it: the stream can have stopped short of its end.
    fn has(&self, text: &str, began: Began) -> bool {
        let words = words_of(text);
        self.words(began).iter().any(|s| s.starts_with(&words))
    }

    fn has_whole(&self, text: &str, began: Began) -> bool {
        self.words(began).contains(&words_of(text))
    }
}

/// `text` with its runs of white space as single spaces: a record trims a reply, and what's
/// streamed ends with the line breaks after it.
pub(crate) fn words_of(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, cursor: u64, text: &str) -> api::Item {
        serde_json::from_value(serde_json::json!({ "at": cursor, "kind": kind, "text": text, "cursor": cursor, "n": 0 })).unwrap()
    }

    fn writes(text: &str) -> Option<api::Stream> {
        stream(text, None)
    }

    fn stream(text: &str, tool: Option<&str>) -> Option<api::Stream> {
        Some(serde_json::from_value(serde_json::json!({ "key": "k", "text": text, "tool": tool })).unwrap())
    }

    /// The messages kept, the reply's own text, whether it's writing and whether to read now.
    fn shown(l: Option<Live>) -> Option<(Vec<String>, String, bool, bool)> {
        l.map(|l| (l.left.into_iter().map(|l| l.text).collect(), l.text, l.writing, l.read))
    }

    fn just(left: &[&str], text: &str, writing: bool, read: bool) -> Option<(Vec<String>, String, bool, bool)> {
        Some((left.iter().map(|l| l.to_string()).collect(), text.to_string(), writing, read))
    }

    #[test]
    fn a_message_stays_where_it_was_until_the_conversation_has_it() {
        let mut r = LiveReply::default();
        let mut items = vec![item("you", 1, "Fix it")];
        assert_eq!(shown(r.live(writes("Looking"), &items, false)), just(&[], "Looking", true, false));
        assert_eq!(shown(r.live(writes("Looking at it.\n\n"), &items, false)), just(&[], "Looking at it.\n\n", true, false));
        // The next one begins, and the record is read for the one that left, once.
        assert_eq!(shown(r.live(writes("Found"), &items, false)), just(&["Looking at it.\n\n"], "Found", true, true));
        assert_eq!(shown(r.live(writes("Found it."), &items, false)), just(&["Looking at it.\n\n"], "Found it.", true, false));
        // The stream lets that one go before either is read: both stay, with nothing being written.
        assert_eq!(shown(r.live(None, &items, false)), just(&["Looking at it.\n\n", "Found it."], "", false, true));
        // Each goes as the conversation has it, a call after it or not.
        items.extend([item("agent", 2, "Looking at it."), item("tool", 3, "Bash")]);
        assert_eq!(shown(r.live(None, &items, false)), just(&["Found it."], "", false, false));
        items.push(item("agent", 4, "Found it."));
        assert_eq!(r.live(None, &items, false), None);
    }

    /// Read, with the call after it, but not yet on the page: it stays there until it is.
    #[test]
    fn a_message_stays_until_the_page_shows_the_conversation_with_it() {
        let mut r = LiveReply::default();
        let items = [item("you", 1, "Fix it"), item("agent", 2, "Looking at it."), item("tool", 3, "Bash")];
        let calling = || stream("Looking at it.", Some("Bash"));
        let page = |last: &str| as_shown(&items, Some(last), || None);
        assert_eq!(shown(r.live(calling(), page("1:0"), false)), just(&[], "Looking at it.", true, false));
        assert_eq!(shown(r.live(stream("", Some("Bash")), page("1:0"), false)), just(&["Looking at it."], "", true, true));
        assert_eq!(shown(r.live(stream("", Some("Bash")), page("3:0"), false)), just(&[], "", true, false));
        // One whose last item isn't read any more goes by all of it, and so does one that ends on
        // the line the last runs folded into.
        assert_eq!((page("9:0").len(), as_shown(&items, Some("1:0"), || Some("1:0".into())).len()), (3, 3));
        // What came of its last call isn't more to show, and nothing is read anew for it.
        let ended = [&items[..], &[item("result", 4, "")]].concat();
        assert_eq!(as_shown(&ended, Some("3:0"), || panic!("read anew")).len(), 4);
        // A page with nothing yet has none of it: a new session's first reply stays till it does.
        let mut r = LiveReply::default();
        assert_eq!(shown(r.live(writes("Looking at it."), as_shown(&items[..2], None, || None), false)), just(&[], "Looking at it.", true, false));
        assert_eq!(r.live(writes("Looking at it."), &items[..2], false), None);
    }

    #[test]
    fn what_the_conversation_has_already_isnt_kept_nor_is_the_same_message_changed() {
        let items = [item("you", 1, "Fix it"), item("agent", 2, "Looking at it.")];
        let mut r = LiveReply::default();
        // Cut short of its end in the stream, it's the one read all the same.
        r.live(writes("Looking at"), &items, false);
        assert_eq!(shown(r.live(writes("Found"), &items, false)), just(&[], "Found", true, false));
        // Going back over what it said, it's the same message.
        assert_eq!(shown(r.live(writes("Fou"), &items, false)), just(&[], "Fou", true, false));
        // A call alone leaves the message before it.
        assert_eq!(shown(r.live(stream("", Some("Bash")), &items, false)), just(&["Fou"], "", true, true));
    }

    #[test]
    fn what_left_goes_with_its_turn() {
        let mut r = LiveReply::default();
        let mut items = vec![item("you", 1, "Fix it")];
        r.live(writes("Looking"), &items, false);
        assert_eq!(shown(r.live(None, &items, false)), just(&["Looking"], "", false, true));
        items.push(item("you", 5, "Never mind"));
        assert_eq!(r.live(None, &items, false), None);
        // And as the turn is over or its page is left, with nothing to keep of what was shown.
        r.live(writes("Right"), &items, false);
        r.clear();
        assert_eq!(r.live(None, &items, false), None);
    }

    /// A reply and the prompt after it read at once, as the stream still had it: it isn't put under
    /// that prompt, as it's written or as it leaves.
    #[test]
    fn a_reply_read_with_the_next_prompt_isnt_put_under_it() {
        let mut r = LiveReply::default();
        let mut items = vec![item("you", 1, "Fix it")];
        r.live(writes("Done."), &items, false);
        items.extend([item("agent", 2, "Done."), item("you", 3, "Next")]);
        assert_eq!(r.live(writes("Done."), &items, false), None);
        assert_eq!(r.live(None, &items, false), None);
        // One of yours sent into the turn, ahead of the message's own copy: it stays until that's
        // read, before yours.
        r.live(writes("Next up."), &items, false);
        items.push(item("you", 5, "Also this"));
        assert_eq!(shown(r.live(None, &items, false)), just(&["Next up."], "", false, true));
        items.insert(3, item("agent", 4, "Next up."));
        assert_eq!(r.live(None, &items, false), None);
    }

    /// The connection went mid-reply and came back: the same reply goes on, once.
    #[test]
    fn a_reply_taken_up_again_is_the_same_one() {
        let mut r = LiveReply::default();
        let items = [item("you", 1, "Fix it")];
        r.live(writes("Looking at"), &items, false);
        r.broke_off();
        assert_eq!(shown(r.live(None, &items, false)), just(&["Looking at"], "", false, true));
        // Back, and nothing sent yet.
        assert_eq!(shown(r.live(None, &items, false)), just(&["Looking at"], "", false, false));
        assert_eq!(shown(r.live(writes("Looking at it"), &items, false)), just(&[], "Looking at it", true, false));
        assert_eq!(shown(r.live(writes("Found"), &items, false)), just(&["Looking at it"], "Found", true, true));
        // Another that begins as one before it did is no more of that one, and the one between
        // them stays.
        assert_eq!(shown(r.live(writes("Found it"), &items, false)), just(&["Looking at it"], "Found it", true, false));
        assert_eq!(shown(r.live(writes("Looking at it again"), &items, false)), just(&["Looking at it", "Found it"], "Looking at it again", true, true));
        // Nor with nothing between them but a call that ended, its Mac connected throughout.
        assert_eq!(shown(r.live(None, &items, false)), just(&["Looking at it", "Found it", "Looking at it again"], "", false, true));
        assert_eq!(shown(r.live(writes("Looking at it again, twice"), &items, false)), just(&["Looking at it", "Found it", "Looking at it again"], "Looking at it again, twice", true, false));
    }

    /// The same words as the last reply's, in answer to a prompt still on its way into what's
    /// read, are kept as they leave, through the read of that prompt.
    #[test]
    fn the_same_words_again_are_kept_while_your_prompt_is_on_its_way() {
        let mut r = LiveReply::default();
        let mut items = vec![item("you", 1, "Fix it"), item("agent", 2, "Done.")];
        r.live(writes("Done."), &items, true);
        assert_eq!(shown(r.live(None, &items, true)), just(&["Done."], "", false, true));
        items.push(item("you", 3, "And that"));
        assert_eq!(shown(r.live(None, &items, false)), just(&["Done."], "", false, false));
        items.push(item("agent", 4, "Done."));
        assert_eq!(r.live(None, &items, false), None);
        // One that never got there leaves the reply to the turn that was going on.
        r.live(writes("Right."), &items, true);
        r.live(None, &items, true);
        items.push(item("agent", 5, "Right."));
        assert_eq!(r.live(None, &items, false), None);
    }

    #[test]
    fn a_mac_gone_during_a_call_leaves_the_message_before_it() {
        let mut r = LiveReply::default();
        let items = [item("you", 1, "Fix it")];
        r.live(writes("Checking"), &items, false);
        r.live(stream("", Some("Bash")), &items, false);
        r.broke_off();
        r.live(None, &items, false);
        assert_eq!(shown(r.live(writes("Checking again"), &items, false)), just(&["Checking"], "Checking again", true, false));
        // Nor is the one before it taken for one cut off as far as the same words.
        let mut r = LiveReply::default();
        r.live(writes("Checking"), &items, false);
        r.live(stream("", Some("Bash")), &items, false);
        r.live(writes("Checking"), &items, false);
        r.broke_off();
        r.live(None, &items, false);
        assert_eq!(shown(r.live(writes("Checking again"), &items, false)), just(&["Checking"], "Checking again", true, false));
    }

    #[test]
    fn a_mac_is_away_by_its_short_id_or_its_key() {
        let mac = |online: bool| [Device { key: "key-m1".into(), short: "m1".into(), name: "Studio".into(), online, since: None, last_seen: None, remote_control: true, app: String::new(), loading: false, linked_back: true }];
        let key = mac(true)[0].key.clone();
        for name in ["m1", key.as_str()] {
            assert!(!away(&mac(true), name));
            assert!(away(&mac(false), name));
        }
        assert!(away(&mac(true), "m2"));
    }

    #[test]
    fn keeps_the_latest_few() {
        let mut r = LiveReply::default();
        for n in 0..=LEFT_KEPT + 1 {
            r.live(writes(&format!("{n}: said")), &[], false);
        }
        let left = r.live(None, &[], false).unwrap().left;
        assert_eq!((left.len(), left[0].text.as_str(), left[LEFT_KEPT - 1].text.as_str()), (LEFT_KEPT, "2: said", "9: said"));
    }

    /// A reply still coming in the stream that the conversation has already isn't written out again
    /// under it; the same words after a message of yours are.
    #[test]
    fn a_reply_the_conversation_has_isnt_written_twice() {
        let live = |items: &[api::Item], text: &str, tool: Option<&str>, on_the_way: bool| shown(LiveReply::default().live(stream(text, tool), items, on_the_way));
        let done = [item("you", 1, "Fix it"), item("agent", 2, "Done.\n")];
        assert_eq!(live(&done, " Done.", None, false), None);
        assert_eq!(live(&done, " Done.", Some("Bash"), false), just(&[], "", true, false));
        assert_eq!(live(&done, "Done. And", None, false), just(&[], "Done. And", true, false));
        // One that begins as the last did is another, unless a call has ended it short of its end.
        assert_eq!(live(&done, "Do", None, false), just(&[], "Do", true, false));
        assert_eq!(live(&done, "Do", Some("Bash"), false), just(&[], "", true, false));
        // A call after it is read before the stream moves on.
        assert_eq!(live(&[item("agent", 2, "Done."), item("tool", 3, "Bash")], "Done.", None, false), None);
        assert_eq!(live(&[item("agent", 2, "Done."), item("you", 3, "Again")], "Done.", None, false), just(&[], "Done.", true, false));
        // Sent from here and not read yet, the same words again may be its reply to that.
        assert_eq!(live(&done, "Done.", None, true), just(&[], "Done.", true, false));
        // Nothing said yet: it's only writing.
        assert_eq!(live(&[item("agent", 2, "")], " ", None, false), just(&[], " ", true, false));
        assert_eq!(live(&[], "Done.", None, false), just(&[], "Done.", true, false));
    }
}
