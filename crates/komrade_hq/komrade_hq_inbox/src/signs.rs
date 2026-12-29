//! What a session asks of me, as its sign, and which workspace needs me most.
//!
//! The daemon says what an agent does and whether I looked at it. Nothing of that is worked out or kept here.

use std::collections::BTreeMap;

use komrade_review_api::{Inbox, Row};
use komrade_sessions_api::{AgentState, BlockedOn};

use crate::arrange::{self, Attached};
use crate::sessions::{AgentsAre, Sessions};

/// The sign of a session, or of a workspace: the one of its sessions that needs me most. That one is the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    /// Its agent cannot go on without me: it needs a permission or a login, or does not say what.
    Blocked,
    /// Its agent asked me a question, or a message of it waits for me.
    Waits,
    /// The turn of its agent failed, and I did not look since.
    Failed,
    /// The turn of its agent ended, and I did not look since.
    Done,
    /// A turn of its agent runs.
    Works,
}

impl Sign {
    /// The sign of an agent that is in `state`, or none for one that asks nothing of me.
    pub fn of(state: AgentState) -> Option<Self> {
        match state {
            AgentState::Blocked {
                on: Some(BlockedOn::Question),
            } => Some(Self::Waits),
            AgentState::Blocked { .. } => Some(Self::Blocked),
            AgentState::Done => Some(Self::Done),
            AgentState::Working => Some(Self::Works),
            AgentState::Error => Some(Self::Failed),
            AgentState::Idle => None,
        }
    }

    /// The state that it is the sign of.
    fn state(self) -> AgentState {
        match self {
            Self::Blocked => AgentState::Blocked { on: None },
            Self::Waits => AgentState::Blocked {
                on: Some(BlockedOn::Question),
            },
            Self::Failed => AgentState::Error,
            Self::Done => AgentState::Done,
            Self::Works => AgentState::Working,
        }
    }

    /// Whether an agent with this sign needs me, which [`AgentState::needs_me`] decides.
    fn needs_me(self) -> bool {
        self.state().needs_me()
    }
}

/// The sign of `row` alone: that of the one of its sessions that needs me most.
pub(crate) fn sign_of(row: &Row, sessions: &Sessions, agents: AgentsAre) -> Option<Sign> {
    row.sessions()
        .filter_map(|(id, _)| sessions.sign(id, agents))
        .min()
}

/// The sign of `item`, with every row under it.
fn sign_of_item(item: &Row, sessions: &Sessions) -> Option<Sign> {
    let rows = arrange::with_rows_under(item).into_iter();
    rows.filter_map(|row| sign_of(row, sessions, AgentsAre::Known))
        .min()
}

/// Whether a session of `item`, or of a row under it, cannot go on without me, or failed and I did not look since.
pub(crate) fn waits_for_me(item: &Row, sessions: &Sessions) -> bool {
    sign_of_item(item, sessions).is_some_and(Sign::needs_me)
}

/// The place of an item under its heading. What comes first is the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RollUp {
    NeedsMe,
    Done,
    Working,
    Quiet,
}

impl RollUp {
    fn of(sign: Option<Sign>) -> Self {
        match sign {
            Some(sign) if sign.needs_me() => Self::NeedsMe,
            Some(Sign::Done) => Self::Done,
            Some(Sign::Works) => Self::Working,
            Some(Sign::Blocked | Sign::Waits | Sign::Failed) | None => Self::Quiet,
        }
    }
}

/// The sign that gives each item its place, by the name of its row. It is worked out when a message arrives, so no key
/// moves an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RollUps(BTreeMap<String, Option<Sign>>);

impl RollUps {
    /// The place of `item`. One that is not known yet is quiet.
    pub(crate) fn of(&self, item: &Row) -> RollUp {
        RollUp::of(self.0.get(&item.id).copied().flatten())
    }

    /// Goes by what the `sessions` of `inbox` do now. The item that `selected` is in keeps its place when all that
    /// happened is that I looked at what is done or failed in it: it does not leave under me.
    pub(crate) fn follow(&mut self, inbox: &Inbox, sessions: &Sessions, selected: Option<&str>) {
        let items = inbox.groups.iter().flat_map(|group| &group.rows);
        let places = items.map(|item| {
            let now = sign_of_item(item, sessions);
            let before = self.0.get(&item.id).copied().flatten();
            let i_looked = matches!(
                (before, now),
                (Some(Sign::Failed), Some(Sign::Done) | None) | (Some(Sign::Done), None)
            );
            let mut rows = arrange::with_rows_under(item).into_iter();
            let stays = i_looked && rows.any(|row| Some(row.id.as_str()) == selected);
            (item.id.clone(), if stays { before } else { now })
        });
        self.0 = places.collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_needs_me_by_its_sign_and_its_place_as_the_sessions_say_of_its_state() {
        let blocked = [
            None,
            Some(BlockedOn::Permission),
            Some(BlockedOn::Question),
            Some(BlockedOn::Auth),
        ];
        let others = [
            AgentState::Idle,
            AgentState::Working,
            AgentState::Done,
            AgentState::Error,
        ];
        let blocked = blocked.map(|on| AgentState::Blocked { on });
        for state in blocked.into_iter().chain(others) {
            let sign = Sign::of(state);
            let by_its_sign = sign.is_some_and(Sign::needs_me);
            let by_its_place = RollUp::of(sign) == RollUp::NeedsMe;
            let expected = state.needs_me();
            assert_eq!(
                (by_its_sign, by_its_place),
                (expected, expected),
                "{state:?}"
            );
        }
    }
}
