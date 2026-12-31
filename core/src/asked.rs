//! What a PR asks you (the main repo's board/asked.rs, prAsked.ts and PrAsked.tsx, since 0.66): the
//! questions its description or its discussion has for you, with the answers the agent that reviewed
//! it suggests, over the PR's box. A bot of yours that asks you about the PR goes first, in its own
//! card; then a teammate's agent that sent you a card about it (`codealong team ask --file`, since
//! 0.68). Your picks make one reply, shown as it will be posted: posted as a comment, or going with a
//! verdict as its text. Each Mac says what asks you as its own windows have it
//! (`PrCard::asked`), less what you put away there.

use codealong_peer::client::Device;
use codealong_peer::feed::{remote_key, Replica};
use codealong_peer::pr::{self, PrCard};

use crate::bots::{BotAskOver, BotAskQuestion, BotAskView, BotChoice};
use crate::{ChoicePreview, Core, CoreError, Feeds, PrRow};

/// How a kept feed has to have been read here to have what a PR asks you (`PrCard::asked`).
const ASKED_READS: u32 = 64;
/// The first release that says it: one from before says nothing either way, so its silence isn't that a
/// PR asks you nothing.
const ASKED_SINCE: (u32, u32, u32) = (0, 67, 0);

/// What a PR asks you, and by whom.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrAsked {
    /// Its rows' words for it, in place of where the PR stands: "Answers ready", "Ops asks you",
    /// "2 questions" from a teammate's agent, or "Answers coming" while a bot has the questions to put
    /// to you.
    pub words: String,
    /// "#12 asks you 2 questions", "Sam’s agent asks you 2 questions".
    pub title: String,
    /// The teammate's agent that asks, where the questions are its card's and not the reviewer's.
    pub from: Option<PrAskedBy>,
    /// It's yours to answer now: not while a bot has a while to ask you first.
    pub yours: bool,
    /// The reviewer's questions, or a teammate's agent's, as a bot's ask has them, so one card's draft
    /// and choices serve all; none where a bot asks.
    pub card: Option<BotAskView>,
    /// What each of `card`'s questions comes to, in their order.
    pub answers: Vec<PrAskedAnswers>,
    /// Who suggests them: "Codex". None where a teammate's agent asks, whose own they are.
    pub agent: Option<String>,
    /// The bot of yours that asks you about it, by its key here, in place of `card`
    /// (`Core::pr_bot_ask`).
    pub bot: Option<String>,
    /// That a bot of yours has them to put to you, in a sentence, with them as they came a tap away.
    pub preparing: Option<String>,
    /// The Macs of your account that ask these, the reviewer's or that agent's card, each of which is
    /// told once they're answered or put away.
    pub on: Vec<PrAskedOn>,
    /// A verdict given in the box answers them too: the Mac it goes from isn't signed in to GitHub as
    /// another account, whose words wouldn't be yours, and has the teammate's agent's card where one
    /// asks, since that agent hears of it from there.
    pub rides: bool,
}

/// A teammate's agent that asks you about a PR (`pr::PrAsked::from`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrAskedBy {
    /// Its message: asked anew in the same words, it's another.
    pub id: String,
    /// "Sam’s agent".
    pub name: String,
    /// What it says over its questions, in Markdown.
    pub text: Option<String>,
    /// The day it needs the answers by, `YYYY-MM-DD`.
    pub by: Option<String>,
}

/// A Mac that says a PR asks you something.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrAskedOn {
    /// Its key (`DeviceRow::key`).
    pub mac: String,
    /// The PR as that Mac names it, which can be by its repo's name from before a rename, and is how it
    /// keeps what you answered.
    pub pr: String,
}

/// Your answer to one of the questions as it stands: words of your own go before a choice.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrGiven {
    pub question: String,
    pub pick: Option<String>,
    pub words: String,
}

/// Why the questions can't be answered, or put away, from here now, in a sentence each; none where they
/// can.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrAskedCannot {
    pub post: Option<String>,
    pub dismiss: Option<String>,
}

/// The answers suggested to one question.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PrAskedAnswers {
    /// What each choice says on the PR as your reply, in the choices' order.
    pub replies: Vec<String>,
    /// What names it in a reply to several.
    pub header: Option<String>,
    /// What the reviewer couldn't check that the answer rests on.
    pub unchecked: Option<String>,
}

fn questions(n: usize) -> String {
    if n == 1 { "1 question".into() } else { format!("{n} questions") }
}

/// Whether something a bot's ask is about is the PR known by `keys` (lower case): by its link, or as
/// `owner/name#12`.
fn names(about: &str, keys: &[String]) -> bool {
    let it = about.trim();
    let link = crate::quick::pr_key(it, it).to_lowercase();
    keys.iter().any(|k| *k == link)
}

/// Whether a Mac's name for who asks is a teammate's agent's (`TeamAsk::asker`), and not the agent's that
/// reviewed the PR ("Codex", "Claude Code, opus").
fn a_teammates(name: &str) -> bool {
    name.ends_with("\u{2019}s agent") || name.ends_with("\u{2019}s bot")
}

/// What a Mac lists of a PR, for what it says the PR asks.
pub(crate) struct Listed<'a> {
    pub mac: &'a Device,
    pub replica: &'a Replica,
    pub card: &'a PrCard,
}

impl Listed<'_> {
    /// Its Mac is here, and says whether the PR asks you anything.
    fn says(&self) -> bool {
        self.mac.online && self.replica.reads >= ASKED_READS && (self.card.asked.is_some() || crate::builds_since(&self.mac.app, ASKED_SINCE))
    }

    /// What it asks here. None where the bot said to ask has no card about it yet, its Mac's bots being
    /// behind its PRs.
    fn asked(&self, keys: &[String]) -> Option<&pr::PrAsked> {
        let a = self.card.asked.as_ref()?;
        // Kept by a phone from before it read whose card it is, a teammate's agent's looks like the
        // reviewer's, whose answer that agent would never hear of: it waits for its Mac to send it whole.
        if a.from.is_none() && a.agent.as_deref().is_some_and(a_teammates) {
            return None;
        }
        match a.bot.as_ref().filter(|b| !b.preparing) {
            Some(b) => self.bot_asks(&b.id, keys).then_some(a),
            None => (!a.questions.is_empty()).then_some(a),
        }
    }

    fn bot_asks(&self, id: &str, keys: &[String]) -> bool {
        self.replica.bots.iter().find(|b| b.id == id).is_some_and(|b| crate::bots::asks_of(b).iter().any(|a| a.about.iter().any(|x| names(x, keys))))
    }
}

/// What a PR asks you, of the Macs of your account that list it (`on`, the one it's asked of first): a
/// bot's card on any of them, else a teammate's agent's, else its reviewer's questions as the first
/// says them (board/asked.rs). One that's away
/// has it as it was, so it's asked only where none that's here says. `from`: the Mac its verdicts go
/// from (`PrRow::device`).
pub(crate) fn asked_of(number: u64, keys: &[String], from: &str, on: &[Listed]) -> Option<PrAsked> {
    let lists = on.iter().any(|l| l.mac.key == from);
    let here: Vec<&Listed> = on.iter().filter(|l| l.says()).collect();
    let on: Vec<&Listed> = if here.is_empty() { on.iter().collect() } else { here };
    let asks: Vec<(&Listed, &pr::PrAsked)> = on.iter().filter_map(|l| Some((*l, l.asked(keys)?))).collect();
    let by_bot = asks.iter().find(|(_, a)| a.bot.as_ref().is_some_and(|b| !b.preparing));
    let (says, a) = by_bot.or(asks.iter().find(|(_, a)| a.from.is_some())).or(asks.first())?;
    // Only the Macs that ask the same: one that has another card, or the reviewer's questions, would
    // take these for its own, and post an answer that agent never hears of.
    let same = |b: &pr::PrAsked| b.from.as_ref().map(|f| &f.id) == a.from.as_ref().map(|f| &f.id);
    let on: Vec<PrAskedOn> = asks.iter().filter(|(_, b)| !b.questions.is_empty() && same(b)).map(|(l, _)| PrAskedOn { mac: l.mac.key.clone(), pr: l.card.key.clone() }).collect();
    let by = a.from.as_ref().map(|f| PrAskedBy { id: f.id.clone(), name: f.name.clone(), text: f.text.clone().filter(|t| !t.trim().is_empty()), by: f.by.clone() });
    let rides = lists && (by.is_none() || on.iter().any(|o| o.mac == from));
    let title = format!("{} asks you {}", by.as_ref().map_or_else(|| format!("#{number}"), |b| b.name.clone()), questions(a.count));
    if let Some(b) = a.bot.as_ref().filter(|b| !b.preparing) {
        return Some(PrAsked { words: format!("{} asks you", b.name), title, from: None, yours: true, card: None, answers: Vec::new(), agent: None, bot: Some(remote_key(&says.mac.short, &b.id)), preparing: None, on, rides });
    }
    let has = a.bot.as_ref().map(|b| b.name.clone());
    Some(PrAsked {
        words: if has.is_some() { "Answers coming".into() } else if by.is_some() { questions(a.count) } else { "Answers ready".into() },
        yours: has.is_none(),
        card: Some(card(&title, a)),
        answers: a
            .questions
            .iter()
            .map(|q| PrAskedAnswers {
                replies: q.replies.clone(),
                header: q.question.header.clone().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()),
                unchecked: q.unchecked.clone().filter(|u| !u.trim().is_empty()),
            })
            .collect(),
        // A Mac puts that agent's name here too, for a phone from before it said who asks.
        agent: a.agent.clone().filter(|_| by.is_none()),
        from: by,
        bot: None,
        preparing: has.map(|bot| format!("{title}. {bot} is getting answers ready.")),
        title,
        on,
        rides,
    })
}

fn card(title: &str, a: &pr::PrAsked) -> BotAskView {
    BotAskView {
        key: "asked".into(),
        at: a.at,
        title: None,
        text: String::new(),
        questions: a
            .questions
            .iter()
            .map(|q| BotAskQuestion {
                question: q.question.question.clone(),
                header: q.question.header.clone().filter(|h| !h.trim().is_empty()),
                options: q.question.options.iter().map(|o| BotChoice { label: o.label.clone(), description: crate::choice_says(o), preview: ChoicePreview::of(o), recommended: o.recommended, files: Vec::new() }).collect(),
                multi_select: q.question.multi_select,
            })
            .collect(),
        about: String::new(),
        headline: title.into(),
        merge: None,
        archive: None,
        files: Vec::new(),
    }
}

/// Your answers as one comment on the PR (prAsked.ts `askedReply`): the reply alone to one question,
/// else a list, each under the name of its question. None until every question has an answer: a choice a
/// later review no longer offers is none, as the Mac drops it (QuestionList.tsx `stillOffered`).
#[uniffi::export]
pub fn pr_asked_reply(asked: PrAsked, given: Vec<PrGiven>) -> Option<String> {
    let card = asked.card?;
    let said: Vec<(Option<&String>, String)> = card
        .questions
        .iter()
        .zip(&asked.answers)
        .map(|(q, a)| {
            let g = given.iter().find(|g| g.question == q.question)?;
            // Words of your own say themselves; a choice says what its reviewer wrote for it.
            let words = g.words.trim();
            let reply = if words.is_empty() {
                let at = q.options.iter().position(|o| Some(&o.label) == g.pick.as_ref())?;
                a.replies.get(at).map(|r| r.trim()).filter(|r| !r.is_empty()).unwrap_or(&q.options[at].label)
            } else {
                words
            };
            Some((a.header.as_ref(), reply.to_string()))
        })
        .collect::<Option<_>>()?;
    match said.as_slice() {
        [] => None,
        [(_, reply)] => Some(reply.clone()),
        _ => Some(said.iter().map(|(header, reply)| format!("- {}{}", header.map(|h| format!("**{h}:** ")).unwrap_or_default(), indented(reply))).collect::<Vec<_>>().join("\n")),
    }
}

/// How its Mac begins what it says when your comment went up and putting the questions away didn't (the
/// main repo's pranswers.rs `answer`).
const IS_ON_THE_PR: &str = "Your answer is on the PR";

/// What posting your answers came to: a Mac that says they're on the PR and that something went wrong
/// after has posted them, and asked again it would post them twice.
fn posted(said: Result<(), String>) -> Result<Option<String>, String> {
    match said {
        Ok(()) => Ok(None),
        Err(e) if e.starts_with(IS_ON_THE_PR) => Ok(Some(e)),
        Err(e) => Err(e),
    }
}

/// The Macs left to tell that the questions are answered, once `from` has posted them as `key`: the rest,
/// and that one too where it knows the PR by another name, which is the one it keeps them under.
fn told_after(on: Vec<PrAskedOn>, from: &PrAskedOn, key: &str) -> Vec<PrAskedOn> {
    on.into_iter().filter(|o| o.mac != from.mac || !o.pr.eq_ignore_ascii_case(key)).collect()
}

/// The Macs of those that ask (`on`) that can be told from here, the one the PR is asked of (`first`)
/// ahead of the rest; or why none can, by the first. Answering acts as you on GitHub, so it needs remote
/// control there (`control`); putting them away only changes what's shown.
fn through<'a>(on: &'a [PrAskedOn], first: &str, macs: &[Device], takes: &dyn Fn(&str) -> bool, control: bool) -> Result<Vec<&'a PrAskedOn>, String> {
    let why = |a: &PrAskedOn| match macs.iter().find(|d| d.key == a.mac) {
        None => Some("Its Mac isn't linked any more".to_string()),
        Some(d) if !d.online => Some(format!("{} isn't connected", d.name)),
        Some(d) if !takes(&d.key) => Some(format!("Update Codealong on {} to answer from here", d.name)),
        Some(d) if control && !d.remote_control => Some(format!("Remote control is off on {}", d.name)),
        Some(_) => None,
    };
    let mut order: Vec<&PrAskedOn> = on.iter().collect();
    order.sort_by_key(|a| a.mac != first);
    let able: Vec<&PrAskedOn> = order.iter().copied().filter(|a| why(a).is_none()).collect();
    if !able.is_empty() {
        return Ok(able);
    }
    Err(order.first().and_then(|a| why(a)).unwrap_or_else(|| "None of your Macs asks that any more".into()))
}

/// What follows its first line kept in the list's item, blank lines as they are.
fn indented(reply: &str) -> String {
    reply.lines().enumerate().map(|(i, l)| if i == 0 || l.is_empty() { l.to_string() } else { format!("  {l}") }).collect::<Vec<_>>().join("\n")
}

/// What goes on the PR with a verdict: your answers to what it asks, then what's written.
#[uniffi::export]
pub fn pr_answers_with(reply: Option<String>, written: String) -> String {
    [reply.unwrap_or_default(), written.trim().to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// The asks about the PR of the bot that asks you about it, for over its box: those alone, and none
/// saying which PR, which is the one shown.
pub(crate) fn bot_ask(feeds: &Feeds, pr: &PrRow) -> Option<BotAskOver> {
    let key = pr.asked.as_ref()?.bot.clone()?;
    let (short, id) = codealong_peer::feed::split_remote(&key)?;
    let (_, replica) = feeds.iter().find(|(d, _)| d.short == short)?;
    let about: Vec<String> = crate::bots::asks_of(replica.bots.iter().find(|b| b.id == id)?).iter().filter(|a| a.about.iter().any(|x| names(x, &pr.known_as))).map(|a| a.target_key()).collect();
    let mut over = crate::bots::ask_over(feeds, &key, id, None, &[])?;
    over.asks.retain(|a| about.contains(&a.key));
    for a in &mut over.asks {
        a.about = a.about.split(' ').filter(|x| !names(x, &pr.known_as)).collect::<Vec<_>>().join(" ");
    }
    (!over.asks.is_empty()).then_some(over)
}

#[uniffi::export]
impl Core {
    /// The asks about `pr` of the bot that asks you about it (`PrAsked::bot`), answered over the PR's
    /// box as over its own.
    pub fn pr_bot_ask(&self, pr: PrRow) -> Option<BotAskOver> {
        self.client.with_feeds(|feeds| bot_ask(feeds, &pr))
    }

    /// Why what `pr` asks you can't be answered or put away from here now, where it can't.
    pub fn pr_asked_cannot(&self, pr: PrRow) -> PrAskedCannot {
        PrAskedCannot { post: self.asked_through(&pr, true).err(), dismiss: self.asked_through(&pr, false).err() }
    }

    /// Posts `text`, your answers to `questions` that `pr` asks you, as your comment on it, from one of the
    /// Macs of your account that ask them, and puts them away on each. Says what went wrong once your
    /// comment was on the PR, where something did: it's answered all the same.
    pub fn answer_pr(&self, pr: PrRow, questions: Vec<String>, text: String) -> Result<Option<String>, CoreError> {
        let from = self.asked_through(&pr, true).map_err(CoreError::Failed)?.remove(0);
        // By its name on GitHub now: another repo can have taken the one a Mac still knows it by.
        let said = posted(self.client.pr_answer(&from.mac, &pr.key, &questions, &text)).map_err(CoreError::Failed)?;
        for on in told_after(self.asked_through(&pr, false).unwrap_or_default(), &from, &pr.key) {
            // Not said when it can't be: your comment answers them there too, once GitHub is read.
            let _ = self.client.pr_questions_away(&on.mac, &on.pr, &questions);
        }
        Ok(said)
    }

    /// Puts `questions` that `pr` asks you away on every Mac that asks them, without a word on the PR.
    pub fn put_pr_questions_away(&self, pr: PrRow, questions: Vec<String>) -> Result<(), CoreError> {
        let mut went = Ok(());
        let mut told = false;
        for on in self.asked_through(&pr, false).map_err(CoreError::Failed)? {
            match self.client.pr_questions_away(&on.mac, &on.pr, &questions) {
                Ok(()) => told = true,
                Err(e) => went = Err(CoreError::Failed(e)),
            }
        }
        // One that still asks them is put right by hand there: gone from the first, they're gone here.
        if told { Ok(()) } else { went }
    }
}

impl Core {
    fn asked_through(&self, pr: &PrRow, control: bool) -> Result<Vec<PrAskedOn>, String> {
        let on = pr.asked.as_ref().map(|a| a.on.as_slice()).unwrap_or_default();
        through(on, &pr.device, &self.client.devices(), &|mac| self.client.takes_asks(mac), control).map(|on| on.into_iter().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::api::{Choice, Question};
    use codealong_peer::bots::{BotAsk, BotCard};
    use codealong_peer::pr::{AskingBot, PrQuestion};

    const URL: &str = "https://github.com/northwind/web/pull/12";

    fn question(text: &str, header: Option<&str>, choices: &[(&str, &str)]) -> PrQuestion {
        let options = choices.iter().enumerate().map(|(i, (label, _))| Choice { label: (*label).into(), description: None, recommended: i == 0, preview: None }).collect();
        PrQuestion { question: Question { question: text.into(), header: header.map(String::from), options, multi_select: false, form: None }, replies: choices.iter().map(|(_, r)| (*r).to_string()).collect(), unchecked: Some("The queue's own limit".into()), since: 1 }
    }

    fn asks(questions: Vec<PrQuestion>, bot: Option<(&str, bool)>) -> pr::PrAsked {
        pr::PrAsked { count: questions.len().max(1), at: 5, questions, agent: Some("Codex".into()), session: None, from: None, bot: bot.map(|(id, preparing)| AskingBot { id: id.into(), name: "Ops".into(), preparing }) }
    }

    fn retries() -> PrQuestion {
        question("Five retries?", Some("Retries"), &[("Five", "Five retries is right."), ("Three", "Make it three.\n\nFive hides an outage.")])
    }

    /// A Mac that lists the PR and says it asks `asked`, with a bot that asks about `about`.
    fn mac(short: &str, online: bool, asked: Option<pr::PrAsked>, about: Option<&str>) -> (Device, Replica) {
        let device = Device { key: format!("{short}-key"), short: short.into(), name: short.into(), online, since: None, last_seen: None, remote_control: true, app: "0.67.0".into(), loading: false, linked_back: true };
        let mut card = crate::quick::tests::card_with(serde_json::json!({ "key": "northwind/web#12", "repo": "northwind/web", "number": 12, "url": URL, "state": "open", "checks": { "passed": 0, "failed": 1, "pending": 0, "skipped": 0, "failing": [] } }));
        card.asked = asked;
        let ask = |about: &str| BotAsk { id: format!("ask {about}"), at: 3, question: "Ship it?".into(), about: vec![about.into(), "https://northwind.example/plan".into()], ..Default::default() };
        let bots = about.map(|a| BotCard { id: "b-1".into(), slug: "ops".into(), name: "Ops".into(), asks: vec![ask(a), ask("northwind/web#120")], ..Default::default() }).into_iter().collect();
        (device, Replica { prs: vec![card], reads: ASKED_READS, bots, ..Default::default() })
    }

    fn on(short: &str) -> PrAskedOn {
        PrAskedOn { mac: format!("{short}-key"), pr: "northwind/web#12".into() }
    }

    fn row(macs: &[(Device, Replica)]) -> PrRow {
        let feeds: Vec<(Device, &Replica)> = macs.iter().map(|(d, r)| (d.clone(), r)).collect();
        crate::quick::all_prs(&feeds, &crate::github::You::default()).remove(0)
    }

    #[test]
    fn a_reviewers_questions_are_yours_to_answer_and_your_picks_make_one_reply() {
        let p = row(&[mac("m1", true, Some(asks(vec![retries()], None)), None)]);
        let a = p.asked.clone().unwrap();
        assert_eq!((a.words.as_str(), a.title.as_str(), a.yours, a.agent.as_deref(), a.on.as_slice()), ("Answers ready", "#12 asks you 1 question", true, Some("Codex"), [on("m1")].as_slice()));
        assert_eq!((p.standing.kind.clone(), p.standing.words.as_str()), (crate::quick::PrStandingKind::Asked { yours: true }, "Answers ready"));
        let card = a.card.clone().unwrap();
        assert_eq!(card.questions[0].options.iter().map(|o| (o.label.as_str(), o.recommended)).collect::<Vec<_>>(), [("Five", true), ("Three", false)]);
        assert_eq!(a.answers[0].unchecked.as_deref(), Some("The queue's own limit"));
        let given = |q: &str, pick: Option<&str>, words: &str| PrGiven { question: q.into(), pick: pick.map(String::from), words: words.into() };
        let pick = |q: &str, a: &str| given(q, Some(a), "");
        assert_eq!(pr_asked_reply(a.clone(), vec![pick("Five retries?", "Five")]).as_deref(), Some("Five retries is right."));
        // Your own words are said as you wrote them, a choice's label among them, whatever's picked.
        assert_eq!(pr_asked_reply(a.clone(), vec![given("Five retries?", Some("Three"), " Four, then. ")]).as_deref(), Some("Four, then."));
        assert_eq!(pr_asked_reply(a.clone(), vec![given("Five retries?", None, "Five")]).as_deref(), Some("Five"));
        // Nothing yet, or what a later review no longer offers, is no answer.
        assert_eq!(pr_asked_reply(a.clone(), vec![given("Five retries?", None, " ")]), None);
        assert_eq!(pr_asked_reply(a, vec![pick("Five retries?", "Seven")]), None);
        // Several are a list, each by its name, and none until all have an answer.
        let two = row(&[mac("m1", true, Some(asks(vec![retries(), question("Ship today?", None, &[("Yes", "Ship it today.")])], None)), None)]).asked.unwrap();
        assert_eq!(pr_asked_reply(two.clone(), vec![pick("Five retries?", "Three")]), None);
        assert_eq!(pr_asked_reply(two, vec![pick("Ship today?", "Yes"), pick("Five retries?", "Three")]).as_deref(), Some("- **Retries:** Make it three.\n\n  Five hides an outage.\n- Ship it today."));
        // It goes ahead of what's written with a verdict.
        assert_eq!(pr_answers_with(Some("Five.".into()), " Nice work. ".into()), "Five.\n\nNice work.");
        assert_eq!((pr_answers_with(None, " ".into()), pr_answers_with(Some("Five.".into()), String::new())), (String::new(), "Five.".to_string()));
    }

    #[test]
    fn a_bots_card_about_the_pr_goes_first_and_shows_only_what_is_about_it() {
        let macs = [mac("m1", true, Some(asks(vec![retries()], None)), None), mac("m2", true, Some(asks(vec![], Some(("b-1", false)))), Some(URL))];
        let p = row(&macs);
        let a = p.asked.clone().unwrap();
        assert_eq!((a.words.as_str(), a.bot.as_deref(), a.card.is_none(), a.on.as_slice()), ("Ops asks you", Some("@m2:b-1"), true, [on("m1")].as_slice()));
        let feeds: Vec<(Device, &Replica)> = macs.iter().map(|(d, r)| (d.clone(), r)).collect();
        let over = bot_ask(&feeds, &p).unwrap();
        assert_eq!((over.name.as_str(), over.asks.iter().map(|a| (a.key.as_str(), a.about.as_str())).collect::<Vec<_>>()), ("Ops", vec![(format!("ask {URL}").as_str(), "https://northwind.example/plan")]));
        // Its Mac's bots behind its PRs, there's no card to show, so the reviewer's still do.
        let behind = [macs[0].clone(), mac("m2", true, Some(asks(vec![], Some(("b-1", false)))), None)];
        assert_eq!(row(&behind).asked.unwrap().words, "Answers ready");
        // One that has them to ask yet isn't yours to answer, though the reviewer's are a tap away.
        let mut waits = [mac("m1", true, Some(asks(vec![retries()], Some(("b-1", true)))), None)];
        let p = row(&waits);
        assert_eq!(p.standing.kind, crate::quick::PrStandingKind::Failing, "what's wrong comes before what isn't yours to answer yet");
        let a = p.asked.unwrap();
        assert_eq!((a.words.as_str(), a.yours, a.preparing.as_deref(), a.card.is_some()), ("Answers coming", false, Some("#12 asks you 1 question. Ops is getting answers ready."), true));
        waits[0].1.prs[0].checks.failed = 0;
        assert_eq!(row(&waits).standing.kind, crate::quick::PrStandingKind::Asked { yours: false });
    }

    /// A teammate's agent's card says who asks and by when, before what the reviewer found and after a
    /// bot's own, and only the Macs that have it answer it: that agent hears of it from there.
    #[test]
    fn a_teammates_agents_card_goes_before_the_reviewers_and_is_answered_where_it_came() {
        let card = |bot: Option<(&str, bool)>| {
            let from = pr::AskedBy { id: "m-1".into(), name: "Sam\u{2019}s agent".into(), project: "Northwind".into(), text: Some("Before the *release*.".into()), by: Some("2026-12-31".into()) };
            Some(pr::PrAsked { agent: Some("Sam\u{2019}s agent".into()), from: Some(from), ..asks(vec![retries(), question("Ship today?", None, &[("Yes", "Ship it.")])], bot) })
        };
        let a = row(&[mac("m1", true, Some(asks(vec![retries()], None)), None), mac("m2", true, card(None), None)]).asked.unwrap();
        assert_eq!((a.words.as_str(), a.title.as_str(), a.yours, a.agent.as_deref()), ("2 questions", "Sam\u{2019}s agent asks you 2 questions", true, None));
        assert_eq!(a.from.map(|f| (f.id, f.text.unwrap(), f.by.unwrap())), Some(("m-1".into(), "Before the *release*.".into(), "2026-12-31".into())));
        // The other Mac's reviewer asks one in the same words, which isn't the agent's to hear of; nor
        // does a verdict that goes from that Mac tell it.
        assert_eq!((a.on, a.rides), (vec![on("m2")], false));
        // On both, both are told, and a verdict answers it.
        let both = row(&[mac("m1", true, card(None), None), mac("m2", true, card(None), None)]).asked.unwrap();
        assert_eq!((both.on, both.rides), (vec![on("m1"), on("m2")], true));
        let waits = row(&[mac("m1", true, card(Some(("b-1", true))), None)]).asked.unwrap();
        assert_eq!((waits.words.as_str(), waits.preparing.as_deref()), ("Answers coming", Some("Sam\u{2019}s agent asks you 2 questions. Ops is getting answers ready.")));
        // Kept by a phone from before it read whose it is, it isn't taken for the reviewer's, here or
        // away: the reviewer's own on another Mac is.
        let unsaid = |name: &str| Some(pr::PrAsked { from: None, agent: Some(name.into()), ..card(None).unwrap() });
        for name in ["Sam\u{2019}s agent", "Ops, Sam\u{2019}s bot"] {
            assert_eq!(row(&[mac("m1", false, unsaid(name), None)]).asked, None);
            let a = row(&[mac("m1", true, unsaid(name), None), mac("m2", true, Some(asks(vec![retries()], None)), None)]).asked.unwrap();
            assert_eq!((a.words.as_str(), a.on), ("Answers ready", vec![on("m2")]));
        }
        // A bot of yours that asks you about it goes first.
        let bots = row(&[mac("m1", true, card(None), None), mac("m2", true, Some(asks(vec![], Some(("b-1", false)))), Some(URL))]).asked.unwrap();
        assert_eq!((bots.words.as_str(), bots.from), ("Ops asks you", None));
    }

    #[test]
    fn a_mac_thats_away_says_what_a_pr_asks_only_where_none_here_does() {
        let asking = || Some(asks(vec![retries()], None));
        assert_eq!(row(&[mac("m1", true, None, None), mac("m2", false, asking(), None)]).asked, None, "answered since");
        assert!(row(&[mac("m2", false, asking(), None)]).asked.is_some());
        // One from before it could, or kept from before this phone read it, says nothing either way.
        let mut older = mac("m1", true, None, None);
        older.0.app = "0.66.0".into();
        let mut kept = mac("m1", true, None, None);
        kept.1.reads = ASKED_READS - 1;
        for silent in [older, kept] {
            assert!(row(&[silent, mac("m2", false, asking(), None)]).asked.is_some());
        }
        // Closed, it asks nothing.
        let mut closed = mac("m1", true, asking(), None);
        closed.1.prs[0].state = codealong_peer::model::PrState::Closed;
        assert_eq!(row(&[closed]).asked, None);
    }

    #[test]
    fn each_mac_is_told_by_its_own_name_for_the_pr_and_only_one_of_your_account() {
        let asking = || Some(asks(vec![retries()], None));
        let mut renamed = mac("m2", true, asking(), None);
        renamed.1.prs[0].key = "northwind/old-web#12".into();
        let a = row(&[mac("m1", true, asking(), None), renamed]).asked.unwrap();
        assert_eq!(a.on, [on("m1"), PrAskedOn { mac: "m2-key".into(), pr: "northwind/old-web#12".into() }]);
        assert!(a.rides);
        // A verdict from a Mac signed in as another account wouldn't be your answer.
        let (d, r) = mac("m1", true, asking(), None);
        let listed = [Listed { mac: &d, replica: &r, card: &r.prs[0] }];
        assert!(!asked_of(12, &["northwind/web#12".to_string()], "work-key", &listed).unwrap().rides);

        // Posting needs remote control there, putting away doesn't, and either a Mac that's here and new
        // enough: the one the PR is asked of first.
        let macs = |f: &dyn Fn(&mut Device, &mut Device)| {
            let (mut one, mut two) = (mac("m1", true, None, None).0, mac("m2", true, None, None).0);
            f(&mut one, &mut two);
            [one, two]
        };
        let ask_on = [on("m1"), on("m2")];
        let to = |macs: &[Device], old: &str, control: bool| through(&ask_on, "m2-key", macs, &|m| m != old, control).map(|on| on.iter().map(|o| o.mac.clone()).collect::<Vec<_>>());
        let names = |n: &[&str]| Ok(n.iter().map(|n| format!("{n}-key")).collect::<Vec<_>>());
        assert_eq!(to(&macs(&|_, _| {}), "", true), names(&["m2", "m1"]));
        let off = macs(&|_, two| two.remote_control = false);
        assert_eq!((to(&off, "", true), to(&off, "", false)), (names(&["m1"]), names(&["m2", "m1"])));
        assert_eq!(to(&macs(&|one, _| one.online = false), "m2-key", true), Err("Update Codealong on m2 to answer from here".into()));
        assert_eq!(to(&macs(&|one, two| (one.remote_control, two.remote_control) = (false, false)), "", true), Err("Remote control is off on m2".into()));
        assert_eq!(to(&macs(&|one, two| (one.online, two.online) = (false, false)), "", false), Err("m2 isn't connected".into()));
    }

    #[test]
    fn answers_on_the_pr_are_posted_whatever_came_after() {
        assert_eq!(posted(Ok(())), Ok(None));
        let after = "Your answer is on the PR, but Codealong couldn't put the questions away: the disk is full".to_string();
        assert_eq!(posted(Err(after.clone())), Ok(Some(after)));
        assert_eq!(posted(Err("Your answer is on its way.".into())), Err("Your answer is on its way.".into()));
        // The one it went from keeps them by the name it had for the PR, where that's another.
        let old = PrAskedOn { mac: "m1-key".into(), pr: "northwind/old-web#12".into() };
        assert_eq!(told_after(vec![on("m1"), on("m2")], &on("m1"), "Northwind/web#12"), [on("m2")]);
        assert_eq!(told_after(vec![old.clone(), on("m2")], &old, "northwind/web#12"), [old, on("m2")]);
    }

    #[test]
    fn what_an_ask_is_about_names_the_pr_by_its_link_or_its_key() {
        let keys = ["northwind/web#12".to_string()];
        for it in [URL, "Northwind/Web#12", " https://github.com/Northwind/web/pull/12/files "] {
            assert!(names(it, &keys), "{it}");
        }
        assert!(!names("northwind/web#120", &keys) && !names("https://github.com/northwind/web/pull/1", &keys));
    }
}
