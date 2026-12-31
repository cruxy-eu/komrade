//! Who looks again. When a message arrived it is those whose mail it is, and nobody else who waits.

use std::collections::BTreeSet;

use super::WalkieTalkie;
use super::sending::writer;
use crate::addresses::{AddressBook, AddressesError};
use crate::message::{Holder, Writer};
use crate::requests::Actor;

/// Who of those who wait has to look again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LooksAgain {
    Everybody,
    These(Vec<Writer>),
}

impl LooksAgain {
    pub fn holds(&self, who: &Writer) -> bool {
        match self {
            Self::Everybody => true,
            Self::These(those) => those.contains(who),
        }
    }
}

/// Whose mail a session looked at next to its own, since the addresses changed last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LookedAt {
    These(BTreeSet<Holder>),
    /// The mail of a workspace may be for it, and it is not known of which.
    NotKnown,
}

impl WalkieTalkie {
    /// `actor` looks for its mail with these `addresses`. They may be older than those of an earlier look, so nothing that is
    /// known already is forgotten for them.
    pub(super) fn looks_at(
        &mut self,
        actor: &Actor,
        addresses: &Result<AddressBook, AddressesError>,
    ) {
        let Actor::Session { id, .. } = actor else {
            return;
        };
        let reads = addresses.as_ref().ok().and_then(|book| {
            let reads = book.read_by(&writer(actor));
            let is_known = reads.not_known.is_none() && book.without_main(actor).is_ok();
            is_known.then_some(reads.holders)
        });
        let looked_at = self.looked_at.entry(id.clone());
        let looked_at = looked_at.or_insert_with(|| LookedAt::These(BTreeSet::new()));
        match (looked_at, reads) {
            (LookedAt::These(known), Some(reads)) => known.extend(reads),
            (looked_at, None) => *looked_at = LookedAt::NotKnown,
            (LookedAt::NotKnown, Some(_)) => {}
        }
    }

    /// For whom a message to `holder` is.
    pub(super) fn who_reads(&self, holder: &Holder) -> Vec<Writer> {
        match holder {
            Holder::Me => vec![Writer::Me],
            Holder::Session { id } => vec![Writer::Session { id: id.clone() }],
            Holder::Workspace { .. } => {
                let reads = self
                    .looked_at
                    .iter()
                    .filter(|(_, looked_at)| match looked_at {
                        LookedAt::These(holders) => holders.contains(holder),
                        LookedAt::NotKnown => true,
                    });
                reads
                    .map(|(id, _)| Writer::Session { id: id.clone() })
                    .collect()
            }
        }
    }
}
