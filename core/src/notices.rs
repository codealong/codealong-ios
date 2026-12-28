//! This phone told by your Macs what asks you something there, by itself and with the app closed
//! (the main repo's phonepush.rs): each Mac sends through Apple's push service, and the app's
//! notification extension opens what it says (Shared/PushNotice.swift). Here is where each Mac is to
//! send, which it's told as it connects; which of the ones up are over; and what a Focus that narrows
//! Queue to some projects lets through.

use codealong_peer::api::params;
use codealong_peer::client::{Client, Device};
use codealong_peer::feed::{remote_key, split_remote};

use crate::{fed_since_connected, md, session_rows_with, Core, Feeds, InboxSection, Projects, SessionRow};

/// Where one Mac's notifications reach this phone.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct NoticesAt {
    /// This app's token with Apple's push service; empty when it takes no notifications (any more).
    pub token: Vec<u8>,
    /// The app's ID, and the team that signed it.
    pub app: String,
    pub team: String,
    /// The app is signed for development, so its token is for Apple's sandbox servers.
    pub sandbox: bool,
    /// 32 random bytes made for this Mac alone, which what it says is sealed with.
    pub seal: Vec<u8>,
}

/// What Swift implements to say where a Mac's notifications reach this phone, by the Mac's key:
/// asked as each connects, on some thread. None while there's nothing to say, notifications never
/// having been turned on.
#[uniffi::export(callback_interface)]
pub trait Notices: Send + Sync {
    fn at(&self, mac: String) -> Option<NoticesAt>;
}

/// A notification still up on this phone.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct NoticeUp {
    /// iOS's name for it.
    pub id: String,
    /// The Mac it's from, by its short id.
    pub mac: String,
    /// What a tap on it opens; empty for one that couldn't be opened.
    pub link: String,
    /// It tells of a Loud session's stop (the main repo's phonepush.rs `About::stopped`), not of
    /// something asked.
    pub stopped: bool,
}

/// What a project's notifications go by in a Focus's filter (`PushNotice.project`): each Mac says a
/// project as it calls it there, so it's the Mac's short id and that name.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct NoticeProject {
    /// The project as this phone lists it.
    pub project: String,
    pub said: Vec<String>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl From<NoticesAt> for params::NotifyMe {
    fn from(at: NoticesAt) -> Self {
        params::NotifyMe { token: hex(&at.token), app: at.app, team: at.team, sandbox: at.sandbox, seal: hex(&at.seal) }
    }
}

#[uniffi::export]
impl Core {
    /// Has the Macs tell this phone what asks you something there, before it connects.
    pub fn notices_at(&self, notices: Box<dyn Notices>) {
        self.client.notices_at(move |mac| notices.at(mac.to_string()).map(Into::into));
    }

    /// Tells the Macs connected now again, `Notices::at` having changed.
    pub fn notices_changed(&self) {
        self.client.notices_changed();
    }

    /// The ones among `up` to take down, by iOS's names for them (`over`).
    pub fn notices_over(&self, up: Vec<NoticeUp>) -> Vec<String> {
        self.client.with_feeds(|feeds| {
            let rows = session_rows_with(feeds, true, &self.kept_archive());
            up.into_iter().filter(|n| over(feeds, &rows, n)).map(|n| n.id).collect()
        })
    }

    /// What each project's notifications go by, for a Focus's filter.
    pub fn notice_projects(&self) -> Vec<NoticeProject> {
        self.client.with_feeds(said_of)
    }
}

/// Whether what `n` is about no longer waits on you, as its Mac says now: the session it opens, or
/// for one about several, or that couldn't be opened, any session there. It waits while it needs you,
/// and where `n` may be of a Loud one's stop, while its turn is ended and yours: a question you
/// answered isn't, whatever its session came to since. A bot's asks count by themselves, since its
/// session can work on with them open, and another can take over from the one it names while they are.
/// A Mac that's away, or still looking through its own sessions, hasn't said; one that isn't linked
/// any more has nothing to say.
fn over(feeds: &Feeds, rows: &[SessionRow], n: &NoticeUp) -> bool {
    let Some((mac, feed)) = feeds.iter().find(|(d, _)| d.short == n.mac) else { return true };
    if !fed_since_connected(mac) || mac.loading {
        return false;
    }
    let one = md::session_link_name(&n.link).filter(|name| split_remote(name).is_some_and(|(short, _)| short == n.mac));
    let about = |key: &str| one.as_deref().is_none_or(|one| one == key);
    let ended = n.stopped || one.is_none();
    let waits = |r: &SessionRow| r.section == InboxSection::NeedsYou || (ended && r.loud && r.section == InboxSection::YourTurn);
    let needs = rows.iter().any(|r| r.device == mac.key && !r.archived && waits(r) && about(&r.key));
    let asks = feed.bots.iter().filter(|b| !crate::bots::asks_of(b).is_empty()).any(|b| {
        let had = b.session.iter().chain(&b.kept).chain(b.past.iter().map(|p| &p.key)).chain(crate::bots::asks_of(b).iter().map(|a| &a.session));
        one.is_none() || had.into_iter().any(|key| about(&remote_key(&mac.short, key)))
    });
    !needs && !asks
}

/// By every worktree the Macs have, one with no session yet too, so it changes only as they do
/// (`todos::project_version`). Where a Mac has two of this phone's projects in one of its own, or in
/// none, what it says is let through for either.
fn said_of(feeds: &Feeds) -> Vec<NoticeProject> {
    let projects = Projects::of_feeds(feeds);
    let mut all: Vec<NoticeProject> = Vec::new();
    for (mac, lane) in feeds.iter().flat_map(|(d, r)| r.lanes.iter().map(move |l| (d, l))) {
        let project = projects.lane(lane).unwrap_or_else(|| lane.project.clone());
        let said = format!("{} {}", mac.short, lane.project);
        match all.iter_mut().find(|p| p.project == project) {
            Some(p) if p.said.contains(&said) => {}
            Some(p) => p.said.push(said),
            None => all.push(NoticeProject { project, said: vec![said] }),
        }
    }
    all
}

/// Why `mac` tells this phone nothing, for its line where notifications are turned on: what it said,
/// or that it's from before it could. None when it does, and while it hasn't said.
pub(crate) fn why_none(client: &Client, mac: &Device) -> Option<String> {
    if !mac.online || !mac.linked_back {
        return None;
    }
    if !client.gives_notices(&mac.key) {
        return Some("Its Codealong is from before it could. Update it there.".into());
    }
    client.notices(&mac.key)?.why
}

#[cfg(test)]
mod tests {
    use codealong_peer::api::{BotAsk, BotCard, BotEnded, BotPast};
    use codealong_peer::feed::Replica;
    use codealong_peer::model::{Harness, Lane, Raised, RaisedAs, Session, Status};

    use super::*;

    #[test]
    fn a_mac_is_told_in_hex() {
        let at = NoticesAt { token: vec![0xc0, 0xff, 0x0e], app: "dev.example.app".into(), team: "ATLAS12345".into(), sandbox: true, seal: vec![7; 32] };
        let told: params::NotifyMe = at.clone().into();
        assert_eq!((told.token.as_str(), told.seal.as_str(), told.sandbox), ("c0ff0e", "07".repeat(32).as_str(), true));
        assert_eq!(params::NotifyMe::from(NoticesAt { token: Vec::new(), ..at }).token, "", "it takes none");
    }

    fn mac(short: &str) -> Device {
        Device { key: format!("{short}-key"), short: short.into(), name: short.into(), online: true, since: Some(1), last_seen: Some(2), remote_control: true, app: String::new(), loading: false, linked_back: true }
    }

    fn lane(id: &str, project: &str, repo: &str, sessions: Vec<Session>) -> Lane {
        let mut l = Lane::new(id, project, repo);
        (l.repo_slug, l.sessions) = (Some(format!("northwind/{repo}")), sessions);
        l
    }

    fn session(id: &str, status: Status) -> Session {
        let mut s = Session::new(Harness::Claude, "atlas", id);
        s.status = status;
        s
    }

    #[test]
    fn one_is_over_once_its_mac_says_its_session_no_longer_needs_you() {
        let feed = Replica {
            lanes: vec![lane("/m", "Atlas", "maps", vec![session("asks", Status::Needs), session("done", Status::Idle), session("bots", Status::Working)])],
            bots: vec![BotCard { id: "b-1".into(), session: Some("claude:atlas:bots".into()), asks: vec![BotAsk { at: 7, question: "Merge it?".into(), ..BotAsk::default() }], ..BotCard::default() }],
            ..Replica::default()
        };
        let quiet = Replica { lanes: vec![lane("/m", "Atlas", "maps", vec![session("done", Status::Idle)])], ..Replica::default() };
        let tells = |one: Device, feed: &Replica, link: &str, stopped: bool| {
            let feeds = [(one, feed), (mac("two"), &quiet)];
            over(&feeds, &crate::session_rows(&feeds, true), &NoticeUp { id: "n".into(), mac: "one".into(), link: link.into(), stopped })
        };
        let said = |mac, feed: &Replica, link: &str| tells(mac, feed, link, false);
        let of = |id: &str| format!("codealong://session/@one:claude:atlas:{id}");
        assert!(!said(mac("one"), &feed, &of("asks")));
        assert!(said(mac("one"), &feed, &of("done")) && said(mac("one"), &feed, &of("gone")), "answered there, or not listed any more");
        assert!(!said(mac("one"), &feed, &of("bots")), "a bot's session works on with its ask open");
        // Nor once another session has taken over with it open, or while one starts.
        for (session, past) in [(Some("claude:atlas:next"), "claude:atlas:done"), (None, "claude:atlas:done")] {
            let bots = vec![BotCard { session: session.map(String::from), past: vec![BotPast { key: past.into(), n: 1, from: 0, to: 1, ended: BotEnded::Stale }], ..feed.bots[0].clone() }];
            let taken = Replica { bots, ..quiet.clone() };
            assert!(!said(mac("one"), &taken, &of("done")) && !said(mac("one"), &taken, "codealong://queue"));
            assert!(said(mac("one"), &taken, &of("other")), "but one that isn't the bot's goes by itself");
        }
        // A Loud one is told of as its turn ends, which waits on you until you've seen it.
        let turn = |loud: bool| Session { loud: loud.then(|| Raised { kind: RaisedAs::Loud, ..Raised::default() }), ..session("over", Status::Unread) };
        let ended = |loud: bool| Replica { lanes: vec![lane("/m", "Atlas", "maps", vec![turn(loud)])], ..Replica::default() };
        let stop = |feed: &Replica, link: &str| tells(mac("one"), feed, link, true);
        assert!(!stop(&ended(true), &of("over")) && stop(&ended(false), &of("over")));
        // What it asked before you answered is over then, Loud or not; one about several may be of it.
        assert!(said(mac("one"), &ended(true), &of("over")) && !said(mac("one"), &ended(true), "codealong://queue"));
        // One about several, or that couldn't be opened, stays while anything there needs you.
        for link in ["codealong://queue", ""] {
            assert!(!said(mac("one"), &feed, link) && said(mac("one"), &quiet, link));
        }
        // Not by what a Mac said before it was away, nor before it has looked through its sessions.
        for waits in [Device { online: false, ..mac("one") }, Device { since: Some(3), ..mac("one") }, Device { loading: true, ..mac("one") }] {
            assert!(!said(waits, &quiet, &of("done")));
        }
        assert!(said(mac("three"), &feed, &of("asks")), "its Mac isn't linked any more");
    }

    /// A Focus on a project lets through each Mac's notifications of it, whatever that Mac calls it.
    #[test]
    fn a_projects_notifications_go_by_what_each_mac_calls_it() {
        let here = Replica { lanes: vec![lane("/m", "Atlas", "maps", vec![session("a", Status::Idle)])], ..Replica::default() };
        let other = Replica { lanes: vec![lane("/m", "Alpha", "maps", vec![session("b", Status::Idle)]), lane("/k", "Kestrel", "wings", vec![session("c", Status::Idle)])], ..Replica::default() };
        let said = said_of(&[(mac("one"), &here), (mac("two"), &other)]);
        let of = |project: &str| said.iter().find(|p| p.project == project).unwrap().said.clone();
        assert_eq!(of("Atlas"), ["one Atlas", "two Alpha"]);
        assert_eq!(of("Kestrel"), ["two Kestrel"]);
        // The same name on two Macs for different work lets through only what the phone lists there,
        // by a worktree nothing runs in yet too.
        let first = Replica { lanes: vec![lane("/m", "Atlas", "maps", vec![]), lane("/k", "Kestrel", "wings", vec![])], ..Replica::default() };
        let other = Replica { lanes: vec![lane("/k", "Atlas", "wings", vec![])], ..Replica::default() };
        assert_eq!(said_of(&[(mac("one"), &first), (mac("two"), &other)]), [NoticeProject { project: "Atlas".into(), said: vec!["one Atlas".into()] }, NoticeProject { project: "Kestrel".into(), said: vec!["one Kestrel".into(), "two Atlas".into()] }]);
    }
}
