//! A bot named at the start of the start box (`@ops fix the build`), as the Mac's quick panel takes
//! one since 0.64 (quickMentions.ts, ui/useQuickMentions.ts): while the handle is typed, the bots it
//! could be, and once there's more after it, the bot the rest goes to, without asking a Mac where it
//! goes. Bots of one name on two Macs are told apart by the Mac's (`@mac-mini/ops`), and what's
//! typed never goes to either while it could be both.

use codealong_peer::client::Device;

use crate::bots::{bot_rows, BotRow};
use crate::quick::bot_why;
use crate::{Core, SessionRow};

/// The most bots offered for a handle being typed, as on the Mac.
const PICKS: usize = 10;

/// What an `@` at the start of the box comes to.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum BotMention {
    /// Its handle is still being typed: the bots it could be, the likeliest first; none where no bot
    /// that can be written to matches `typed`.
    Picking { typed: String, picks: Vec<MentionPick> },
    /// What's after the handle (`prompt`, empty until something is) goes to `bot`. `why` is what
    /// handing it over does, or what the bot is on.
    Hands { bot: BotRow, prompt: String, why: String },
    /// It names a bot that can't be written to from here, or several: what to do about it, in a few
    /// words and in a sentence.
    Blocked { title: String, why: String },
}

/// A bot a handle being typed could be.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MentionPick {
    pub bot: BotRow,
    /// What it's named by here, as it's written: `@ops`, or `@mac-mini/ops`.
    pub handle: String,
    /// What the box says once it's picked, and where the cursor goes in it (UTF-16, as UIKit counts):
    /// past the space after the name, where what it's to do is written.
    pub text: String,
    pub cursor: u32,
    pub why: String,
}

/// A Mac, as far as writing to its bots goes.
struct Home<'a> {
    key: &'a str,
    short: &'a str,
    name: &'a str,
    online: bool,
    /// It has this phone linked still: one that dropped it stays connected, and refuses what's sent.
    linked_back: bool,
    remote_control: bool,
}

impl<'a> Home<'a> {
    fn of(d: &'a Device) -> Home<'a> {
        Home { key: &d.key, short: &d.short, name: &d.name, online: d.online, linked_back: d.linked_back, remote_control: d.remote_control }
    }

    /// Its name without its owner's in front ("Sam's MacBook Pro" is "MacBook Pro"), as the Mac's
    /// badges have it (devices.ts `deviceLabel`).
    fn label(&self) -> &'a str {
        let first = self.name.split_whitespace().next().unwrap_or_default();
        let owned = ["'s", "\u{2019}s"].iter().any(|s| first.len() > s.len() && first.ends_with(s));
        let rest = self.name.trim_start().strip_prefix(first).unwrap_or_default().trim_start();
        if owned && !rest.is_empty() { rest } else { self.name }
    }

    /// The same as a word of a handle: `macbook-pro`.
    fn slug(&self) -> String {
        let words = self.label().to_lowercase();
        words.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
    }

    /// Why nothing goes to its bots from here now.
    fn why_not(&self) -> Option<String> {
        if !self.online {
            return Some(format!("{} isn't connected.", self.label()));
        }
        if !self.linked_back {
            return Some(format!("{} no longer has this phone linked. Link again.", self.label()));
        }
        (!self.remote_control).then(|| format!("Remote control is off on {}: turn it on there in Settings \u{203a} Devices.", self.label()))
    }
}

/// The bots there are, each once, and the Macs they're on.
struct Known<'a> {
    bots: Vec<&'a BotRow>,
    homes: &'a [Home<'a>],
}

impl<'a> Known<'a> {
    /// One that moved between Macs is shown by both for a while: the one that can be written to
    /// goes first (quickMentions.ts `knownBotsFor`).
    fn of(bots: &'a [BotRow], homes: &'a [Home<'a>]) -> Known<'a> {
        let mut known = Known { bots: Vec::new(), homes };
        let (reached, rest): (Vec<_>, Vec<_>) = bots.iter().partition(|b| known.why_not(b).is_none());
        for bot in reached.into_iter().chain(rest) {
            if !known.bots.iter().any(|b| b.id == bot.id) {
                known.bots.push(bot);
            }
        }
        known
    }

    fn home(&self, bot: &BotRow) -> Option<&'a Home<'a>> {
        self.homes.iter().find(|h| h.key == bot.device)
    }

    fn why_not(&self, bot: &BotRow) -> Option<String> {
        match self.home(bot) {
            Some(home) => home.why_not(),
            None => Some("Its Mac isn't linked any more.".into()),
        }
    }

    /// What a bot is named by: its own word, with its Mac's before it where another Mac has a bot of
    /// that name, by the Mac's short id where two of those are called the same.
    fn handle(&self, bot: &BotRow) -> String {
        let same: Vec<&&BotRow> = self.bots.iter().filter(|b| b.slug.eq_ignore_ascii_case(&bot.slug)).collect();
        if same.len() < 2 {
            return bot.slug.clone();
        }
        let slug_of = |b: &BotRow| self.home(b).map(|h| h.slug()).unwrap_or_default();
        let mac = slug_of(bot);
        let alone = !mac.is_empty() && !same.iter().any(|b| b.device != bot.device && slug_of(b) == mac);
        let mac = if alone { mac } else { self.home(bot).map(|h| h.short.to_string()).unwrap_or_default() };
        format!("{mac}/{}", bot.slug)
    }

    /// The bots a whole handle names: with a Mac's word before it, the one there; else those of that
    /// name, or, where none is, those called it.
    fn named(&self, handle: &str) -> Vec<&'a BotRow> {
        let of = |fits: &dyn Fn(&BotRow) -> bool| -> Vec<&'a BotRow> { self.bots.iter().copied().filter(|b| fits(b)).collect() };
        if let Some((mac, slug)) = handle.split_once(['/', ':']) {
            // A Mac whose name has no letters a handle can have is named by its short id alone.
            return of(&|b| !mac.is_empty() && b.slug.eq_ignore_ascii_case(slug) && self.home(b).is_some_and(|h| h.short.eq_ignore_ascii_case(mac) || h.slug() == mac));
        }
        let by_slug = of(&|b| b.slug.eq_ignore_ascii_case(handle));
        if by_slug.is_empty() { of(&|b| b.name.trim().to_lowercase() == handle) } else { by_slug }
    }
}

/// The text's leading `@word`.
struct Leading<'a> {
    /// What's before it: spaces, if anything.
    before: &'a str,
    /// The word without its `@`, or a `bot:` after that.
    word: &'a str,
    /// What's after it, from the space that ends it.
    rest: &'a str,
    /// Where the word is in the text, past its `@`, as UIKit counts (UTF-16).
    at: std::ops::RangeInclusive<usize>,
}

fn leading(text: &str) -> Option<Leading<'_>> {
    let start = text.len() - text.trim_start().len();
    let after = text[start..].strip_prefix('@')?;
    let end = after.find(char::is_whitespace).unwrap_or(after.len());
    let (word, rest) = after.split_at(end);
    let first = text[..start].encode_utf16().count() + 1;
    let at = first..=first + word.encode_utf16().count();
    let word = word.get(..4).filter(|p| p.eq_ignore_ascii_case("bot:")).map_or(word, |_| &word[4..]);
    Some(Leading { before: &text[..start], word, rest, at })
}

/// How well a bot fits what's typed of its handle, as the Mac scores it (`mentionScore`). A
/// project's default bot isn't in the feed, so it goes no further ahead here.
fn score(bot: &BotRow, handle: &str, typed: &str, project: &str) -> u32 {
    let names = [handle.to_lowercase(), bot.slug.to_lowercase(), bot.name.to_lowercase()];
    let fit = match typed {
        "" => 0,
        t if names.iter().any(|n| n == t) => 100,
        t if names.iter().any(|n| n.starts_with(t)) => 50,
        _ => 0,
    };
    fit + if !project.is_empty() && bot.project.eq_ignore_ascii_case(project) { 10 } else { 0 }
}

/// What an `@` at the start of `text` comes to, among `bots`, with the cursor at `cursor` (none for its
/// end); none where there's none, or it names no bot and more is typed after it, which is a prompt
/// like any other. A name the cursor is in is being typed, whatever comes after it
/// (quickMentions.ts `botMentionAt`): it can be put before a prompt written already, which stays.
fn mention(text: &str, cursor: Option<usize>, project: &str, bots: &[BotRow], homes: &[Home], why: &dyn Fn(&BotRow) -> String) -> Option<BotMention> {
    let Leading { before, word, rest, at } = leading(text)?;
    let known = Known::of(bots, homes);
    let typed = word.to_lowercase();
    let typing = cursor.map_or(rest.is_empty(), |c| at.contains(&c));
    if typing {
        let after = if rest.is_empty() { " " } else { rest };
        let mut picks: Vec<(u32, MentionPick)> = known
            .bots
            .iter()
            .filter(|b| known.why_not(b).is_none())
            .filter_map(|b| {
                let handle = known.handle(b);
                let mac = known.home(b).map(|h| h.label()).unwrap_or_default();
                let said = [handle.as_str(), &b.name, &format!("bot:{}", b.slug), b.takes.as_deref().unwrap_or_default(), &b.project, mac].join("\n").to_lowercase();
                said.contains(&typed).then(|| {
                    let cursor = format!("{before}@{handle} ").encode_utf16().count() as u32;
                    (score(b, &handle, &typed, project), MentionPick { bot: (*b).clone(), text: format!("{before}@{handle}{after}"), cursor, handle: format!("@{handle}"), why: why(b) })
                })
            })
            .collect();
        if !picks.is_empty() {
            picks.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.bot.name.to_lowercase().cmp(&y.bot.name.to_lowercase())).then_with(|| x.bot.key.cmp(&y.bot.key)));
            return Some(BotMention::Picking { typed: word.to_string(), picks: picks.into_iter().take(PICKS).map(|(_, p)| p).collect() });
        }
    }
    // A name that's a bot's is that bot's wherever the cursor is, so nothing starts in its place.
    let named = if typed.is_empty() { Vec::new() } else { known.named(&typed) };
    match named[..] {
        // With no bot to write to, an `@` is a word like any other, as one with a prompt after it is.
        [] => (typing && rest.is_empty() && known.bots.iter().any(|b| known.why_not(b).is_none())).then(|| BotMention::Picking { typed: word.to_string(), picks: Vec::new() }),
        [bot] => Some(match known.why_not(bot) {
            Some(why) => BotMention::Blocked { title: format!("{} can't be reached", bot.name), why },
            None => BotMention::Hands { bot: bot.clone(), prompt: rest.trim().to_string(), why: why(bot) },
        }),
        ref several => {
            let mut names: Vec<String> = several.iter().map(|b| format!("@{}", known.handle(b))).collect();
            let last = names.pop().unwrap_or_default();
            Some(BotMention::Blocked { title: format!("Pick which @{typed}"), why: format!("More than one Mac has a bot called that: write {} or {last}.", names.join(", ")) })
        }
    }
}

#[uniffi::export]
impl Core {
    /// What an `@` at the start of the start box's `text` comes to (`BotMention`), with the cursor
    /// at `cursor` in it (in UTF-16, as UIKit counts; none for its end), the bots of `project` (empty
    /// for all) ahead; none for any other text.
    pub fn bot_mention(&self, text: String, cursor: Option<u32>, project: String) -> Option<BotMention> {
        leading(&text)?;
        self.client.with_feeds(|feeds| {
            if feeds.iter().all(|(_, r)| r.bots.is_empty()) {
                return None;
            }
            // A bot's session can be in a worktree the list leaves out, or archived since it moved.
            let rows: Vec<SessionRow> = crate::session_rows(feeds, true);
            let bots = bot_rows(feeds, &rows);
            let homes: Vec<Home> = feeds.iter().map(|(d, _)| Home::of(d)).collect();
            mention(&text, cursor.map(|c| c as usize), &project, &bots, &homes, &|b| bot_why(b, rows.iter().find(|r| b.session.as_ref() == Some(&r.key))))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::bots::BotCard;
    use codealong_peer::feed::Replica;

    /// Atlas has Ops and Release, Kestrel an Ops of its own and Triage.
    fn bots(at: &[(&str, &[&str])]) -> Vec<BotRow> {
        let replicas: Vec<Replica> = at
            .iter()
            .map(|(short, slugs)| Replica {
                bots: slugs.iter().map(|s| BotCard { id: format!("b-{short}-{s}"), slug: s.to_string(), name: format!("{}{}", s[..1].to_uppercase(), &s[1..]), ..BotCard::default() }).collect(),
                ..Replica::default()
            })
            .collect();
        let feeds: Vec<_> = at.iter().zip(&replicas).map(|((short, _), r)| (crate::bots::tests::device(short, short), r)).collect();
        bot_rows(&feeds, &[])
    }

    const ATLAS: Home = Home { key: "key-m1", short: "m1", name: "Sam\u{2019}s Mac mini", online: true, linked_back: true, remote_control: true };
    const KESTREL: Home = Home { key: "key-m2", short: "m2", name: "Kestrel", online: true, linked_back: true, remote_control: true };

    fn at(text: &str, project: &str, bots: &[BotRow], homes: &[Home]) -> Option<BotMention> {
        mention(text, None, project, bots, homes, &|b| format!("{} is here", b.name))
    }

    fn picks(text: &str, project: &str, bots: &[BotRow], homes: &[Home]) -> Vec<String> {
        match at(text, project, bots, homes) {
            Some(BotMention::Picking { picks, .. }) => picks.into_iter().map(|p| p.handle).collect(),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn a_handle_being_typed_offers_the_bots_it_could_be() {
        let mut two = bots(&[("m1", &["ops", "release"]), ("m2", &["triage"])]);
        let homes = [ATLAS, KESTREL];
        assert_eq!(picks("@", "", &two, &homes), ["@ops", "@release", "@triage"]);
        // What it starts with goes ahead of what only has it, whichever comes first by name.
        two[0].takes = Some("Release notes and builds".into());
        assert_eq!(picks("@relea", "", &two, &homes), ["@release", "@ops"]);
        assert_eq!(picks("@BOT:Tri", "", &two, &homes), ["@triage"]);
        // With nothing to tell them apart, the project's own.
        two[2].project = "Atlas".into();
        assert_eq!(picks("@", "atlas", &two, &homes), ["@triage", "@ops", "@release"]);
        // Picked, the box goes on from it.
        let Some(BotMention::Picking { picks, typed }) = at("  @tri", "", &two, &homes) else { panic!() };
        assert_eq!((typed.as_str(), picks[0].text.as_str(), picks[0].why.as_str()), ("tri", "  @triage ", "Triage is here"));
        assert!(matches!(at("@nobody", "", &two, &homes), Some(BotMention::Picking { picks, .. }) if picks.is_empty()));
        // Only at the start.
        assert!(at("ask @ops", "", &two, &homes).is_none() && at("ops", "", &two, &homes).is_none() && at("", "", &two, &homes).is_none());
    }

    #[test]
    fn what_follows_a_handle_goes_to_its_bot_alone() {
        let two = bots(&[("m1", &["ops"]), ("m2", &["triage"])]);
        let homes = [ATLAS, KESTREL];
        let hands = |text: &str| match at(text, "", &two, &homes) {
            Some(BotMention::Hands { bot, prompt, .. }) => Some((bot.key, prompt)),
            _ => None,
        };
        assert_eq!(hands("@ops fix the build\nand say when "), Some(("@m1:b-m1-ops".into(), "fix the build\nand say when".into())));
        assert_eq!(hands("@bot:Triage look"), Some(("@m2:b-m2-triage".into(), "look".into())));
        // Named whole, and nothing written for it yet.
        assert_eq!(hands("@ops "), Some(("@m1:b-m1-ops".into(), String::new())));
        // One that names no bot is a prompt like any other.
        assert!(at("@types/node is out of date", "", &two, &homes).is_none() && at("@ ops", "", &two, &homes).is_none());
        assert!(at("@op fix it", "", &two, &homes).is_none());
    }

    #[test]
    fn a_name_the_cursor_is_in_is_being_typed_whatever_follows() {
        let two = bots(&[("m1", &["ops"]), ("m2", &["triage"])]);
        let with = |text: &str, cursor: usize| mention(text, Some(cursor), "", &two, &[ATLAS, KESTREL], &|_| String::new());
        let picked = |text: &str, cursor: usize| match with(text, cursor) {
            Some(BotMention::Picking { picks, .. }) => picks.into_iter().map(|p| p.text).collect::<Vec<_>>(),
            other => panic!("{text} at {cursor}: {other:?}"),
        };
        // Put before a prompt written already, which stays after the name picked.
        assert_eq!(picked("@op fix the build", 3), ["@ops fix the build"]);
        assert_eq!(picked("@op\nfix the build", 2), ["@ops\nfix the build"]);
        assert_eq!(picked("\u{3000}@tri", 5), ["\u{3000}@triage "]);
        // Past it, or before its `@`, it's written.
        assert!(matches!(with("@ops fix the build", 18), Some(BotMention::Hands { .. })));
        assert!(matches!(with("@ops fix the build", 0), Some(BotMention::Hands { .. })));
        assert!(matches!(with("@ops", 0), Some(BotMention::Hands { prompt, .. }) if prompt.is_empty()));
        assert!(with("@op fix the build", 4).is_none());
        // As UIKit counts: a wide space is one, whatever its bytes.
        assert_eq!(picked("\u{3000}@tri", 2), ["\u{3000}@triage "]);
        // A word that's no bot's is a prompt's, with the cursor in it too.
        assert!(with("@types/node is out of date", 4).is_none());
        // Picked, the cursor goes past the name, in what was written after it too.
        let at = |text: &str, cursor: usize| match with(text, cursor) {
            Some(BotMention::Picking { picks, .. }) => picks[0].cursor,
            other => panic!("{other:?}"),
        };
        assert_eq!((at("@op", 3), at("@ops fix the build", 2), at("\u{3000}@tri", 5)), (5, 5, 9));
    }

    #[test]
    fn bots_of_one_name_are_told_apart_by_their_macs() {
        let two = bots(&[("m1", &["ops"]), ("m2", &["ops", "triage"])]);
        let homes = [ATLAS, KESTREL];
        assert_eq!(picks("@ops", "", &two, &homes), ["@mac-mini/ops", "@kestrel/ops"]);
        let of = |text: &str, homes: &[Home]| at(text, "", &two, homes);
        assert!(matches!(of("@mac-mini/ops go", &homes), Some(BotMention::Hands { bot, .. }) if bot.device == "key-m1"));
        assert!(matches!(of("@M2:ops go", &homes), Some(BotMention::Hands { bot, .. }) if bot.device == "key-m2"));
        assert_eq!(of("@ops go", &homes), Some(BotMention::Blocked { title: "Pick which @ops".into(), why: "More than one Mac has a bot called that: write @mac-mini/ops or @kestrel/ops.".into() }));
        // Two Macs called the same go by their short ids.
        let same = [Home { name: "Mac mini", ..ATLAS }, Home { name: "Sam's Mac mini", ..KESTREL }];
        assert_eq!(picks("@ops", "", &two, &same), ["@m1/ops", "@m2/ops"]);
        // As does one whose name a handle can't have.
        let named = [Home { name: "\u{66f8}\u{658e}", ..ATLAS }, KESTREL];
        assert_eq!(picks("@ops", "", &two, &named), ["@m1/ops", "@kestrel/ops"]);
        assert!(at("@/ops go", "", &two, &named).is_none());
        // One that's away isn't offered, but still tells the other's name apart, so nothing goes to
        // the wrong one.
        let away = [Home { online: false, ..ATLAS }, KESTREL];
        assert_eq!(picks("@ops", "", &two, &away), ["@kestrel/ops"]);
        assert!(matches!(of("@ops go", &away), Some(BotMention::Blocked { .. })));
        // A bot that moved is one bot, the one that can be written to.
        let mut moved = bots(&[("m1", &["ops"]), ("m2", &["ops"])]);
        moved[1].id = moved[0].id.clone();
        assert!(matches!(at("@ops go", "", &moved, &away), Some(BotMention::Hands { bot, .. }) if bot.device == "key-m2"));
    }

    #[test]
    fn one_that_cant_be_written_to_says_why() {
        let one = bots(&[("m1", &["ops"]), ("m2", &["triage"])]);
        let why = |atlas: Home| match at("@ops go", "", &one, &[atlas, KESTREL]) {
            Some(BotMention::Blocked { title, why }) => (title, why),
            other => panic!("{other:?}"),
        };
        assert_eq!(why(Home { online: false, ..ATLAS }), ("Ops can't be reached".into(), "Mac mini isn't connected.".into()));
        assert_eq!(why(Home { remote_control: false, ..ATLAS }).1, "Remote control is off on Mac mini: turn it on there in Settings \u{203a} Devices.");
        // Wherever the cursor is in it, and with nothing after it yet: nothing starts in its place,
        // whether or not there's another bot to write to.
        let away = Home { online: false, ..ATLAS };
        for (text, cursor) in [("@ops go", Some(2)), ("@ops go", Some(0)), ("@ops", None), ("@ops", Some(1))] {
            for kestrel in [KESTREL, Home { online: false, ..KESTREL }] {
                let homes = [Home { ..away }, kestrel];
                assert!(matches!(mention(text, cursor, "", &one, &homes, &|_| String::new()), Some(BotMention::Blocked { .. })), "{text} at {cursor:?}");
            }
        }
        // One that dropped this phone is connected still, and lists its bots as it last did.
        let forgot = Home { linked_back: false, ..ATLAS };
        assert_eq!(why(forgot).1, "Mac mini no longer has this phone linked. Link again.");
        assert_eq!(picks("@", "", &one, &[Home { linked_back: false, ..ATLAS }, KESTREL]), ["@triage"]);
        // With none to write to, an `@` is only text.
        assert!(at("@", "", &one, &[Home { online: false, ..ATLAS }, Home { online: false, ..KESTREL }]).is_none());
    }
}
