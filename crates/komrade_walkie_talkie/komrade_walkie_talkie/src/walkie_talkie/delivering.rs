//! What an agent is handed as it works, and when that counts as read.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SessionId};

use super::checking::{Looks, Mailboxes, characters_of, looks, mailboxes_of};
use super::waiting::WhoLooks;
use super::{LoadedMailbox, LoadedMessage, Output, Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::{MailChanges, MailOf};
use crate::delivery::{
    Delivery, DeliveryError, DeliveryPrinted, Given, HandedMail, KnownDelivery, Moment, Rest,
    Speaks, TakeDelivery, Takes, ToGive,
};
use crate::events::WalkieTalkieEvent;
use crate::mailbox::Mailbox;
use crate::message::{Holder, Message, Writer};
use crate::requests::{Actor, Answer, HandedMessage};
use crate::text::Body;

/// Names the addresses of one moment: a later one has other ones, or may have. The core alone makes one, so whoever has it
/// asked first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressesAsOf(pub(super) u64);

#[derive(Debug)]
pub(super) struct Delivering {
    take: TakeDelivery,
    addresses: AddressesAsOf,
    session: SessionId,
    address: Address,
    holders: Vec<Holder>,
    workspace_not_known: Option<String>,
}

fn refused(error: DeliveryError) -> Step {
    Step::done(Answer::Delivered(Err(error)))
}

pub(super) fn begin_delivery(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    take: TakeDelivery,
    speaks: Speaks,
    as_of: AddressesAsOf,
    given: &BTreeMap<SessionId, Given>,
) -> Step {
    let looks = match looks(&actor, &addresses) {
        Ok(looks) => looks,
        Err(error) => return refused(DeliveryError::Mail { error }),
    };
    let Looks {
        address,
        by,
        holders,
        workspace_not_known,
        ..
    } = looks;
    let Writer::Session { id: session } = by else {
        return refused(DeliveryError::NotASession);
    };
    match speaks {
        Speaks::ForTheAgent => {}
        Speaks::ForAnother => return refused(DeliveryError::NotItsAgent),
        Speaks::NotKnown { reason } => return refused(DeliveryError::AgentNotKnown { reason }),
    }
    let left = given.get(&session).map(|it| it.left(&holders));
    let left = left.unwrap_or_default();
    let of = MailOf::Holders(holders.iter().cloned().chain(left).collect());
    let delivering = Delivering {
        take,
        addresses: as_of,
        session,
        address,
        holders,
        workspace_not_known,
    };
    let stage = Stage::ToDeliver(delivering);
    Step::Load(Box::new(stage), Wanted::Mailboxes { of })
}

impl WalkieTalkie {
    /// What is known for the agent of `actor`, which asks after each of its steps.
    pub(super) fn takes_delivery(&self, actor: &Actor) -> KnownDelivery {
        match actor {
            Actor::Me => KnownDelivery::Known(Err(DeliveryError::NotASession)),
            Actor::Session {
                id,
                address: Some(address),
            } if self.nothing_for.contains_key(id) => {
                KnownDelivery::Known(Ok(Delivery::nothing(address.clone().into())))
            }
            // One without an address is refused once it asks for its mail.
            Actor::Session { .. } => KnownDelivery::NotKnown {
                addresses: self.addresses,
            },
        }
    }

    /// Something is unread for whoever reads one of these `mailboxes` that holds an unread message.
    pub(super) fn forget_nothing_for(&mut self, mailboxes: &[Mailbox]) {
        for mailbox in mailboxes.iter().filter(|it| !it.unread().is_empty()) {
            self.nothing_for
                .retain(|_, holders| !holders.contains(mailbox.holder()));
        }
    }

    /// Who reads the mail of whom may be another one.
    pub(super) fn other_addresses(&mut self) -> [Output; 2] {
        self.addresses.0 += 1;
        self.nothing_for.clear();
        self.looked_at.clear();
        let who = WhoLooks::Everybody;
        // The names in it are those of the addresses.
        [Output::LookAgain { who }, Output::MyMailChanged]
    }

    pub(super) fn printed(&mut self, actor: &Actor, printed: &DeliveryPrinted) -> Step {
        let Actor::Session { id, .. } = actor else {
            return refused(DeliveryError::NotASession);
        };
        if let Some(given) = self.given.get_mut(id) {
            given.printed(printed);
        }
        Step::done(Answer::PrintedNoted)
    }

    pub(super) fn deliver(
        &mut self,
        mut delivering: Delivering,
        mut loaded: Vec<LoadedMailbox>,
        now: DateTime<Utc>,
    ) -> Step {
        let by = Writer::Session {
            id: delivering.session.clone(),
        };
        let is_left = |it: &mut LoadedMailbox| !delivering.holders.contains(it.holder());
        let left: Vec<_> = loaded.extract_if(.., is_left).collect();
        let mut mailboxes = match mailboxes_of(&by, loaded) {
            Ok((mailboxes, not_read)) => {
                delivering.workspace_not_known = not_read.or(delivering.workspace_not_known);
                mailboxes
            }
            Err(error) => return refused(DeliveryError::Mail { error }),
        };
        let mut is_all_read = delivering.workspace_not_known.is_none();
        for mailbox in left {
            match mailbox {
                LoadedMailbox::Read(mailbox) => mailboxes.left.push(mailbox),
                // Its agent is not told: it is the mail of somebody else now.
                LoadedMailbox::Unreadable { .. } => is_all_read = false,
            }
        }
        let take = &delivering.take;
        let given = self.given.entry(delivering.session.clone());
        let given = given.or_insert_with(|| Given::new(take.agent.clone(), take.turn.clone()));
        if given.is_late(take) {
            let nothing = Delivery::nothing(delivering.address);
            return Step::done(Answer::Delivered(Ok(nothing)));
        }
        given.hear(take, &self.config.delivery, now);
        let unread = mailboxes.unread();
        // What is not read now of a workspace may be unread still.
        if is_all_read {
            let in_left = mailboxes.unread_in_left();
            given.keep_unread(&unread.iter().copied().chain(in_left).collect());
        }
        let limits = &self.config.delivery;
        let give = match (take.takes, take.moment) {
            (Takes::Mail, Moment::Prompt | Moment::ToolBoundary) => given.to_give(&unread, limits),
            // The agent is told that mail waits, and reads it with a check.
            (Takes::Mail, Moment::TurnEnd) => {
                let unread = mailboxes.unread_with_senders();
                let held = given.hold(&delivering.address, &unread, limits);
                let nothing = || Delivery::nothing(delivering.address.clone());
                let delivery = held.map_or_else(nothing, Delivery::Unread);
                return self.keep_seen(delivering, mailboxes, delivery);
            }
            (Takes::Nothing, _) => {
                let nothing = Delivery::nothing(delivering.address.clone());
                return self.keep_seen(delivering, mailboxes, nothing);
            }
        };
        if give.messages.is_empty() {
            return self.delivered(delivering, mailboxes, give, Vec::new(), now);
        }
        let ids = give.messages.clone();
        let stage = Stage::ToDeliverMessages {
            delivering,
            mailboxes,
            give,
        };
        Step::Load(Box::new(stage), Wanted::Messages { ids })
    }

    /// Answers with what there is to give.
    pub(super) fn delivered(
        &mut self,
        delivering: Delivering,
        mailboxes: Mailboxes,
        give: ToGive,
        loaded: Vec<LoadedMessage>,
        now: DateTime<Utc>,
    ) -> Step {
        let mut delivery = HandedMail {
            given_before: give.given_before,
            workspace_not_known: delivering.workspace_not_known.clone(),
            ..HandedMail::nothing(delivering.address.clone())
        };
        let room = delivering.take.characters.min(self.config.check_characters);
        let mut taken = 0;
        let mut comes_next = 0;
        for loaded in loaded {
            let message = match loaded {
                LoadedMessage::Read(message) => *message,
                LoadedMessage::Unreadable { id } => {
                    delivery.unreadable.push(id);
                    continue;
                }
            };
            if comes_next > 0 {
                comes_next += 1;
                continue;
            }
            // The first one is cut to what the agent takes, or it would never come.
            let handed = match delivery.messages.is_empty() {
                true => self.cut_to(message, room),
                false => self.shortened(message),
            };
            let characters = characters_of(&handed);
            if taken + characters > room && !delivery.messages.is_empty() {
                comes_next = 1;
                continue;
            }
            taken += characters;
            delivery.messages.push(handed);
        }
        delivery.rest = match (comes_next, give.waiting) {
            (0, 0) => Rest::Nothing,
            (0, messages) => Rest::WaitsForACheck { messages },
            (next, waiting) => Rest::ComesNext {
                messages: next + waiting,
            },
        };
        if let Some(given) = self.given.get_mut(&delivering.session) {
            let of = &delivering.holders;
            given.give(&delivering.take, of, &mut delivery, taken, now);
        }
        self.keep_seen(delivering, mailboxes, Delivery::Mail(delivery))
    }

    /// Answers with `delivery`, once what the agent went on with is kept as read.
    fn keep_seen(
        &mut self,
        delivering: Delivering,
        mailboxes: Mailboxes,
        delivery: Delivery,
    ) -> Step {
        let Some(given) = self.given.get(&delivering.session) else {
            return Step::done(Answer::Delivered(Ok(delivery)));
        };
        let unread = mailboxes.unread();
        let is_all = unread.iter().all(|it| given.seen().contains(*it))
            && delivering.workspace_not_known.is_none();
        let handed = unread.into_iter().chain(mailboxes.unread_in_left());
        let read = handed.filter(|it| given.seen().contains(*it));
        let read: Vec<MessageId> = read.cloned().collect();
        let leaves = match is_all {
            true => Leaves::Nothing,
            false => Leaves::Mail,
        };
        if read.is_empty() {
            self.remember_nothing(&delivering, leaves);
            return Step::done(Answer::Delivered(Ok(delivery)));
        }
        let changes = MailChanges {
            sent: None,
            mailboxes: mailboxes.mark_read(&read),
        };
        let stage = Stage::KeepDelivered {
            delivering,
            delivery,
            read,
            leaves,
        };
        Step::Save(Box::new(stage), Box::new(changes))
    }

    /// What the agent read is kept as read now.
    pub(super) fn kept_delivered(
        &mut self,
        delivering: &Delivering,
        delivery: Delivery,
        read: Vec<MessageId>,
        leaves: Leaves,
        now: DateTime<Utc>,
    ) -> Step {
        if let Some(given) = self.given.get_mut(&delivering.session) {
            given.kept(&read);
        }
        self.remember_nothing(delivering, leaves);
        let said = read.into_iter().map(|message| {
            Output::Event(WalkieTalkieEvent::MessageHandedOver {
                message,
                to: delivering.address.clone(),
                session: Some(delivering.session.clone()),
                at: now,
            })
        });
        Step::Done(Answer::Delivered(Ok(delivery)), said.collect())
    }

    fn remember_nothing(&mut self, delivering: &Delivering, leaves: Leaves) {
        if leaves == Leaves::Nothing {
            let holders = delivering.holders.clone();
            self.remember_nothing_for(&delivering.session, holders, delivering.addresses);
        }
    }

    /// Nothing is unread for `session`, which reads the mail of `holders` by the addresses `as_of` then.
    pub(super) fn remember_nothing_for(
        &mut self,
        session: &SessionId,
        holders: Vec<Holder>,
        as_of: AddressesAsOf,
    ) {
        let is_settled = self.given.get(session).is_none_or(Given::is_empty);
        // With addresses of before, it may read the mail of a workspace by now.
        if is_settled && as_of == self.addresses {
            self.nothing_for
                .insert(session.clone(), holders.into_iter().collect());
        }
    }

    /// `message` with as much of its body as there is room for, all that komrade writes around it included.
    fn cut_to(&self, message: Message, room: usize) -> HandedMessage {
        let characters = message.body.characters();
        let mut handed = HandedMessage {
            message: Message {
                body: Body::default(),
                ..message.clone()
            },
            cut_of: None,
        };
        let most = room.saturating_sub(characters_of(&handed));
        let beginning = message
            .body
            .beginning(most.min(self.config.body_characters));
        handed.cut_of = (beginning.characters() < characters).then_some(characters);
        handed.message.body = beginning;
        handed
    }
}

/// Whether something is unread after a delivery and what it confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Leaves {
    Nothing,
    Mail,
}
