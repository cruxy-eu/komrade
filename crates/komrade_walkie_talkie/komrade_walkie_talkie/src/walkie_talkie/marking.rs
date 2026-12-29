//! What I mark as read without being handed it: HQ shows me my mail by itself.

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId};

use super::{NoSender, Output, Stage, Step, Wanted, address_of};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::MailChanges;
use crate::events::WalkieTalkieEvent;
use crate::mailbox::Mailbox;
use crate::message::{Holder, Writer};
use crate::requests::{Actor, Answer, MarkError, MarkRead};

#[derive(Debug)]
pub(super) struct Marking {
    mark: MarkRead,
    me: Address,
}

pub(super) fn begin_mark(
    actor: &Actor,
    addresses: &Result<AddressBook, AddressesError>,
    mark: MarkRead,
) -> Step {
    let refused = |error| Step::done(Answer::Marked(Err(error)));
    if *actor != Actor::Me {
        return refused(MarkError::NotYours);
    }
    let me = match address_of(actor, addresses) {
        Ok(me) => me,
        Err(NoSender::NoAddress) => return refused(MarkError::NotYours),
        Err(NoSender::AddressesNotKnown { reason }) => {
            return refused(MarkError::AddressesNotKnown { reason });
        }
    };
    Step::Load(
        Box::new(Stage::ToMark(Marking { mark, me })),
        Wanted::Mailbox { holder: Holder::Me },
    )
}

/// Marks what is unread of that in `mailbox`, also what cannot be read: it was shown that it cannot.
pub(super) fn mark(marking: Marking, mut mailbox: Mailbox) -> Step {
    let shown = mailbox
        .unread_for(&Writer::Me)
        .filter(|it| match &marking.mark {
            MarkRead::Safehouse { safehouse, up_to } => {
                it.safehouse == *safehouse && it.position <= *up_to
            }
            MarkRead::Messages { messages } => messages.contains(&it.message),
        });
    let read: Vec<_> = shown.map(|it| it.message.clone()).collect();
    if read.is_empty() {
        return Step::done(Answer::Marked(Ok(())));
    }
    mailbox.mark_read(&read, &Writer::Me);
    let changes = MailChanges {
        sent: None,
        mailboxes: vec![mailbox],
    };
    Step::Save(
        Box::new(Stage::KeepMarked {
            me: marking.me,
            read,
        }),
        Box::new(changes),
    )
}

pub(super) fn marked(me: &Address, read: Vec<MessageId>, now: DateTime<Utc>) -> Step {
    let events = read.into_iter().map(|message| {
        Output::Event(WalkieTalkieEvent::MessageHandedOver {
            message,
            to: me.clone(),
            session: None,
            at: now,
        })
    });
    Step::Done(Answer::Marked(Ok(())), events.collect())
}
