//! What a forge said was left of its budget, and until when it refuses.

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
        let (host, outcome) = asked_by(entry)?;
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

/// A forge answers nothing until then, as it said last.
///
/// What was left before says nothing of it: somebody else may have used up the same login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub host: ForgeHost,
    pub until: Timestamp,
}

/// Whether a forge answers, as one entry says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answers {
    NotUntil(Refusal),
    Now(ForgeHost),
}

impl Answers {
    /// What `entry` says of it. `None` when it is about something else, or does not tell whether a refusal still holds.
    pub(crate) fn said_by(entry: &Entry) -> Option<Self> {
        let (host, outcome) = asked_by(entry)?;
        let host = host.clone();
        match outcome {
            AskOutcome::MustWait { until } => Some(Self::NotUntil(Refusal {
                host,
                until: *until,
            })),
            AskOutcome::Answered { .. } | AskOutcome::Unreachable { points: Some(_) } => {
                Some(Self::Now(host))
            }
            AskOutcome::Unreachable { points: None } | AskOutcome::NotSignedIn => None,
        }
    }
}

fn asked_by(entry: &Entry) -> Option<(&ForgeHost, &AskOutcome)> {
    match (&entry.happened.kind, &entry.happened.subject) {
        (Kind::ForgeAsked { outcome, .. }, Some(Subject::Forge { host })) => Some((host, outcome)),
        _ => None,
    }
}
