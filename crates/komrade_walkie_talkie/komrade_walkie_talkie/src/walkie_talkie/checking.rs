//! What a check hands over, and what it marks as read.

use std::collections::BTreeSet;

use komrade_kernel::{Address, MessageId};

use super::{LoadedMessage, NoSender, Stage, Step, WalkieTalkie, Wanted, address_of, holder};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::MailChanges;
use crate::mailbox::Mailbox;
use crate::message::{Holder, Kind, Message};
use crate::requests::{Actor, Answer, CheckError, CheckMail, CheckedMail, HandedMessage, Then};
use crate::text::printed;

/// What komrade writes around a message in a check but its names, in characters: as text, or as JSON, which is longer.
const AROUND_A_MESSAGE: usize = 400;

/// The same around an answer to choose from.
const AROUND_AN_OPTION: usize = 16;

#[derive(Debug)]
pub(super) struct Checking {
    pub(super) check: CheckMail,
    pub(super) address: Address,
    pub(super) holder: Holder,
}

/// What one check hands over, as far as it was read.
#[derive(Debug)]
pub(super) struct Handing {
    pub(super) again: Again,
    /// The characters of the messages.
    pub(super) taken: usize,
    pub(super) messages: Vec<HandedMessage>,
    pub(super) unreadable: Vec<MessageId>,
    /// Those after them, which are read while there is room.
    pub(super) next: Vec<MessageId>,
}

/// Whether a request was handed these messages before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Again {
    Before,
    New,
}

impl WalkieTalkie {
    pub(super) fn hand_over(&self, checking: Checking, mailbox: Mailbox) -> Step {
        let (ids, again) = match mailbox.handed_to(&checking.check.request) {
            Some(handed) => (handed.messages.clone(), Again::Before),
            None => {
                let unread = mailbox.unread().map(|it| it.message.clone());
                (unread.collect(), Again::New)
            }
        };
        let handing = Handing {
            again,
            taken: 0,
            messages: Vec::new(),
            unreadable: Vec::new(),
            next: ids,
        };
        self.hand_over_next(checking, mailbox, handing)
    }

    /// Reads the next messages, or answers when there are none.
    fn hand_over_next(&self, checking: Checking, mailbox: Mailbox, mut handing: Handing) -> Step {
        if handing.next.is_empty() {
            return self.handed_all(checking, mailbox, handing);
        }
        let ids = match handing.again {
            Again::Before => std::mem::take(&mut handing.next),
            Again::New => {
                // More than these are never handed over, however short they are.
                let most = self.characters(&checking.check) / AROUND_A_MESSAGE + 1;
                let after = handing.next.split_off(most.min(handing.next.len()));
                std::mem::replace(&mut handing.next, after)
            }
        };
        let stage = Stage::ToHandOver {
            checking,
            mailbox,
            handing,
        };
        Step::Load(Box::new(stage), Wanted::Messages { ids })
    }

    fn characters(&self, check: &CheckMail) -> usize {
        check.characters.min(self.config.check_characters)
    }

    pub(super) fn handed_over(
        &self,
        checking: Checking,
        mailbox: Mailbox,
        mut handing: Handing,
        loaded: Vec<LoadedMessage>,
    ) -> Step {
        let room = self.characters(&checking.check);
        for loaded in loaded {
            let message = match loaded {
                LoadedMessage::Read(message) => *message,
                LoadedMessage::Unreadable { id } => {
                    handing.unreadable.push(id);
                    continue;
                }
            };
            let handed = self.shortened(message);
            handing.taken += characters_of(&handed);
            let is_full = handing.taken > room && !handing.messages.is_empty();
            if handing.again == Again::New && is_full {
                return self.handed_all(checking, mailbox, handing);
            }
            handing.messages.push(handed);
        }
        // Those that cannot be read stay in front, and never keep the ones after them from coming.
        self.hand_over_next(checking, mailbox, handing)
    }

    /// Answers a check with what there is to hand over, once it was kept that it was.
    fn handed_all(&self, checking: Checking, mut mailbox: Mailbox, handing: Handing) -> Step {
        let Handing {
            again,
            messages,
            mut unreadable,
            ..
        } = handing;
        let ids: BTreeSet<_> = messages.iter().map(|it| &it.message.id).collect();
        let unread: BTreeSet<_> = unreadable.iter().collect();
        let is_left = |id: &MessageId| !ids.contains(id) && !unread.contains(id);
        let left = mailbox.unread().filter(|it| is_left(&it.message)).count();
        let ids: Vec<_> = messages.iter().map(|it| it.message.id.clone()).collect();
        let named = self.config.unreadable_named;
        let more_unreadable = unreadable.len().saturating_sub(named);
        unreadable.truncate(named);
        let checked = CheckedMail {
            address: checking.address.clone(),
            messages,
            unreadable,
            more_unreadable,
            left,
            not_marked: None,
        };
        let marks = checking.check.then == Then::MarkRead && again == Again::New;
        if !marks || ids.is_empty() {
            return Step::done(Answer::Checked(Ok(checked)));
        }
        mailbox.hand_over(checking.check.request.clone(), ids);
        let changes = MailChanges {
            sent: None,
            mailboxes: vec![mailbox],
        };
        Step::Save(
            Box::new(Stage::KeepRead { checking, checked }),
            Box::new(changes),
        )
    }

    /// `message` with as much of its body as one check has of it.
    fn shortened(&self, message: Message) -> HandedMessage {
        let beginning = message.body.beginning(self.config.body_characters);
        let characters = message.body.characters();
        HandedMessage {
            cut_of: (beginning.characters() < characters).then_some(characters),
            message: Message {
                body: beginning,
                ..message
            },
        }
    }
}

pub(super) fn begin_check(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    check: CheckMail,
) -> Step {
    let refused = |error| Step::done(Answer::Checked(Err(error)));
    let address = match address_of(&actor, &addresses) {
        Ok(address) => address,
        Err(NoSender::NoAddress) => return refused(CheckError::NoAddress),
        Err(NoSender::AddressesNotKnown { reason }) => {
            return refused(CheckError::AddressesNotKnown { reason });
        }
    };
    let holder = holder(&actor);
    let checking = Checking {
        check,
        address,
        holder: holder.clone(),
    };
    Step::Load(
        Box::new(Stage::ToCheck(checking)),
        Wanted::Mailbox { holder },
    )
}

/// As many characters as a message takes at most in what is printed of a check.
fn characters_of(handed: &HandedMessage) -> usize {
    let message = &handed.message;
    let options = match &message.kind {
        Kind::Question {
            options: Some(options),
        } => (options.iter().map(|it| AROUND_AN_OPTION + printed(it))).sum(),
        Kind::Question { options: None } | Kind::Note | Kind::Answer { .. } | Kind::Escalation => 0,
    };
    let id = message.id.to_string().len();
    let asked_by = (message.asked_by()).map_or(0, |it| it.to_string().len());
    let names = message.from.to_string().len() + message.to.to_string().len() + asked_by;
    let subject = (message.subject.as_ref()).map_or(0, |it| printed(it.as_str()));
    // Its own ID stands there again when it is cut, and it may name the one that it answers, whose ID is as long.
    let around = AROUND_A_MESSAGE + names + 4 * id;
    around + subject + printed(message.body.as_str()) + options
}
