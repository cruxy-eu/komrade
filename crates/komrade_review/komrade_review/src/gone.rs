//! When a change is gone, and for how long review keeps what it holds of one that is: the marks and the review log.
//!
//! One rule for both. Neither can be had again, so nothing is noted and nothing goes until review can tell: at the start of
//! the daemon the workspaces are found one after the other, and a forge has not answered yet.

use std::collections::BTreeSet;

use chrono::TimeDelta;

use crate::change::ChangeId;
use crate::changes::KnownChanges;
use crate::checkout::Looked;
use crate::vocabulary::{ForgeHost, Timestamp};

/// What review knows now of which changes are there.
pub(crate) struct Gone<'a> {
    pub(crate) changes: &'a KnownChanges,
    /// How far the sources of checkouts looked, all of them together.
    pub(crate) looked: Looked,
    /// The forges that did not say in this run which pull requests are open.
    pub(crate) unheard: BTreeSet<ForgeHost>,
    /// For how long something is kept of a change that is gone.
    pub(crate) keep: TimeDelta,
    pub(crate) now: Timestamp,
}

/// What becomes of something that is kept of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keeping {
    /// Nothing is new about it, or nobody can tell yet.
    AsItWas,
    /// Its change is gone since then, or is back.
    Noted { gone_since: Option<Timestamp> },
    /// Its change is gone for longer than it is kept.
    Over,
}

impl Gone<'_> {
    /// What becomes of something of `change`, which was noted as gone since `noted`.
    pub(crate) fn keeping(&self, change: &ChangeId, noted: Option<Timestamp>) -> Keeping {
        let gone_since = match self.changes.get(change) {
            Some(_) => None,
            None if self.can_tell(change) => Some(noted.unwrap_or(self.now)),
            None => return Keeping::AsItWas,
        };
        if gone_since.is_some_and(|since| since + self.keep <= self.now) {
            Keeping::Over
        } else if gone_since == noted {
            Keeping::AsItWas
        } else {
            Keeping::Noted { gone_since }
        }
    }

    /// Whether a change that review does not know is gone, and not only missing until somebody has looked for it.
    fn can_tell(&self, change: &ChangeId) -> bool {
        self.looked == Looked::Everywhere
            && !self.unheard.contains(&ForgeHost::of(&change.repository))
    }
}
