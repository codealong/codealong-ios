//! Going through what waits on you, one page after another, as every Mac window does (the main
//! repo's `queue.ts`): the order they go through it in (`by_place`), and what's left after the
//! page shown (`left_after`). Which sessions and PRs wait on you, and what's been dealt with here,
//! are the store's; where it goes next from is the Mac's rule, kept here so it has tests.

use std::cmp::Ordering;
use std::collections::HashMap;

use codealong_peer::feed::QueueSettings;

use crate::{raised_order, Feeds, Pending, QuickGroup, Raised};

/// What something waits on you as, in the order the queue goes to them unless you put them in
/// another (queue.ts `WAITS`): a session that needs you, a PR waiting on your review, one of yours
/// ready to merge, a todo that's due, a turn that ended. A Mac's todos that are ready to start come
/// once nothing waits, so they're on its Todos page here.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Waits {
    Needs,
    Reviews,
    Merges,
    Due,
    Unread,
}

impl Waits {
    const ALL: [Waits; 5] = [Waits::Needs, Waits::Reviews, Waits::Merges, Waits::Due, Waits::Unread];

    /// Its name in a Mac's `[queue] order` (config_types.rs `QUEUE_KINDS`).
    fn name(self) -> &'static str {
        match self {
            Waits::Needs => "needs",
            Waits::Reviews => "reviews",
            Waits::Merges => "merges",
            Waits::Due => "due",
            Waits::Unread => "unread",
        }
    }

    /// It waits on you as a Mac's queue has it. One from before 0.63 doesn't say what's in its
    /// queue, and has everything it tells of.
    pub(crate) fn waits_on(self, queue: Option<&QueueSettings>) -> bool {
        matches!(self, Waits::Needs | Waits::Unread) || queue.is_none_or(|q| q.order.iter().any(|k| k == self.name()))
    }

    /// It goes by how long it has waited (queue.ts `BY_WAIT`), which `QueueOrder::newest_first`
    /// turns round: a todo that's due goes by its day.
    fn by_wait(self) -> bool {
        self != Waits::Due
    }
}

/// How the queue goes through what waits on you: a Mac's Settings › Queue.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct QueueOrder {
    /// The kinds, the first first. One that isn't there comes last: another Mac has it in its own.
    /// Several go as the default order has them.
    pub kinds: Vec<Waits>,
    /// Within a kind that goes by its wait, the latest to wait goes first, not the one that has
    /// waited longest (`[queue] newest_first`). A Mac from before 0.63 has the longest first.
    pub newest_first: bool,
}

impl Default for QueueOrder {
    fn default() -> Self {
        QueueOrder { kinds: Waits::ALL.to_vec(), newest_first: false }
    }
}

impl QueueOrder {
    fn of(settings: &QueueSettings) -> Self {
        let kinds = settings.order.iter().filter_map(|k| Waits::ALL.into_iter().find(|w| w.name() == k)).collect();
        QueueOrder { kinds, newest_first: settings.newest_first }
    }

    /// `place` goes ahead of those of its kind that have waited longer (queue.ts `Place.newest`).
    fn newest(&self, place: &QueuePlace) -> bool {
        self.newest_first && place.waits.by_wait()
    }

    /// Where something comes by what it waits as, a review whose repo puts reviews first ahead of
    /// them all (queue.ts `rankIn`), and the kinds only another Mac has after the rest, each by
    /// itself.
    fn rank(&self, place: &QueuePlace) -> usize {
        let usual = || self.kinds.len() + Waits::ALL.iter().position(|k| *k == place.waits).unwrap_or(0);
        if place.first && place.waits == Waits::Reviews { 0 } else { 1 + self.kinds.iter().position(|k| *k == place.waits).unwrap_or_else(usual) }
    }
}

/// The order the queue goes by here, where every Mac's is one list: the first linked of the Macs
/// that say. What's in it is each Mac's own to say of what's on it (`Waits::waits_on`).
pub(crate) fn queue_order(feeds: &Feeds) -> QueueOrder {
    feeds.iter().find_map(|(_, replica)| replica.device.queue.as_ref()).map(QueueOrder::of).unwrap_or_default()
}

/// Where something that waits on you stands in the queue (queue.ts `Place`): what has it ahead of
/// the rest, what it waits as, since when, and its key, for a tie.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct QueuePlace {
    pub key: String,
    pub waits: Waits,
    /// When it began waiting as it does: a session's status, the latest request for a review.
    pub since: i64,
    /// What has a session ahead of the rest of what waits on you, as its row says.
    pub raised: Option<Raised>,
    /// A finished turn that's only yours to read (`SessionRow::waits_finished`): after the rest of
    /// its kind.
    pub finished: bool,
    /// A review whose repo puts its reviews first (`PrRow::review_first`).
    pub first: bool,
}

/// One you went on from on the way to the page shown (queue.ts `Passed`): when it had begun to wait
/// then, and when you went.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct QueuePassed {
    pub key: String,
    pub since: i64,
    pub at: i64,
}

/// A heading and its rows in the store's swipe queue. Only the positions cross back to Swift,
/// which already has the sessions and PRs.
#[derive(uniffi::Record, Debug, PartialEq, Eq)]
pub struct QueueSection {
    pub group: QuickGroup,
    pub indices: Vec<u32>,
}

/// What you did, going through what waits, with what a session waits on you for.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// A call allowed, once or from now on, with Accept all too, or another session's message let in.
    Allowed,
    /// Its move to another account allowed: its page follows it there.
    MoveAllowed,
    /// Its questions answered, by your picks or a message held for it.
    Answered,
    /// Turned down, which is where you're likeliest to have more to say.
    Denied,
    /// An ask of its bot's answered or dismissed, or what it offers archived or merged.
    BotAsk,
}

/// Whether going through what waits goes on by itself once what you did went, rather than stay and offer
/// the next, as the Mac's Queue, waiting window and notch have it (queue.ts `clickAdvances`,
/// SessionApproval.tsx `promptAllow`, SessionPanel.tsx `showsBotAsks`, BotAsk.tsx `trayAdvance`): not
/// while it still waits on you for something, by its harness (`still_waits`) or its bot (`asks_left`),
/// nor while you're writing to it.
#[uniffi::export]
pub fn settling_goes_on(how: Settled, still_waits: bool, asks_left: u32, writing: bool) -> bool {
    !matches!(how, Settled::MoveAllowed | Settled::Denied) && !still_waits && asks_left == 0 && !writing
}

/// What a session is dealt with by (`handled`, which `left_after` goes by), once you've done what it
/// waited `since` for: that, or what it `was` by already where that's the later. With an ask of its bot's
/// still open (`bot_asks`), nothing: that waits on you whatever else you did there, and what the row says
/// it waits since can go back to before the ask (a turn that asked, then went quiet).
#[uniffi::export]
pub fn dealt_since(since: i64, was: Option<i64>, bot_asks: bool) -> i64 {
    if bot_asks { 0 } else { was.map_or(since, |w| w.max(since)) }
}

/// How long after your answer a Mac can still say the session waits on the same, under another id
/// (`prompt_closing`): asked past that, it's another that asks the same.
const CLOSING: i64 = 4_000;

/// A prompt you answered here, and when its Mac said the answer went, by this phone's clock.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct AnsweredPrompt {
    pub prompt: Pending,
    pub at: i64,
}

/// The start of the ids a Mac gives what Claude Code's hook hands it (asks.rs `is_ask_id`).
const HOOKED: &str = "ask-";

/// Whether `now`, what its Mac says at `at` a session waits on you for, is the prompt you've answered
/// here, on its way out. Its Mac can say so for a moment by the same id. And it has Claude Code's
/// prompts from the plugin's hook under one id and, between your answer and the session going on, reads
/// the same off its job or its record under another (the main repo's claude/pending.rs `pending`), so
/// one of those that asks the same in the same words is that one too, for as long as that takes
/// (`CLOSING`). Another the hook hands over is another, however alike.
#[uniffi::export]
pub fn prompt_closing(answered: AnsweredPrompt, now: Pending, at: i64) -> bool {
    let was = answered.prompt;
    if (&was.id, was.instance) == (&now.id, now.instance) {
        return true;
    }
    let asks = |p: &Pending| p.questions.iter().map(|q| q.question.clone()).collect::<Vec<_>>();
    let read_off = was.id.starts_with(HOOKED) && !now.id.starts_with(HOOKED) && now.instance.is_none();
    let same_input = was.input.is_none() || now.input.is_none() || was.input == now.input;
    read_off && at - answered.at < CLOSING && was.label == now.label && same_input && asks(&was) == asks(&now)
}

/// The page starts at the top, so each kind is together, except that raised items of every
/// kind lead under one heading. The reviews that go first have a heading of their own only where
/// another kind comes between them and the rest (quick.ts `attentionRows`). A simulator check can
/// supply them in any order.
#[uniffi::export]
pub fn queue_sections(places: Vec<QueuePlace>) -> Vec<QueueSection> {
    let review = |p: &QueuePlace, first: bool| p.raised.is_none() && p.waits == Waits::Reviews && p.first == first;
    let after_first = places.iter().rposition(|p| review(p, true)).map_or(&places[..0], |i| &places[i + 1..]);
    let apart = after_first.iter().position(|p| review(p, false)).is_some_and(|i| i > 0);
    let mut sections: Vec<QueueSection> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        let group = match (place.raised.is_some(), place.waits) {
            (true, _) => QuickGroup::Top,
            _ if apart && review(place, true) => QuickGroup::FirstReviews,
            (_, Waits::Needs) => QuickGroup::NeedsYou,
            (_, Waits::Reviews) => QuickGroup::Reviews,
            (_, Waits::Merges) => QuickGroup::Merges,
            (_, Waits::Due) => QuickGroup::Due,
            (_, Waits::Unread) => QuickGroup::YourTurn,
        };
        if let Some(section) = sections.iter_mut().find(|s| s.group == group) {
            section.indices.push(i as u32);
        } else {
            sections.push(QueueSection { group, indices: vec![i as u32] });
        }
    }
    sections
}

/// The order what waits on you is gone through in (queue.ts `byPlace`): the ones moved to the top,
/// that paged you or on urgent work first (`raised_order`), whatever they wait as; then by kind in your order (`QueueOrder`), each the longest wait first,
/// with the finished turns that are only yours to read after the ones that want something, so
/// one that comes to wait, or comes back after you answered it, joins the end of its kind and
/// never goes ahead of the ones that have waited longer, unless it's moved to the top. Its wait
/// isn't moved for that: what's been dealt with goes by it. With `QueueOrder::newest_first` each
/// kind is a stack instead, the latest to wait first, and everything else as above. The list by
/// what needs you goes the same way (`inbox_order_by`); the others have orders of their own, which
/// this doesn't follow.
pub(crate) fn by_place(order: &QueueOrder, a: &QueuePlace, b: &QueuePlace) -> Ordering {
    let wait = |p: &QueuePlace| if order.newest(p) { -p.since } else { p.since };
    raised_order(a.raised.as_ref(), b.raised.as_ref()).then_with(|| (order.rank(a), a.finished, wait(a), &a.key).cmp(&(order.rank(b), b.finished, wait(b), &b.key)))
}

/// The keys of what's left after `key`, the next first (queue.ts `leftAfter`): those after it in
/// the queue's order, then those before it (the ones gone on from, and any that came to wait ahead
/// of where you are), without it and the ones dealt with (`handled`, by when the wait each was
/// dealt with began) until they wait on you anew. One `places` no longer has goes on from where it
/// stood (`was`, while that's its own: answered, its Mac can show it working before the answer's
/// in); one that never waited goes from the top. One moved to the top since you came to `key`
/// (`came`), or already there (on urgent work, say) and come to wait since, goes in among those after
/// it, though it's ahead of where you are: you haven't passed it. One moved there before, which you went past, comes round as any you went on from does, so
/// going from one moved to the top to another never comes back round to the first. The latest first,
/// one that came to wait since you came to `key` goes in there too: it would come round last of all
/// otherwise. Gone on to, it stands ahead of the ones you went on from to get there, so those
/// (`passed`, the first gone on from first) come after everything else, in that order, until each
/// waits on you anew or is moved to the top.
#[uniffi::export]
pub fn left_after(places: Vec<QueuePlace>, key: String, handled: HashMap<String, i64>, was: Option<QueuePlace>, came: Option<i64>, order: QueueOrder, passed: Vec<QueuePassed>) -> Vec<String> {
    let mut places = places;
    places.sort_by(|a, b| by_place(&order, a, b));
    let from = places.iter().find(|p| p.key == key).cloned().or(was.filter(|w| w.key == key));
    let at = from.map_or(0, |f| places.iter().position(|p| by_place(&order, p, &f) == Ordering::Greater).unwrap_or(places.len()));
    let after = places.split_off(at);
    let fresh = |p: &QueuePlace| came.is_some_and(|c| p.raised.as_ref().is_some_and(|r| r.at.max(p.since) > c) || (order.newest(p) && p.since > c));
    let (mut ahead, before): (Vec<QueuePlace>, Vec<QueuePlace>) = places.into_iter().partition(fresh);
    // In the queue's order: one an agent moved up still waits behind one you moved there.
    ahead.extend(after);
    ahead.sort_by(|a, b| by_place(&order, a, b));
    // When you went on from one, among those you did, however often: none for the rest, which lead.
    let turn = |p: &QueuePlace| {
        let at = passed.iter().rposition(|x| x.key == p.key).filter(|_| order.newest_first)?;
        (p.since <= passed[at].since && p.raised.as_ref().is_none_or(|r| r.at <= passed[at].at)).then_some(at)
    };
    let mut left: Vec<QueuePlace> = ahead.into_iter().chain(before).filter(|p| p.key != key && handled.get(&p.key).is_none_or(|dealt| p.since > *dealt)).collect();
    left.sort_by_key(turn);
    left.into_iter().map(|p| p.key).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left_after(places: Vec<QueuePlace>, key: String, handled: HashMap<String, i64>, was: Option<QueuePlace>, came: Option<i64>) -> Vec<String> {
        super::left_after(places, key, handled, was, came, QueueOrder::default(), vec![])
    }

    fn place(key: &str, waits: Waits, since: i64) -> QueuePlace {
        QueuePlace { key: key.into(), waits, since, raised: None, finished: false, first: false }
    }

    // As the Mac's tests have them: A and B need you, C and D are finished turns.
    fn waiting() -> Vec<QueuePlace> {
        vec![place("A", Waits::Needs, 10), place("B", Waits::Needs, 20), place("C", Waits::Unread, 30), place("D", Waits::Unread, 40)]
    }

    fn none() -> HashMap<String, i64> {
        HashMap::new()
    }

    #[test]
    fn the_queue_page_starts_at_the_top_and_skips_answered_items_just_as_swiping_does() {
        let places = vec![
            place("turn", Waits::Unread, 1),
            place("review", Waits::Reviews, 8),
            place("asked", Waits::Needs, 4),
            place("answered", Waits::Needs, 3),
            raised("top", Waits::Unread, 5, 10, false),
        ];
        let handled = HashMap::from([("answered".into(), 3)]);
        let page = left_after(places.clone(), String::new(), handled.clone(), None, None);
        assert_eq!(page, ["top", "asked", "review", "turn"]);
        let shown = page.iter().map(|key| places.iter().find(|p| &p.key == key).unwrap().clone()).collect();
        assert_eq!(queue_sections(shown), [
            QueueSection { group: QuickGroup::Top, indices: vec![0] },
            QueueSection { group: QuickGroup::NeedsYou, indices: vec![1] },
            QueueSection { group: QuickGroup::Reviews, indices: vec![2] },
            QueueSection { group: QuickGroup::YourTurn, indices: vec![3] },
        ]);
        let next = left_after(places, page[0].clone(), handled, None, None);
        assert_eq!(next, page[1..]);
    }

    #[test]
    fn a_mixed_queue_has_only_one_heading_for_each_kind() {
        assert!(queue_sections(vec![]).is_empty());
        let places = vec![raised("a", Waits::Needs, 1, 2, false), place("b", Waits::Needs, 2), raised("c", Waits::Unread, 3, 4, true)];
        assert_eq!(queue_sections(places), [
            QueueSection { group: QuickGroup::Top, indices: vec![0, 2] },
            QueueSection { group: QuickGroup::NeedsYou, indices: vec![1] },
        ]);
    }

    fn after(places: Vec<QueuePlace>, key: &str) -> Vec<String> {
        left_after(places, key.into(), none(), None, None)
    }

    fn raised(key: &str, waits: Waits, since: i64, at: i64, agent: bool) -> QueuePlace {
        QueuePlace { raised: Some(Raised::moved(at, agent)), ..place(key, waits, since) }
    }

    #[test]
    fn goes_through_the_most_urgent_kind_first_each_the_longest_wait_first_whatever_the_lists_order() {
        let review = place("R", Waits::Reviews, 5);
        let mut shuffled = waiting();
        shuffled.reverse();
        shuffled.insert(1, review);
        assert_eq!(after(shuffled, ""), ["A", "B", "R", "C", "D"]);
        // A key settles a tie.
        assert_eq!(after(vec![place("C2", Waits::Unread, 30), place("C", Waits::Unread, 30)], ""), ["C", "C2"]);
    }

    #[test]
    fn takes_the_finished_turns_after_the_rest_of_your_turn_unless_moved_up() {
        let finished = |p: QueuePlace| QueuePlace { finished: true, ..p };
        // F ended first, but it's only yours to read: after C and D; not after what needs you.
        let mut places = waiting();
        places.push(finished(place("F", Waits::Unread, 5)));
        assert_eq!(after(places.clone(), ""), ["A", "B", "C", "D", "F"]);
        places.push(QueuePlace { raised: Some(Raised::moved(1, false)), ..finished(place("G", Waits::Unread, 6)) });
        assert_eq!(after(places, ""), ["G", "A", "B", "C", "D", "F"]);
    }

    #[test]
    fn goes_on_from_the_one_shown_then_back_round_to_the_ones_before_it() {
        assert_eq!(after(waiting(), "A"), ["B", "C", "D"]);
        assert_eq!(after(waiting(), "C"), ["D", "A", "B"]);
        // Not in the queue, and never was (it runs): from the top.
        assert_eq!(after(waiting(), "W"), ["A", "B", "C", "D"]);
        assert_eq!(after(waiting(), ""), ["A", "B", "C", "D"]);
        // The last one goes round to the top.
        assert_eq!(after(waiting(), "D"), ["A", "B", "C"]);
    }

    #[test]
    fn goes_on_from_where_an_answered_one_stood_once_it_no_longer_waits() {
        // B was answered and its Mac shows it working before the answer's in: on to C, and A,
        // gone on from to get to B, still comes after the rest.
        let rest: Vec<QueuePlace> = waiting().into_iter().filter(|p| p.key != "B").collect();
        let b = place("B", Waits::Needs, 20);
        assert_eq!(left_after(rest.clone(), "B".into(), none(), Some(b.clone()), None), ["C", "D", "A"]);
        // Where another stood says nothing of this one's.
        assert_eq!(left_after(rest, "W".into(), none(), Some(b), None), ["A", "C", "D"]);
    }

    #[test]
    fn takes_one_that_comes_to_wait_ahead_of_where_you_are_round_after_the_rest() {
        // On C, a turn that ended: N comes to need you. It's after D, before going round to A and B.
        let mut places = waiting();
        places.push(place("N", Waits::Needs, 50));
        assert_eq!(after(places, "C"), ["D", "A", "B", "N"]);
    }

    #[test]
    fn leaves_out_what_was_dealt_with_until_it_waits_anew() {
        let handled = HashMap::from([("B".to_string(), 20)]);
        assert_eq!(left_after(waiting(), "A".into(), handled.clone(), None, None), ["C", "D"]);
        let again: Vec<QueuePlace> = waiting().into_iter().map(|p| if p.key == "B" { place("B", Waits::Needs, 50) } else { p }).collect();
        assert_eq!(left_after(again, "A".into(), handled, None, None), ["B", "C", "D"]);
    }

    #[test]
    fn puts_one_that_waits_again_after_you_answered_it_behind_the_ones_that_waited_longer() {
        // C's turn ended again after you answered it: D has waited longer now.
        let again: Vec<QueuePlace> = waiting().into_iter().map(|p| if p.key == "C" { place("C", Waits::Unread, 50) } else { p }).collect();
        assert_eq!(left_after(again, "B".into(), HashMap::from([("C".to_string(), 30)]), None, None), ["D", "C", "A"]);
    }

    #[test]
    fn has_reviews_after_what_needs_you_and_before_the_turns_that_ended_however_long_they_waited() {
        let places = vec![place("old turn", Waits::Unread, 1), place("review", Waits::Reviews, 100), place("needs", Waits::Needs, 200)];
        assert_eq!(after(places.clone(), ""), ["needs", "review", "old turn"]);
        assert_eq!(after(places, "review"), ["old turn", "needs"]);
    }

    fn settings(order: &[&str]) -> QueueSettings {
        QueueSettings { order: order.iter().map(|k| k.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn goes_by_the_order_a_mac_has_in_its_settings() {
        let places = vec![place("needs", Waits::Needs, 50), place("review", Waits::Reviews, 40), place("merge", Waits::Merges, 30), place("due", Waits::Due, 20), place("turn", Waits::Unread, 10)];
        let by = |order: QueueOrder, places: &[QueuePlace]| super::left_after(places.to_vec(), String::new(), none(), None, None, order, vec![]);
        assert_eq!(by(QueueOrder::default(), &places), ["needs", "review", "merge", "due", "turn"]);
        // Todos ready to start, and a kind this build doesn't know, are passed over.
        let yours = QueueOrder::of(&settings(&["needs", "a-kind-to-come", "reviews", "unread", "merges", "due", "ready"]));
        assert_eq!(yours.kinds, [Waits::Needs, Waits::Reviews, Waits::Unread, Waits::Merges, Waits::Due]);
        assert_eq!(by(yours.clone(), &places), ["needs", "review", "turn", "merge", "due"]);
        // Those only another Mac has in its queue come after the rest, in the usual order.
        assert_eq!(by(QueueOrder::of(&settings(&["unread", "needs"])), &places[..3]), ["needs", "review", "merge"]);
        // Those kinds each stay together.
        let two = [place("merge", Waits::Merges, 1), place("due", Waits::Due, 2), place("merge2", Waits::Merges, 3), place("needs", Waits::Needs, 9)];
        assert_eq!(by(QueueOrder::of(&settings(&["unread", "needs"])), &two), ["needs", "merge", "merge2", "due"]);
        let sessions_only = QueueOrder::of(&settings(&["unread", "needs"]));
        assert_eq!(by(QueueOrder { newest_first: true, ..sessions_only }, &two), ["needs", "merge2", "merge", "due"]);
        // A repo that puts its reviews first has them ahead of all of it, but for what you moved up.
        let mut first = places;
        first.push(QueuePlace { first: true, ..place("first", Waits::Reviews, 99) });
        first.push(raised("up", Waits::Unread, 5, 7, false));
        assert_eq!(by(yours, &first), ["up", "first", "needs", "review", "turn", "merge", "due"]);
    }

    fn stack() -> QueueOrder {
        QueueOrder::of(&QueueSettings { newest_first: true, ..settings(&["needs", "reviews", "merges", "due", "unread"]) })
    }

    #[test]
    fn goes_to_the_latest_first_within_a_kind_when_the_mac_does() {
        // As the Mac's tests have it: the kinds, what was moved up, the finished turns and the todos
        // that are due stay where they were.
        let mut places = waiting();
        places.extend([place("R1", Waits::Reviews, 5), place("R2", Waits::Reviews, 6), place("M1", Waits::Merges, 1), place("M2", Waits::Merges, 2), place("T1", Waits::Due, 1), place("T2", Waits::Due, 2)]);
        places.push(QueuePlace { finished: true, ..place("F", Waits::Unread, 90) });
        places.push(QueuePlace { first: true, ..place("first", Waits::Reviews, 1) });
        places.push(raised("up", Waits::Unread, 1, 7, false));
        let by = |order: QueueOrder| super::left_after(places.clone(), String::new(), none(), None, None, order, vec![]);
        assert_eq!(by(stack()), ["up", "first", "B", "A", "R2", "R1", "M2", "M1", "T1", "T2", "D", "C", "F"]);
        assert_eq!(by(QueueOrder::default()), ["up", "first", "A", "B", "R1", "R2", "M1", "M2", "T1", "T2", "C", "D", "F"]);
        // A key settles a tie the same way.
        assert_eq!(super::left_after(vec![place("C2", Waits::Unread, 30), place("C", Waits::Unread, 30)], String::new(), none(), None, None, stack(), vec![]), ["C", "C2"]);
    }

    #[test]
    fn the_latest_first_goes_next_to_one_that_came_to_wait_since_you_came_and_round_to_one_you_went_past() {
        let mut places = vec![place("A", Waits::Needs, 10), place("C", Waits::Unread, 30), place("D", Waits::Unread, 40)];
        places.push(place("N", Waits::Unread, 150));
        let on_c = |order: QueueOrder, handled: HashMap<String, i64>, came: i64| super::left_after(places.clone(), "C".into(), handled, None, Some(came), order, vec![]);
        // On C since 100, gone on to from D: N comes to wait, so it's next, and D still comes round.
        assert_eq!(on_c(stack(), none(), 100), ["N", "A", "D"]);
        // It was there as you came to C, and you went past it.
        assert_eq!(on_c(stack(), none(), 200), ["A", "N", "D"]);
        // The longest first, it joins the end.
        assert_eq!(on_c(QueueOrder::default(), none(), 100), ["D", "N", "A"]);
        // One you answered whose turn ended again since is the latest; one still as you left it isn't.
        assert_eq!(on_c(stack(), HashMap::from([("N".to_string(), 40)]), 100), ["N", "A", "D"]);
        assert_eq!(on_c(stack(), HashMap::from([("N".to_string(), 150)]), 100), ["A", "D"]);
        // A todo come due since goes by its day, so it comes round as it did.
        let due = vec![place("A", Waits::Needs, 10), place("C", Waits::Unread, 30), place("T", Waits::Due, 150)];
        assert_eq!(super::left_after(due, "C".into(), none(), None, Some(100), stack(), vec![]), ["A", "T"]);
    }

    #[test]
    fn the_latest_first_doesnt_come_back_to_one_you_went_past_for_what_came_since() {
        // On mid, gone on to from top, New comes: it's next, then on past mid to old, and round to
        // the ones gone on from, the first of them first.
        let turn = |key: &str, since: i64| place(key, Waits::Unread, since);
        let went = |key: &str, since: i64, at: i64| QueuePassed { key: key.into(), since, at };
        let now = vec![turn("old", 10), turn("mid", 20), turn("top", 30), turn("New", 150)];
        let from = |places: Vec<QueuePlace>, key: &str, came: i64, order: QueueOrder, passed: Vec<QueuePassed>| super::left_after(places, key.into(), none(), None, Some(came), order, passed);
        assert_eq!(from(now.clone(), "mid", 110, stack(), vec![went("top", 30, 100)]), ["New", "old", "top"]);
        let past = vec![went("top", 30, 100), went("mid", 20, 160)];
        assert_eq!(from(now.clone(), "New", 160, stack(), past.clone()), ["old", "top", "mid"]);
        // Gone on from again, it's the last to come round.
        assert_eq!(from(now.clone(), "New", 160, stack(), [past.clone(), vec![went("top", 30, 170)]].concat()), ["old", "mid", "top"]);
        // One that waits on you anew, or is moved to the top, isn't one you went past.
        let anew = vec![turn("old", 10), turn("mid", 170), turn("top", 30), turn("New", 150)];
        assert_eq!(from(anew, "New", 160, stack(), past.clone()), ["mid", "old", "top"]);
        let up = vec![turn("old", 10), raised("mid", Waits::Unread, 20, 170, false), turn("top", 30), turn("New", 150)];
        assert_eq!(from(up, "New", 160, stack(), past.clone()), ["mid", "old", "top"]);
        // Gone on from twice, the later says how it waited; back past that, the earlier does, and it
        // waits anew since, so it's ahead of the ones gone on from.
        let twice = vec![went("top", 30, 100), went("mid", 20, 160), went("mid", 170, 180)];
        let again = vec![turn("old", 10), turn("mid", 170), turn("top", 30), turn("New", 150)];
        assert_eq!(from(again.clone(), "New", 190, stack(), twice.clone()), ["old", "top", "mid"]);
        assert_eq!(from(again, "New", 190, stack(), twice[..2].to_vec()), ["old", "mid", "top"]);
        // The longest first, what comes joins the end, so the order alone says where you've been.
        assert_eq!(from(now, "New", 160, QueueOrder::default(), past), ["old", "mid", "top"]);
    }

    #[test]
    fn reviews_that_go_first_are_headed_apart_only_where_another_kind_comes_between() {
        let first = QueuePlace { first: true, ..place("first", Waits::Reviews, 9) };
        let groups = |places: &[QueuePlace]| queue_sections(places.to_vec()).into_iter().map(|s| (s.group, s.indices)).collect::<Vec<_>>();
        let (needs, review) = (place("needs", Waits::Needs, 1), place("review", Waits::Reviews, 2));
        // Listed as the swipe goes through them.
        assert_eq!(groups(&[first.clone(), needs.clone(), review.clone()]), [(QuickGroup::FirstReviews, vec![0]), (QuickGroup::NeedsYou, vec![1]), (QuickGroup::Reviews, vec![2])]);
        assert_eq!(groups(&[first.clone(), review.clone(), needs.clone()]), [(QuickGroup::Reviews, vec![0, 1]), (QuickGroup::NeedsYou, vec![2])]);
        assert_eq!(groups(&[first, needs]), [(QuickGroup::Reviews, vec![0]), (QuickGroup::NeedsYou, vec![1])]);
        assert_eq!(groups(&[review]), [(QuickGroup::Reviews, vec![0])]);
    }

    #[test]
    fn a_kind_a_mac_left_out_of_its_queue_doesnt_wait_on_you_but_a_session_always_does() {
        let left = settings(&["merges"]);
        let waits: Vec<bool> = Waits::ALL.iter().map(|w| w.waits_on(Some(&left))).collect();
        assert_eq!(waits, [true, false, true, false, true]);
        // One from before it said has what it tells of.
        assert!(Waits::ALL.iter().all(|w| w.waits_on(None)));
    }

    #[test]
    fn goes_to_what_was_moved_to_the_top_first_whatever_it_waits_as() {
        let mut places = waiting();
        places.push(raised("mine", Waits::Unread, 90, 500, false));
        places.push(raised("older", Waits::Unread, 95, 400, false));
        places.push(raised("agent", Waits::Needs, 5, 900, true));
        // Yours before an agent's, however late that was and whatever it waits as, the latest first.
        assert_eq!(after(places, ""), ["mine", "older", "agent", "A", "B", "C", "D"]);
    }

    #[test]
    fn keeps_what_was_dealt_with_by_its_wait_when_it_is_moved_up() {
        let mut places = waiting();
        places.push(raised("up", Waits::Unread, 30, 500, false));
        let handled = HashMap::from([("up".to_string(), 30)]);
        assert_eq!(left_after(places, "".into(), handled, None, None), ["A", "B", "C", "D"]);
    }

    #[test]
    fn goes_next_to_one_moved_up_since_you_came_and_round_to_one_moved_up_before() {
        // On D, the last of them, which you came to at 100: round to the top, which is one moved
        // up before that, as it would be without `came`.
        let mut places = waiting();
        places.push(raised("before", Waits::Unread, 60, 50, false));
        assert_eq!(left_after(places.clone(), "D".into(), none(), None, Some(100)), ["before", "A", "B", "C"]);
        // Moved up since: those go first, yours ahead of an agent's, before the rest of the queue.
        places.push(raised("since", Waits::Unread, 70, 200, false));
        places.push(raised("agent", Waits::Unread, 80, 300, true));
        assert_eq!(left_after(places.clone(), "C".into(), none(), None, Some(100)), ["since", "agent", "D", "before", "A", "B"]);
        // Nothing moved since you came: it comes round as any you went on from does.
        assert_eq!(left_after(places, "C".into(), none(), None, Some(1_000)), ["D", "since", "before", "agent", "A", "B"]);
    }

    /// One already ahead of the rest that comes to wait hasn't been passed either (queue.ts
    /// `leftAfter`): urgent work was marked long before its turn ended.
    #[test]
    fn goes_next_to_urgent_work_that_came_to_wait_since_you_came() {
        let urgent = |key: &str, since: i64| QueuePlace { raised: Some(Raised::moved(1, true).as_a(crate::RaisedAs::Urgent)), ..place(key, Waits::Unread, since) };
        let mut places = waiting();
        places.push(urgent("passed", 60));
        places.push(urgent("since", 150));
        assert_eq!(left_after(places, "C".into(), none(), None, Some(100)), ["since", "D", "passed", "A", "B"]);
    }

    #[test]
    fn an_open_ask_of_its_bots_keeps_a_session_in_the_queue_whatever_else_you_did_there() {
        // It began its turn at 100, its bot asked at 200, and it waits since either: the ask's time, or once
        // the turn went quiet, its own.
        for (dealt, waits) in [(100, 200), (200, 100), (200, 200), (300, 100)] {
            let handled = |bot_asks: bool, was: Option<i64>| HashMap::from([("bot".to_string(), dealt_since(dealt, was, bot_asks))]);
            let left = |handled: HashMap<String, i64>| left_after(vec![place("bot", Waits::Needs, waits)], String::new(), handled, None, None);
            assert_eq!(left(handled(true, Some(250))), ["bot"], "{dealt} {waits}");
            // With none open, it's dealt with until it waits anew.
            assert_eq!(left(handled(false, None)).is_empty(), waits <= dealt, "{dealt} {waits}");
        }
        assert_eq!((dealt_since(100, Some(250), false), dealt_since(300, Some(250), false)), (250, 300));
    }

    #[test]
    fn what_you_settle_goes_on_unless_there_is_more_to_do_there() {
        for how in [Settled::Allowed, Settled::Answered, Settled::BotAsk] {
            assert!(settling_goes_on(how, false, 0, false), "{how:?}");
            assert!(!settling_goes_on(how, true, 0, false), "{how:?}: another message held for it, say");
            assert!(!settling_goes_on(how, false, 1, false), "{how:?}: its bot asks more");
            assert!(!settling_goes_on(how, false, 0, true), "{how:?}: you're writing to it");
        }
        assert!(!settling_goes_on(Settled::Denied, false, 0, false));
        assert!(!settling_goes_on(Settled::MoveAllowed, false, 0, false), "its page follows it");
    }

    #[test]
    fn what_you_answered_is_known_by_another_id_until_the_session_goes_on() {
        use codealong_peer::api;
        let q = |text: &str| api::Question { question: text.into(), header: None, options: vec![], multi_select: false, form: None };
        let asks = |id: &str, text: &str| crate::pending_of(api::Pending { id: id.into(), label: format!("Asks you \u{b7} {text}"), questions: vec![q(text)], ..Default::default() }, false, true, &|_| None);
        let call = |id: &str, label: &str, input: &str| crate::pending_of(api::Pending { id: id.into(), label: label.into(), input: Some(input.into()), ..Default::default() }, false, true, &|_| None);
        let closing = |was: &Pending, now: Pending, after: i64| prompt_closing(AnsweredPrompt { prompt: was.clone(), at: 1_000 }, now, 1_000 + after);
        // The hook's, then the job's own of the same questions, for a moment.
        let was = asks("ask-1", "Which kettle?");
        assert!(closing(&was, was.clone(), 60_000), "by its own id, however late");
        assert!(closing(&was, asks("job-asks:9", "Which kettle?"), 200));
        assert!(!closing(&was, asks("job-asks:9", "Which kettle?"), CLOSING), "it asks that again");
        // Another the hook hands over, though it asks the same.
        assert!(!closing(&was, asks("ask-2", "Which kettle?"), 200));
        assert!(!closing(&was, asks("job-asks:9", "Which lamp?"), 200));
        // A form's id used again by another connection.
        let form = |instance: i64| Pending { instance: Some(instance), ..asks("form-1", "Which kettle?") };
        assert!(closing(&form(1), form(1), 200) && !closing(&form(1), form(2), 200));
        // A call, then the record's own of it; one beside it with as short a label is another.
        let was = call("ask-1", "Bash \u{b7} `make`", "make\n# one");
        assert!(closing(&was, call("toolu_1", "Bash \u{b7} `make`", "make\n# one"), 200));
        assert!(!closing(&was, call("toolu_2", "Bash \u{b7} `make`", "make\n# two"), 200));
        // The next message held can be from the same session.
        let held = |id: &str| crate::pending_of(api::Pending { id: id.into(), label: "Message from kestrel".into(), message: true, ..Default::default() }, false, true, &|_| None);
        assert!(!closing(&held("held-1"), held("held-2"), 200));
    }
}
