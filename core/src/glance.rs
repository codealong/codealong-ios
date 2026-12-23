//! What the lock screen and the Dynamic Island show of your sessions (the app's Live Activity):
//! how many need you, how many turns ended and how many work, over the first of them in the order
//! the list has them (`Working::order`): what you'd go to next first, then the longest at work.
//! It's small on purpose: iOS takes 4 KB at most, and draws it in a corner of a glance.

use crate::working::Working;
use crate::{helpers, status_at, Core, Emblem, InboxSection, SessionRow, Status};

/// How many sessions are named: what fits under the counts on the lock screen.
const ROWS: usize = 3;
/// The longest title sent, well past what a line there shows.
const TITLE_CHARS: usize = 60;

/// Your sessions at a glance. A session counts once with its helpers, by what its family goes by
/// (`helpers::lead`), as the list has it under one heading.
#[derive(uniffi::Record, Clone, Debug, Default, PartialEq)]
pub struct SessionsGlance {
    pub needs: u32,
    pub turns: u32,
    pub working: u32,
    pub rows: Vec<GlanceRow>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct GlanceRow {
    pub key: String,
    /// The Mac it's on, which keeps its emblem's picture.
    pub device: String,
    pub title: String,
    pub emblem: Option<Emblem>,
    pub state: GlanceState,
    /// When it began to wait, or to work.
    pub since: i64,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceState {
    Needs,
    Error,
    Turn,
    Working,
}

/// `rows` at a glance, those under Working by when each came there (`held`).
fn glance_of(rows: &[SessionRow], held: &Working, now: i64) -> SessionsGlance {
    let rows: Vec<&SessionRow> = rows.iter().filter(|r| !r.archived).collect();
    let families = helpers::families(&rows, |r| crate::in_inbox(r, now));
    let mut active: Vec<(&SessionRow, &SessionRow)> = families.iter().map(|r| (r.as_ref(), helpers::lead(r))).filter(|(_, lead)| helpers::active(lead)).collect();
    active.sort_by(|a, b| held.order(*a, *b));
    let mut out = SessionsGlance::default();
    for (row, lead) in active {
        let (count, state) = match lead.section {
            InboxSection::NeedsYou if lead.status == Status::Error => (&mut out.needs, GlanceState::Error),
            InboxSection::NeedsYou => (&mut out.needs, GlanceState::Needs),
            InboxSection::YourTurn => (&mut out.turns, GlanceState::Turn),
            _ => (&mut out.working, GlanceState::Working),
        };
        *count += 1;
        if out.rows.len() < ROWS {
            let since = if state == GlanceState::Working { held.at(row, lead) } else { status_at(lead) };
            out.rows.push(GlanceRow {
                key: row.key.clone(),
                device: row.device.clone(),
                title: row.title.chars().take(TITLE_CHARS).collect(),
                emblem: row.emblem.clone(),
                state,
                since,
            });
        }
    }
    out
}

#[uniffi::export]
impl Core {
    /// Every project's sessions at a glance (`SessionsGlance`), for the lock screen.
    pub fn glance(&self) -> SessionsGlance {
        self.client.with_feeds(|feeds| {
            let (rows, now) = (crate::unarchived_rows(feeds), crate::now_ms());
            glance_of(&rows, &self.working.lock().unwrap_or_else(|e| e.into_inner()), now)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::tests::row;

    const NOW: i64 = 100 * 24 * 60 * 60 * 1000;

    fn glance(rows: &[SessionRow]) -> SessionsGlance {
        glance_of(rows, &Working::default(), NOW)
    }

    #[test]
    fn counts_each_kind_and_names_the_first_in_the_lists_order() {
        let got = glance(&[
            row("w", "Offline maps", Status::Working, NOW - 900),
            row("t", "Saved routes", Status::Unread, NOW - 800),
            row("n2", "Trip sharing", Status::Needs, NOW - 100),
            row("e", "Search index", Status::Error, NOW - 300),
            row("idle", "Icons", Status::Idle, NOW - 50),
        ]);
        assert_eq!((got.needs, got.turns, got.working), (2, 1, 1));
        let rows: Vec<_> = got.rows.iter().map(|r| (r.key.as_str(), r.state, r.since)).collect();
        assert_eq!(rows, [("e", GlanceState::Error, NOW - 300), ("n2", GlanceState::Needs, NOW - 100), ("t", GlanceState::Turn, NOW - 800)]);
    }

    #[test]
    fn whats_working_is_named_when_nothing_waits_and_nothing_is_with_none() {
        let got = glance(&[row("b", "B", Status::Working, NOW - 10), row("a", "A", Status::Working, NOW - 20)]);
        assert_eq!((got.needs, got.turns, got.working), (0, 0, 2));
        assert_eq!(got.rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(glance(&[row("i", "I", Status::Idle, NOW - 10)]), SessionsGlance::default());
    }

    #[test]
    fn a_helpers_question_counts_its_session_once_under_its_name() {
        let helper = SessionRow { helper_of: Some("maps".into()), ..row("h", "Tiles", Status::Needs, NOW - 40) };
        let got = glance(&[row("maps", "Offline maps", Status::Working, NOW - 500), helper]);
        assert_eq!((got.needs, got.working), (1, 0));
        assert_eq!((got.rows[0].key.as_str(), got.rows[0].title.as_str(), got.rows[0].since), ("maps", "Offline maps", NOW - 40));
    }

    #[test]
    fn archived_ones_are_left_out_and_long_titles_cut_beside_their_emblem() {
        let archived = SessionRow { archived: true, ..row("x", "X", Status::Needs, NOW) };
        let emblem = Emblem { emoji: Some("🗺️".into()), picture: Some("images/0123456789abcdef.png".into()), name: "map".into() };
        let long = SessionRow { emblem: Some(emblem.clone()), device: "mini".into(), ..row("l", &"é".repeat(200), Status::Needs, NOW) };
        let got = glance(&[archived, long]);
        assert_eq!(got.needs, 1);
        assert_eq!((got.rows[0].title.chars().count(), got.rows[0].device.as_str(), &got.rows[0].emblem), (TITLE_CHARS, "mini", &Some(emblem)));
    }
}
