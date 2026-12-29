//! My mailbox as live state.

use std::collections::BTreeSet;

use super::listing::{id_of, unread_in, with_unread};
use super::{Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::{Among, InList, ListFilter, ListOf, MailOf};
use crate::mailbox::Mailbox;
use crate::message::{Holder, Writer};
use crate::requests::{Answer, MyMail, MyMailError};

/// My mailbox, with the addresses, which say what I am called.
#[derive(Debug)]
pub(super) struct MyMailbox {
    pub(super) addresses: AddressBook,
    pub(super) mailbox: Mailbox,
}

impl WalkieTalkie {
    pub(super) fn mine_unread(&self, mine: MyMailbox) -> Step {
        let unread = mine.mailbox.unread().iter();
        let ids: BTreeSet<_> = unread.map(|it| it.safehouse.clone()).collect();
        let filter = ListFilter {
            of: ListOf::Mail(MailOf::Holders(vec![Holder::Me])),
            last: self.last_for(&Writer::Me),
            most: ids.len(),
            among: Among::Only(ids),
        };
        Step::Load(
            Box::new(Stage::MineUnread { mine }),
            Wanted::Safehouses { filter },
        )
    }

    pub(super) fn mine_newest(&self, mine: MyMailbox, unread: Vec<InList>) -> Step {
        let filter = ListFilter {
            of: ListOf::Mail(MailOf::Holders(vec![Holder::Me])),
            last: self.last_for(&Writer::Me),
            among: Among::All,
            // Those with something unread may be among the newest.
            most: self.config.newest_of_mine.saturating_add(unread.len()),
        };
        Step::Load(
            Box::new(Stage::MineNewest { mine, unread }),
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

pub(super) fn my_mail(
    mine: MyMailbox,
    unread: Vec<InList>,
    newest: Vec<InList>,
    most: usize,
) -> MyMail {
    let ids: BTreeSet<_> = unread.iter().map(|it| id_of(it).clone()).collect();
    let others = newest.into_iter().filter(|it| !ids.contains(id_of(it)));
    let counts = unread_in([&mine.mailbox], &Writer::Me);
    let mut mine = MyMail {
        unread: mine.mailbox.unread().len(),
        me: mine.addresses.my_address(),
        safehouses: Vec::new(),
        unreadable: BTreeSet::new(),
    };
    for place in unread.into_iter().chain(others.take(most)) {
        match place {
            InList::Safehouse(safehouse) => mine.safehouses.push(with_unread(&counts, *safehouse)),
            InList::Unreadable { id } => drop(mine.unreadable.insert(id)),
        }
    }
    mine
}
