//! Which row each session is at, which changes there are, and when something that left the inbox is gone.
//!
//! What leaves the inbox may only be on its way. Each group is a message of its own, so a row that goes to another one
//! may be gone before it is there, and a daemon that just started has yet to find what it has rows for. So a
//! session is at its row until it ended, is at another one, or is at none for a while.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::TimeDelta;
use komrade_hq_shell::{ChangeRef, RowId, SessionName, StartedBy, Timestamp};
use komrade_kernel::SessionId;
use komrade_review_api::{Inbox, Looked, Source, SourceKind};

use crate::arrange::{self, Attached};
use crate::sessions::Sessions;
use crate::view::tile_session;

/// How long after something left the inbox it is gone.
const GONE_AFTER: TimeDelta = TimeDelta::milliseconds(500);

/// Whether the rows of the inbox are the ones there are, or a daemon is still on its way to find them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settling {
    may_be_found: MayBeFound,
    /// Nothing that left is gone before this moment.
    until: Timestamp,
}

/// What of the missing a run of the daemon may still find, that was there all along.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum MayBeFound {
    /// Its first search goes on.
    #[default]
    Anything,
    /// That search is over since then, and one place could not be read. What went later was found, so it is gone.
    WhatWasMissing { at: Timestamp },
    /// It looked everywhere once.
    Nothing,
}

/// How far the sources of the inbox looked for their rows: as far as the one that is the least far.
fn looked(sources: &[Source]) -> Looked {
    let of_rows = sources.iter().filter_map(|source| match source.kind {
        SourceKind::Rows { looked } => Some(looked),
        SourceKind::Forge | SourceKind::Unknown => None,
    });
    of_rows.fold(Looked::Everywhere, |least, looked| match (least, looked) {
        (Looked::NotEverywhere, _) | (_, Looked::NotEverywhere) => Looked::NotEverywhere,
        (Looked::WhereItCould, _) | (_, Looked::WhereItCould) => Looked::WhereItCould,
        (Looked::Everywhere, Looked::Everywhere) => Looked::Everywhere,
    })
}

impl Settling {
    /// The daemon started again, and searches anew.
    pub fn restarted(&mut self) {
        self.may_be_found = MayBeFound::Anything;
    }

    /// The sources of the inbox are `sources` now.
    pub fn hear(&mut self, sources: &[Source], now: Timestamp) {
        let may_be_found = match (self.may_be_found, looked(sources)) {
            (MayBeFound::Anything, Looked::WhereItCould) => MayBeFound::WhatWasMissing { at: now },
            (MayBeFound::Anything | MayBeFound::WhatWasMissing { .. }, Looked::Everywhere) => {
                MayBeFound::Nothing
            }
            (MayBeFound::Anything, Looked::NotEverywhere)
            // A search of a new place, as of a project that I declare, takes no row away that was there.
            | (MayBeFound::WhatWasMissing { .. }, Looked::NotEverywhere | Looked::WhereItCould)
            | (MayBeFound::Nothing, _) => return,
        };
        self.may_be_found = may_be_found;
        // The rows of a source come a moment after it says that it has them.
        self.until = now + GONE_AFTER;
    }

    pub fn is_settled(&self, now: Timestamp) -> bool {
        match self.may_be_found {
            MayBeFound::Anything => false,
            MayBeFound::WhatWasMissing { .. } | MayBeFound::Nothing => now >= self.until,
        }
    }

    /// Until when something that left its row at `left`, and is at another one, stays where it was: its own row may be on
    /// its way there. It is somewhere, so no search has to end first.
    fn stays_until(left: Timestamp) -> Timestamp {
        left + GONE_AFTER
    }

    /// When something that left at `left` is gone, or none while it may still be found.
    pub fn gone_at(&self, left: Timestamp) -> Option<Timestamp> {
        let is_found_if_there = match self.may_be_found {
            MayBeFound::Anything => false,
            MayBeFound::WhatWasMissing { at } => left > at,
            MayBeFound::Nothing => true,
        };
        is_found_if_there.then(|| self.until.max(left + GONE_AFTER))
    }

    pub fn is_gone(&self, left: Timestamp, now: Timestamp) -> bool {
        self.gone_at(left).is_some_and(|at| now >= at)
    }
}

/// What a toast says of something that I asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Says {
    HowItWent,
    /// Without a row of the inbox for it nothing is left to know.
    NobodyKnows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    HowItWent,
    NobodyKnows {
        /// Since when the inbox has no row for it, while it has none.
        missing_since: Option<Timestamp>,
    },
}

/// The toasts that are said, by what they are about, until each is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SaidToasts<Of> {
    of: BTreeMap<Of, Said>,
}

impl<Of> Default for SaidToasts<Of> {
    fn default() -> Self {
        Self {
            of: BTreeMap::new(),
        }
    }
}

impl<Of: Ord> SaidToasts<Of> {
    pub fn say(&mut self, of: Of, says: Says) {
        let said = match says {
            Says::HowItWent => Said::HowItWent,
            Says::NobodyKnows => Said::NobodyKnows {
                missing_since: None,
            },
        };
        self.of.insert(of, said);
    }

    /// Lets go of the toast about `of`, and says whether there was one.
    pub fn unsay<By: Ord + ?Sized>(&mut self, of: &By) -> bool
    where
        Of: Borrow<By>,
    {
        self.of.remove(of).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// Lets go of the toasts that are over now, and returns what they were about: what `is_done` after all, and what
    /// nobody knew of and is gone.
    pub fn settle(
        &mut self,
        is_done: impl Fn(&Of) -> bool,
        has_a_row: impl Fn(&Of) -> bool,
        settling: &Settling,
        now: Timestamp,
    ) -> Vec<Of> {
        let is_over = |of: &Of, said: &mut Said| {
            let is_gone = match said {
                Said::HowItWent => false,
                Said::NobodyKnows { missing_since } => match has_a_row(of) {
                    true => {
                        *missing_since = None;
                        false
                    }
                    false => settling.is_gone(*missing_since.get_or_insert(now), now),
                },
            };
            is_gone || is_done(of)
        };
        let over = self.of.extract_if(.., is_over);
        over.map(|(of, _)| of).collect()
    }

    /// When the first of those that nobody knows of is gone, once the inbox has it no more.
    pub fn wakes_at(&self, settling: &Settling) -> Option<Timestamp> {
        let missing = self.of.values().filter_map(|said| match said {
            Said::HowItWent => None,
            Said::NobodyKnows { missing_since } => *missing_since,
        });
        missing.filter_map(|since| settling.gone_at(since)).min()
    }
}

/// The changes that the rows of the inbox name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ChangesThere {
    /// Each with since when no row names it, while none does.
    missing_since: BTreeMap<ChangeRef, Option<Timestamp>>,
}

impl ChangesThere {
    /// Goes by the rows of `inbox`, and returns the changes that are gone now.
    pub fn follow(&mut self, inbox: &Inbox, settling: &Settling, now: Timestamp) -> Vec<ChangeRef> {
        let named: BTreeSet<ChangeRef> = arrange::every_row(inbox)
            .filter_map(Attached::change_ref)
            .collect();
        let missing = |(change, _): &(&ChangeRef, &mut Option<Timestamp>)| !named.contains(change);
        for (_, since) in self.missing_since.iter_mut().filter(missing) {
            since.get_or_insert(now);
        }
        for change in named {
            self.missing_since.insert(change, None);
        }
        let is_gone = |_: &ChangeRef, since: &mut Option<Timestamp>| {
            since.is_some_and(|since| settling.is_gone(since, now))
        };
        let gone = self.missing_since.extract_if(.., is_gone);
        gone.map(|(change, _)| change).collect()
    }

    /// When the first of those that are missing is gone.
    pub fn wakes_at(&self, settling: &Settling) -> Option<Timestamp> {
        let missing = self.missing_since.values().flatten();
        missing.filter_map(|since| settling.gone_at(*since)).min()
    }
}

/// Where one session is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Home {
    row: RowId,
    name: String,
    started_by: StartedBy,
    /// That its row does not name it, while it does not.
    missing: Option<Missing>,
}

/// Since when the row of a session does not name it, and which one does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missing {
    Nowhere { since: Timestamp },
    AtAnother { since: Timestamp },
}

impl Missing {
    fn since(self) -> Timestamp {
        match self {
            Self::Nowhere { since } | Self::AtAnother { since } => since,
        }
    }

    /// When its row has it no more, if that is known.
    fn over_at(self, settling: &Settling) -> Option<Timestamp> {
        match self {
            Self::Nowhere { since } => settling.gone_at(since),
            Self::AtAnother { since } => Some(Settling::stays_until(since)),
        }
    }
}

/// The row of each session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Homes {
    of: BTreeMap<SessionId, Home>,
}

impl Homes {
    /// Goes by the rows of `inbox`. `said` is what was last said of the sessions, and `is_said` whether somebody says
    /// it still: one that is not among them has ended.
    pub fn follow(
        &mut self,
        inbox: &Inbox,
        said: &Sessions,
        is_said: bool,
        settling: &Settling,
        now: Timestamp,
    ) {
        let mut rows = HashSet::new();
        let mut named: BTreeMap<&SessionId, Home> = BTreeMap::new();
        for row in arrange::every_row(inbox) {
            rows.insert(row.id.as_str());
            for (id, terminal) in row.sessions() {
                named.entry(id).or_insert_with(|| Home {
                    row: RowId::new(&row.id),
                    name: tile_session(row, id, terminal, Some(said)).name,
                    started_by: said.started_by(id),
                    missing: None,
                });
            }
        }
        self.of.retain(|id, home| {
            let since = home.missing.map_or(now, Missing::since);
            match named.remove(id) {
                // It is at another row while its own is still on its way.
                Some(other)
                    if other.row != home.row
                        && !settling.is_settled(now)
                        && !rows.contains(home.row.as_str())
                        && now < Settling::stays_until(since) =>
                {
                    home.missing = Some(Missing::AtAnother { since });
                    true
                }
                Some(there) => {
                    *home = there;
                    true
                }
                None if is_said && said.get(id).is_none() => false,
                None => {
                    home.missing = Some(Missing::Nowhere { since });
                    !settling.is_gone(since, now)
                }
            }
        });
        for (id, home) in named {
            self.of.insert(id.clone(), home);
        }
    }

    /// When a session that its row does not name is gone, or at the row that does, for the first of them.
    pub fn wakes_at(&self, settling: &Settling) -> Option<Timestamp> {
        let missing = self.of.values().filter_map(|home| home.missing);
        missing.filter_map(|it| it.over_at(settling)).min()
    }

    /// The sessions at `row`: those that it `lists`, in their order, and the ones that are missing there for a moment.
    pub fn at(&self, row: &RowId, lists: &[SessionName]) -> Vec<SessionName> {
        let named = |id: &SessionId| {
            let home = self.of.get(id).filter(|home| home.row == *row)?;
            Some(SessionName {
                id: id.clone(),
                name: home.name.clone(),
                started_by: home.started_by,
            })
        };
        let is_listed = |id: &SessionId| lists.iter().any(|it| it.id == *id);
        let missing = self.of.keys().filter(|id| !is_listed(id));
        let listed = lists.iter().map(|it| &it.id);
        listed.chain(missing).filter_map(named).collect()
    }

    pub fn rows(&self) -> BTreeMap<SessionId, RowId> {
        let rows = self.of.iter();
        rows.map(|(id, home)| (id.clone(), home.row.clone()))
            .collect()
    }
}
