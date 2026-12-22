//! The reply a session is writing, as its Mac sends it, with the messages that left it before the
//! conversation read here had them (the Mac's liveReply.ts `Left`). One leaves as the next begins,
//! or as the stream lets it go, while its record's copy is read only once a feed says the session
//! changed, and Claude Code holds a reply's lines back from its record until it knows how the
//! reply ended. It's kept where it was until the conversation has it or its turn is over, so it no
//! longer goes and comes back, and the record is read for it at once.

use codealong_peer::api;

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

/// What a page showed last of the reply, and what left it.
#[derive(Default)]
pub(crate) struct LiveReply {
    was: String,
    /// Each with the turn it was in, by where the prompt that began it is.
    left: Vec<(LeftReply, Option<(u64, u32)>)>,
    ids: u64,
}

impl LiveReply {
    /// The reply as the stream has it now, with what's kept of the messages before it, over a
    /// conversation read as far as `items`. `yours_on_the_way`: a message sent from here is on its
    /// way into it and not yet in what's read, so a reply like one read already may be anew.
    pub(crate) fn live(&mut self, stream: Option<api::Stream>, items: &[api::Item], yours_on_the_way: bool) -> Option<Live> {
        let (turn, said) = turn_now(items);
        let (streams, now) = (stream.is_some(), stream.as_ref().map_or("", |s| s.text.as_str()));
        let read = self.leaving(now, turn, &said);
        self.was = now.to_string();
        self.left.retain(|(l, of)| *of == turn && !begun_in(&l.text, &said));
        let left: Vec<LeftReply> = self.left.iter().map(|(l, _)| l.clone()).collect();
        // Its agent's stream holds a reply until its next call or the turn's end, though its record
        // may have it by then: read here, it isn't written out a second time. Still being written,
        // it's that one only word for word, as another can begin alike; with a call running, it's
        // whole but for an end the stream may lack.
        let calling = stream.as_ref().is_some_and(|s| s.tool.is_some());
        let written = !yours_on_the_way && !now.trim().is_empty() && if calling { begun_in(now, &said) } else { said.contains(&words_of(now)) };
        let (text, tool) = match stream {
            Some(s) if written => (String::new(), s.tool),
            Some(s) => (s.text, s.tool),
            None => (String::new(), None),
        };
        let writing = tool.is_some() || (streams && !written);
        (writing || !left.is_empty()).then_some(Live { left, text, tool, writing, read })
    }

    /// Lets go of all of it: the turn is over, or no page follows it.
    pub(crate) fn clear(&mut self) {
        self.was.clear();
        self.left.clear();
    }

    /// Keeps what was shown when `now` doesn't go on from it and the turn's words read (`said`)
    /// don't have it: whether it did.
    fn leaving(&mut self, now: &str, turn: Option<(u64, u32)>, said: &[String]) -> bool {
        let was = self.was.as_str();
        // Growing, or going back over what it said, it's the same message.
        if was.trim().is_empty() || now.starts_with(was.trim_end()) || (!now.trim().is_empty() && was.starts_with(now)) {
            return false;
        }
        if begun_in(was, said) || self.left.iter().any(|(l, _)| l.text == was) {
            return false;
        }
        self.ids += 1;
        self.left.push((LeftReply { id: self.ids, text: was.to_string() }, turn));
        if self.left.len() > LEFT_KEPT {
            self.left.remove(0);
        }
        true
    }
}

/// The turn going on, by where the prompt that began it is in what's read (none before any), and
/// what its agent has said in it since, as `words_of` has each.
fn turn_now(items: &[api::Item]) -> (Option<(u64, u32)>, Vec<String>) {
    let mut said = Vec::new();
    for i in items.iter().rev() {
        match i.kind.as_str() {
            "you" | "peer" | "codealong" => return (Some((i.cursor, i.n)), said),
            "agent" => said.push(words_of(&i.text)),
            _ => {}
        }
    }
    (None, said)
}

/// `text` with its runs of white space as single spaces: a record trims a reply, and what's
/// streamed ends with the line breaks after it.
fn words_of(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One of the replies `said` is `text`, or goes on from it: the stream can have stopped short of
/// its end.
fn begun_in(text: &str, said: &[String]) -> bool {
    let words = words_of(text);
    said.iter().any(|s| s.starts_with(&words))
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
