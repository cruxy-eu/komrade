//! My mailbox as live state.

use std::collections::BTreeSet;

use komrade_kernel::SafehouseId;

use super::listing::{id_of, left_in, with_left};
use super::{LoadedMessage, Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::{Among, InList, ListFilter, ListOf, MailOf};
use crate::mailbox::Mailbox;
use crate::message::{Holder, Writer};
use crate::requests::{Answer, HandedMessage, MyMail, MyMailError};

/// The messages that wait for me, and the safehouses of those that cannot be read.
#[derive(Debug)]
pub(super) struct Waits {
    pub(super) messages: Vec<HandedMessage>,
    pub(super) unreadable: BTreeSet<SafehouseId>,
}

/// My mailbox, with the addresses, which say what I am called and who is gone.
#[derive(Debug)]
pub(super) struct MyMailbox {
    pub(super) addresses: AddressBook,
    pub(super) mailbox: Mailbox,
}

impl WalkieTalkie {
    pub(super) fn mine_newest(&self, mine: MyMailbox, waits: Waits, to_do: Vec<InList>) -> Step {
        let filter = ListFilter {
            of: ListOf::Mail(MailOf::Holders(vec![Holder::Me])),
            last: self.last_for(&Writer::Me),
            among: Among::All,
            // Those with something to do may be among the newest.
            most: self.config.newest_of_mine.saturating_add(to_do.len()),
        };
        let stage = Stage::MineNewest { mine, waits, to_do };
        Step::Load(Box::new(stage), Wanted::Safehouses { filter })
    }

    pub(super) fn mine_to_do(&self, mine: MyMailbox, messages: Vec<LoadedMessage>) -> Step {
        let mut waits = Waits {
            messages: Vec::new(),
            unreadable: BTreeSet::new(),
        };
        let most = self.config.waiting_characters;
        for message in messages {
            match message {
                LoadedMessage::Read(message) => {
                    let message = HandedMessage::beginning(*message, most);
                    waits.messages.push(message);
                }
                LoadedMessage::Unreadable { id } => {
                    let mut entries = mine.mailbox.entries().iter();
                    let entry = entries.find(|it| it.message == id);
                    waits
                        .unreadable
                        .extend(entry.map(|it| it.safehouse.clone()));
                }
            }
        }
        let entries = mine.mailbox.entries().iter();
        let ids: BTreeSet<_> = entries.map(|it| it.safehouse.clone()).collect();
        let filter = ListFilter {
            of: ListOf::Mail(MailOf::Holders(vec![Holder::Me])),
            last: self.last_for(&Writer::Me),
            most: ids.len(),
            among: Among::Only(ids),
        };
        Step::Load(
            Box::new(Stage::MineToDo { mine, waits }),
            Wanted::Safehouses { filter },
        )
    }
}

pub(super) fn begin_mine(addresses: Result<AddressBook, AddressesError>) -> Step {
    match addresses {
        Ok(addresses) => Step::Load(
            Box::new(Stage::ToMine { addresses }),
            Wanted::Mailbox { holder: Holder::Me },
        ),
        Err(AddressesError { reason }) => {
            Step::done(Answer::Mine(Err(MyMailError::AddressesNotKnown { reason })))
        }
    }
}

pub(super) fn mine_that_wait(addresses: AddressBook, mailbox: Mailbox) -> Step {
    let entries = mailbox.entries().iter();
    let waits = entries.filter(|it| addresses.waits(it));
    let ids = waits.map(|it| it.message.clone()).collect();
    let mine = MyMailbox { addresses, mailbox };
    Step::Load(
        Box::new(Stage::MineThatWait { mine }),
        Wanted::Messages { ids },
    )
}

pub(super) fn my_mail(
    mine: MyMailbox,
    waits: Waits,
    to_do: Vec<InList>,
    newest: Vec<InList>,
    most: usize,
) -> MyMail {
    let ids: BTreeSet<_> = to_do.iter().map(|it| id_of(it).clone()).collect();
    let others = newest.into_iter().filter(|it| !ids.contains(id_of(it)));
    let left = left_in([&mine.mailbox], Some(&mine.addresses), &Writer::Me);
    let mut mine = MyMail {
        unread: mine.mailbox.unread().count(),
        me: mine.addresses.my_address(),
        waits: waits.messages,
        safehouses: Vec::new(),
        unreadable: waits.unreadable,
    };
    for place in to_do.into_iter().chain(others.take(most)) {
        match place {
            InList::Safehouse(safehouse) => mine.safehouses.push(with_left(&left, *safehouse)),
            InList::Unreadable { id } => drop(mine.unreadable.insert(id)),
        }
    }
    mine
}
