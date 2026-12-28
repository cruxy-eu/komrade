//! What a list and a safehouse show to whoever reads.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{Address, MessageId, SafehouseId};

use super::checking::hand_on;
use super::sending::workspace_of;
use super::{LoadedMailbox, NoSender, Stage, Step, WalkieTalkie, Wanted, address_of, writer};
use crate::addresses::{AddressBook, AddressesError, FindAddressError};
use crate::contracts::{Among, InList, KeptSafehouse, LastOf, ListFilter, ListOf, MailOf};
use crate::mailbox::{Mailbox, Read, Wants};
use crate::message::{Holder, Reader, Safehouse, Writer};
use crate::requests::{
    Actor, Answer, ListError, ListSafehouses, ListedSafehouse, ListedSafehouses, Only, ReadError,
    ReadSafehouse, Reference, Whose,
};
use crate::scope::Scope;

/// What is left to do in each safehouse.
pub(super) type Left = BTreeMap<SafehouseId, LeftIn>;

#[derive(Debug, Default)]
pub(super) struct LeftIn {
    unread: usize,
    /// The oldest one, with its position.
    open_question: Option<(u64, MessageId)>,
    waits: bool,
}

#[derive(Debug)]
pub(super) struct Listing {
    by: Writer,
    /// What was asked for, in full.
    pub(super) address: Address,
    /// Whose mailboxes say what is left to do.
    pub(super) of: MailOf,
    /// What the safehouses are listed by, when it is not that mail.
    within: Option<Scope>,
    pub(super) only: BTreeSet<Only>,
    pub(super) most: usize,
    /// Why nobody has the address now. It may have mail all the same.
    pub(super) missing: Option<FindAddressError>,
    /// Whether the one who asked still waits is found in it, when it is known.
    addresses: Option<AddressBook>,
    workspace_not_known: Option<String>,
}

impl Listing {
    /// The mailboxes that were `loaded`, but a damaged one of the workspace of whoever lists their own: that one is said.
    pub(super) fn take(
        &mut self,
        mut loaded: Vec<LoadedMailbox>,
    ) -> Result<Vec<Mailbox>, ListError> {
        hand_on(&mut loaded, self.addresses.as_ref());
        let mut mailboxes = Vec::new();
        for (at, mailbox) in loaded.into_iter().enumerate() {
            match (mailbox, &mut self.of) {
                (LoadedMailbox::Read(mailbox), _) => mailboxes.push(mailbox),
                // Their own is the first of these.
                (LoadedMailbox::Unreadable { holder, reason }, MailOf::Holders(of)) if at > 0 => {
                    of.retain(|it| *it != holder);
                    self.workspace_not_known = Some(reason);
                }
                (LoadedMailbox::Unreadable { reason, .. }, _) => {
                    return Err(ListError::NotRead { reason });
                }
            }
        }
        Ok(mailboxes)
    }
}

impl WalkieTalkie {
    pub(super) fn begin_list(
        &self,
        actor: Actor,
        addresses: Result<AddressBook, AddressesError>,
        list: ListSafehouses,
    ) -> Step {
        match self.listing(actor, addresses, list) {
            Ok(listing) => {
                let of = listing.of.clone();
                Step::Load(Box::new(Stage::ToList(listing)), Wanted::Mailboxes { of })
            }
            Err(error) => Step::done(Answer::Listed(Err(error))),
        }
    }

    fn listing(
        &self,
        actor: Actor,
        addresses: Result<AddressBook, AddressesError>,
        list: ListSafehouses,
    ) -> Result<Listing, ListError> {
        let own = address_of(&actor, &addresses).map_err(|no| match no {
            NoSender::NoAddress => ListError::NoAddress,
            NoSender::AddressesNotKnown { reason } => ListError::AddressesNotKnown { reason },
        })?;
        let by = writer(&actor);
        // A session proves its own address, so it has its own mail whatever else is not known.
        let (holders, workspace_not_known) = match &addresses {
            Ok(book) => {
                let reads = book.read_by(&by);
                (reads.holders, reads.not_known)
            }
            Err(error) => (vec![Holder::from(&by)], Some(error.reason.clone())),
        };
        let mut within = None;
        let (address, of, missing) = match list.of {
            Whose::Own => (own, MailOf::Holders(holders), None),
            Whose::Within(scope) => {
                if by != Writer::Me {
                    return Err(ListError::ScopeNotYours);
                }
                within = Some(scope);
                (own, MailOf::Holders(holders), None)
            }
            Whose::Of { address, near } => {
                let book = addresses
                    .as_ref()
                    .map_err(|error| ListError::AddressesNotKnown {
                        reason: error.reason.clone(),
                    })?;
                let near = workspace_of(&own).or(near);
                let (address, missing) = match book.find(&address, near.as_ref()) {
                    Ok(address) => (address, None),
                    Err(error) => match book.in_full(&address) {
                        Some(address) => (address, Some(error)),
                        None => return Err(ListError::Address { error }),
                    },
                };
                let now = book.holder_at(&address);
                if address == own {
                    (address, MailOf::Holders(holders), None)
                } else if let Some(now) = now.as_ref().filter(|it| holders.contains(it)) {
                    // The workspace whose main session asks.
                    (address, MailOf::Holders(vec![now.clone()]), None)
                } else if by == Writer::Me {
                    let of = MailOf::Address {
                        address: address.clone(),
                        now,
                    };
                    (address, of, missing)
                } else if let Some(reason) = workspace_not_known {
                    return Err(ListError::AddressesNotKnown { reason });
                } else {
                    return Err(ListError::NotYours { address });
                }
            }
        };
        Ok(Listing {
            by,
            address,
            of,
            within,
            only: list.only,
            most: list.most.min(self.config.listed),
            missing,
            addresses: addresses.ok(),
            workspace_not_known,
        })
    }

    /// A list of mine says how the last message begins. A session may have no part in that one, or would read it without its
    /// being marked as read.
    pub(super) fn last_for(&self, by: &Writer) -> LastOf {
        match by {
            Writer::Me => LastOf::Beginning {
                characters: self.config.last_characters,
            },
            Writer::Session { .. } => LastOf::LeftOut,
        }
    }

    pub(super) fn list(&self, listing: Listing, mailboxes: &[Mailbox]) -> Step {
        let left = left_in(mailboxes, listing.addresses.as_ref(), &listing.by);
        let holds = |only: &Only, left: &LeftIn| match only {
            Only::Unread => left.unread > 0,
            Only::Waiting => left.waits,
        };
        let among = if listing.only.is_empty() {
            Among::All
        } else {
            let asked = left.iter();
            let asked = asked.filter(|(_, left)| listing.only.iter().all(|only| holds(only, left)));
            Among::Only(asked.map(|(id, _)| id.clone()).collect())
        };
        let is_none = matches!(&among, Among::Only(ids) if ids.is_empty());
        let by = match &listing.within {
            Some(scope) => ListOf::Scope(scope.clone()),
            None => ListOf::Mail(listing.of.clone()),
        };
        let filter = if is_none {
            // Whether the address ever had mail says whether somebody mistyped it.
            ListFilter {
                of: by,
                among: Among::All,
                most: 1,
                last: LastOf::LeftOut,
            }
        } else {
            ListFilter {
                of: by,
                among: among.clone(),
                most: listing.most.saturating_add(1),
                last: self.last_for(&listing.by),
            }
        };
        let stage = Stage::List {
            listing,
            left,
            among,
        };
        Step::Load(Box::new(stage), Wanted::Safehouses { filter })
    }
}

/// What is left to do in the safehouses of `mailboxes`, as `by` lists them. What a session wrote to its own workspace is
/// left to the next main session, and not to that one. A session that ended waits for no answer any more, as
/// `addresses` say.
pub(super) fn left_in<'a>(
    mailboxes: impl IntoIterator<Item = &'a Mailbox>,
    addresses: Option<&AddressBook>,
    by: &Writer,
) -> Left {
    let mut left = Left::new();
    let entries = mailboxes.into_iter().flat_map(Mailbox::entries);
    for entry in entries.filter(|it| *by == Writer::Me || it.is_for(by)) {
        let left = left.entry(entry.safehouse.clone()).or_default();
        left.unread += usize::from(entry.read == Read::Unread);
        let waits = addresses.map_or_else(|| entry.waits(), |it| it.waits(entry));
        left.waits |= waits;
        let is_older = (left.open_question.as_ref()).is_none_or(|(at, _)| entry.position < *at);
        if entry.wants == Wants::AnAnswer && waits && is_older {
            left.open_question = Some((entry.position, entry.message.clone()));
        }
    }
    left
}

pub(super) fn listed(
    listing: Listing,
    left: &Left,
    among: &Among,
    kept: Vec<InList>,
) -> Result<ListedSafehouses, ListError> {
    if kept.is_empty()
        && let Some(error) = listing.missing
    {
        return Err(ListError::Address { error });
    }
    let mut kept: Vec<_> = kept
        .into_iter()
        .filter(|it| match among {
            Among::All => true,
            Among::Only(ids) => ids.contains(id_of(it)),
        })
        .collect();
    let more = kept.len() > listing.most;
    kept.truncate(listing.most);
    let mut safehouses = Vec::new();
    let mut unreadable = Vec::new();
    for place in kept {
        match place {
            InList::Safehouse(safehouse) => safehouses.push(with_left(left, *safehouse)),
            InList::Unreadable { id } => unreadable.push(id),
        }
    }
    Ok(ListedSafehouses {
        of: listing.address,
        safehouses,
        unreadable,
        more,
        workspace_not_known: listing.workspace_not_known,
    })
}

pub(super) fn id_of(place: &InList) -> &SafehouseId {
    match place {
        InList::Safehouse(safehouse) => &safehouse.id,
        InList::Unreadable { id } => id,
    }
}

/// `safehouse` with what is `left` to do in it.
pub(super) fn with_left(left: &Left, safehouse: KeptSafehouse) -> ListedSafehouse {
    let left = left.get(&safehouse.id);
    let open = left.and_then(|it| it.open_question.as_ref());
    ListedSafehouse {
        unread: left.map_or(0, |it| it.unread),
        open_question: open.map(|(_, message)| message.clone()),
        safehouse,
    }
}

pub(super) fn begin_read(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    named: Reference,
) -> Step {
    let (reader, not_known) = match (&actor, addresses) {
        (Actor::Me, _) => (Reader::Everything, None),
        (Actor::Session { address: None, .. }, _) => {
            return Step::done(Answer::Read(Err(ReadError::NoAddress)));
        }
        (Actor::Session { .. }, Ok(addresses)) => {
            let reads = addresses.read_by(&writer(&actor));
            (Reader::These(reads.holders), reads.not_known)
        }
        (Actor::Session { .. }, Err(error)) => {
            let own = Holder::from(&writer(&actor));
            (Reader::These(vec![own]), Some(error.reason))
        }
    };
    let stage = Stage::ToRead {
        named: named.clone(),
        reader: reader.clone(),
        not_known,
    };
    Step::Load(Box::new(stage), Wanted::Safehouse { named, reader })
}

/// The messages of `safehouse` that `reader` sees, and nothing when the message that was `named` is none of them.
pub(super) fn read(
    named: &Reference,
    reader: &Reader,
    safehouse: Option<Box<Safehouse>>,
) -> Result<ReadSafehouse, ReadError> {
    let not_found = || ReadError::NotFound {
        named: named.to_string(),
    };
    let safehouse = safehouse.ok_or_else(not_found)?;
    let messages = safehouse.messages().filter(|it| reader.sees(it));
    let messages: Vec<_> = messages.cloned().collect();
    let is_there = match named {
        Reference::Safehouse(_) => !messages.is_empty(),
        Reference::Message(id) => messages.iter().any(|it| it.id == *id),
        Reference::Number(number) => messages.iter().any(|it| it.id.number() == *number),
    };
    if !is_there {
        return Err(not_found());
    }
    Ok(ReadSafehouse {
        id: safehouse.id().clone(),
        messages,
    })
}
