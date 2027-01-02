//! What a forge said was left of its budget.

use komrade_kernel::ForgeHost;

use crate::{AskOutcome, Entry, Kind, Points, Subject, Timestamp};

/// What was left at a forge after the last question whose answer said so.
///
/// It is what the forge said then, and nobody counts on from it: once [`resets_at`](Self::resets_at) is over the budget
/// is full again, which whoever has a clock can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    pub host: ForgeHost,
    /// When the daemon had the answer.
    pub said_at: Timestamp,
    pub remaining: u32,
    pub limit: u32,
    pub resets_at: Timestamp,
}

impl Budget {
    /// What `entry` says of it. `None` when it is about something else, or the forge did not say what was left.
    pub(crate) fn said_by(entry: &Entry) -> Option<Self> {
        let Kind::ForgeAsked { outcome, .. } = &entry.happened.kind else {
            return None;
        };
        let Some(Subject::Forge { host }) = &entry.happened.subject else {
            return None;
        };
        let points = match outcome {
            AskOutcome::Answered { points } | AskOutcome::Unreachable { points } => *points,
            AskOutcome::NotSignedIn | AskOutcome::MustWait { .. } => None,
        };
        let Points {
            cost: _,
            remaining,
            limit,
            resets_at,
        } = points?;
        Some(Self {
            host: host.clone(),
            said_at: entry.at,
            remaining,
            limit,
            resets_at,
        })
    }
}
