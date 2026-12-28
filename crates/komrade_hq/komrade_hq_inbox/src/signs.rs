//! What the agent of a session does, as its sign, and which workspace needs me most.
//!
//! The daemon says what an agent does and whether I looked at it. Nothing of that is worked out or kept here.

use std::collections::BTreeMap;

use komrade_review_api::{Inbox, Row};
use komrade_sessions_api::{AgentState, BlockedOn, Session};

use crate::arrange::{self, Sessions};

/// The sign of a session, or of a workspace: the one of its sessions that needs me most. That one is the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    /// Its agent cannot go on without me: it needs a permission or a login, or does not say what.
    Blocked,
    /// Its agent asked me a question.
    Waits,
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
            // What a turn that failed asks of me is not decided. This is the one place that says it: the sign, the order
            // of the list and `Inbox` follow from it.
            AgentState::Error => None,
            AgentState::Idle => None,
        }
    }

    fn needs_me(self) -> bool {
        match self {
            Self::Blocked | Self::Waits => true,
            Self::Done | Self::Works => false,
        }
    }
}

/// The sign of several `sessions`: that of the one that needs me most.
pub(crate) fn sign_of<'a>(sessions: impl Iterator<Item = &'a Session>) -> Option<Sign> {
    let agents = sessions.filter_map(|session| session.agent);
    agents.filter_map(|agent| Sign::of(agent.status)).min()
}

/// The sign of `item`, with every row under it.
fn sign_of_item(item: &Row, sessions: &Sessions) -> Option<Sign> {
    let rows = arrange::with_rows_under(item).into_iter();
    sign_of(rows.flat_map(|row| arrange::sessions_of(row, sessions)))
}

/// Whether a session of `item`, or of a row under it, cannot go on without me.
pub(crate) fn waits_for_me(item: &Row, sessions: &Sessions) -> bool {
    sign_of_item(item, sessions).is_some_and(Sign::needs_me)
}

/// The place of an item under its heading. What comes first is the least.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RollUp {
    NeedsMe,
    Done,
    Working,
    #[default]
    Quiet,
}

impl RollUp {
    fn of(sign: Option<Sign>) -> Self {
        match sign {
            Some(Sign::Blocked | Sign::Waits) => Self::NeedsMe,
            Some(Sign::Done) => Self::Done,
            Some(Sign::Works) => Self::Working,
            None => Self::Quiet,
        }
    }
}

/// The place of each item, by the name of its row. It is worked out when a message arrives, so no key moves an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RollUps(BTreeMap<String, RollUp>);

impl RollUps {
    /// The place of `item`. One that is not known yet is quiet.
    pub(crate) fn of(&self, item: &Row) -> RollUp {
        self.0.get(&item.id).copied().unwrap_or_default()
    }

    /// Goes by what the `sessions` of `inbox` do now. The item that `selected` is in keeps its place when all that
    /// happened is that I looked at what is done in it: it does not leave under me.
    pub(crate) fn follow(&mut self, inbox: &Inbox, sessions: &Sessions, selected: Option<&str>) {
        let items = inbox.groups.iter().flat_map(|group| &group.rows);
        let places = items.map(|item| {
            let now = RollUp::of(sign_of_item(item, sessions));
            let i_looked = (self.of(item), now) == (RollUp::Done, RollUp::Quiet);
            let mut rows = arrange::with_rows_under(item).into_iter();
            let stays = i_looked && rows.any(|row| Some(row.id.as_str()) == selected);
            (item.id.clone(), if stays { RollUp::Done } else { now })
        });
        self.0 = places.collect();
    }
}
