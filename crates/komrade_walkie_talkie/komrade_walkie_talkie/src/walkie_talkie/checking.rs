//! What a check hands over, and what it marks as read.

use std::collections::BTreeSet;

use komrade_kernel::{Address, MessageId};
use komrade_text::printed_length;

use super::{
    LoadedMailbox, LoadedMessage, NoSender, Stage, Step, WalkieTalkie, Wanted, address_of, writer,
};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::{MailChanges, MailOf};
use crate::delivery::Given;
use crate::mailbox::{Mailbox, Wants};
use crate::message::{Holder, Kind, Message, Reader, Safehouse, Writer, closed_by};
use crate::requests::{
    Actor, Answer, Arrived, CheckError, CheckMail, CheckedMail, HandedMessage, Reference, Sought,
    Then, WaitsForMain,
};
use crate::text::RequestId;

/// What komrade writes around a message in a check but its names, in characters: as text, or as JSON, which is longer.
const AROUND_A_MESSAGE: usize = 400;

/// What it writes of a question whose answer nobody waits for any more.
const THAT_IT_IS_CLOSED: usize = 60;

#[derive(Debug)]
pub(super) struct Checking {
    pub(super) check: CheckMail,
    pub(super) address: Address,
    pub(super) by: Writer,
    /// Why it is not known whether they read the mail of their workspace too.
    workspace_not_known: Option<String>,
    /// Which session reads the mail of their workspace now is found in it, when it is known.
    addresses: Option<AddressBook>,
    /// The workspace they are in, when no main session is known there. Its mailbox is looked at and handed to nobody.
    without_main: Option<Holder>,
    waits_for_main: Option<WaitsForMain>,
}

impl Checking {
    /// The mailboxes that they read, of those that were `loaded`, their own first. What is said of the others is kept
    /// here.
    pub(super) fn take(&mut self, mut loaded: Vec<LoadedMailbox>) -> Result<Mailboxes, CheckError> {
        hand_on(&mut loaded, self.addresses.as_ref());
        let is_without_main = |it: &mut LoadedMailbox| match it {
            LoadedMailbox::Read(mailbox) => self.without_main.as_ref() == Some(mailbox.holder()),
            LoadedMailbox::Unreadable { .. } => false,
        };
        for mailbox in loaded.extract_if(.., is_without_main) {
            if let LoadedMailbox::Read(mailbox) = mailbox {
                self.waits_for_main = waits_for_main(&mailbox, &self.by);
            }
        }
        let (mailboxes, not_read) = mailboxes_of(&self.by, loaded)?;
        if not_read.is_some() {
            self.workspace_not_known = not_read;
        }
        Ok(mailboxes)
    }
}

/// Has the questions in `loaded` be unread again that a main session of before left open, as `addresses` say.
pub(super) fn hand_on(loaded: &mut [LoadedMailbox], addresses: Option<&AddressBook>) {
    let Some(addresses) = addresses else {
        return;
    };
    for mailbox in loaded {
        if let LoadedMailbox::Read(mailbox) = mailbox {
            addresses.hand_on(mailbox);
        }
    }
}

/// The mailboxes that `by` reads, their own first, and why one of a workspace could not be read: a damaged one never
/// keeps them from their own.
pub(super) fn mailboxes_of(
    by: &Writer,
    loaded: Vec<LoadedMailbox>,
) -> Result<(Mailboxes, Option<String>), CheckError> {
    let mut loaded = loaded.into_iter();
    let own = match loaded.next() {
        Some(LoadedMailbox::Read(own)) => own,
        Some(LoadedMailbox::Unreadable { reason, .. }) => {
            return Err(CheckError::NotRead { reason });
        }
        None => Mailbox::empty(by.into()),
    };
    let mut of_workspace = Vec::new();
    let mut not_read = None;
    for mailbox in loaded {
        match mailbox {
            LoadedMailbox::Read(mailbox) => of_workspace.push(mailbox),
            LoadedMailbox::Unreadable { reason, .. } => not_read = Some(reason),
        }
    }
    let mailboxes = Mailboxes {
        by: by.clone(),
        own,
        of_workspace,
    };
    Ok((mailboxes, not_read))
}

fn waits_for_main(mailbox: &Mailbox, by: &Writer) -> Option<WaitsForMain> {
    let Holder::Workspace { address, .. } = mailbox.holder() else {
        return None;
    };
    let unread = mailbox.unread_for(by).count();
    (unread > 0).then(|| WaitsForMain {
        workspace: address.clone(),
        unread,
    })
}

/// The mailboxes that one session reads.
#[derive(Debug)]
pub(super) struct Mailboxes {
    by: Writer,
    /// It knows what its requests were handed, from the others too.
    own: Mailbox,
    of_workspace: Vec<Mailbox>,
}

impl Mailboxes {
    /// What is unread in them for their reader, in the order in which it was kept.
    pub(super) fn unread(&self) -> Vec<&MessageId> {
        let unread = self.unread_with_senders().into_iter();
        unread.map(|(message, _)| message).collect()
    }

    /// The same, each with what whoever wrote it was called then.
    pub(super) fn unread_with_senders(&self) -> Vec<(&MessageId, &Address)> {
        let all = std::iter::once(&self.own).chain(&self.of_workspace);
        let mut unread: Vec<_> = all.flat_map(|it| it.unread_for(&self.by)).collect();
        unread.sort_by_key(|it| it.position);
        unread
            .into_iter()
            .map(|it| (&it.message, &it.from))
            .collect()
    }

    /// The questions among `messages` whose answer nobody waits for any more. One that is open waits in the mailbox that it
    /// went to, whether it was read or not. Of one to a mailbox that is not here nothing is known.
    pub(super) fn closed(&self, messages: &[HandedMessage]) -> Vec<MessageId> {
        let all = || std::iter::once(&self.own).chain(&self.of_workspace);
        let questions = (messages.iter().map(|it| &it.message))
            .filter(|it| matches!(it.kind, Kind::Question { .. }));
        let closed = questions.filter(|question| {
            let mut went_to = all().filter(|it| *it.holder() == question.holder);
            went_to.next().is_some_and(|mailbox| {
                let mut entries = mailbox.entries().iter();
                !entries.any(|it| it.message == question.id && it.wants == Wants::AnAnswer)
            })
        });
        closed.map(|it| it.id.clone()).collect()
    }

    pub(super) fn mark_read(mut self, messages: &[MessageId]) -> Vec<Mailbox> {
        self.own.mark_read(messages, &self.by);
        for mailbox in &mut self.of_workspace {
            mailbox.mark_read(messages, &self.by);
        }
        let mut all = vec![self.own];
        all.extend(self.of_workspace);
        all
    }

    fn hand_over(mut self, request: RequestId, messages: Vec<MessageId>) -> Vec<Mailbox> {
        for mailbox in &mut self.of_workspace {
            mailbox.mark_read(&messages, &self.by);
        }
        self.own.hand_over(request, messages, &self.by);
        let mut all = vec![self.own];
        all.extend(self.of_workspace);
        all
    }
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
    pub(super) fn hand_over(&self, checking: Checking, mailboxes: Mailboxes) -> Step {
        if let Some(handed) = mailboxes.own.handed_to(&checking.check.request) {
            let ids = handed.messages.clone();
            return self.hand_over_these(checking, mailboxes, ids, Again::Before);
        }
        match &checking.check.sought {
            Sought::Unread => {
                let unread = mailboxes.unread().into_iter().cloned().collect();
                self.hand_over_these(checking, mailboxes, unread, Again::New)
            }
            Sought::AnswersTo(question) => {
                let wanted = safehouse_of(question, &checking.by);
                let stage = Stage::ToHandOverAnswers {
                    question: question.clone(),
                    checking,
                    mailboxes,
                };
                Step::Load(Box::new(stage), wanted)
            }
        }
    }

    pub(super) fn hand_over_answers(
        &self,
        question: &MessageId,
        checking: Checking,
        mailboxes: Mailboxes,
        safehouse: Option<&Safehouse>,
    ) -> Step {
        match answers_to(question, &checking.by, safehouse) {
            Ok(answers) => self.hand_over_these(checking, mailboxes, answers, Again::New),
            Err(refused) => Step::done(Answer::Checked(Err(refused))),
        }
    }

    fn hand_over_these(
        &self,
        checking: Checking,
        mailboxes: Mailboxes,
        ids: Vec<MessageId>,
        again: Again,
    ) -> Step {
        let handing = Handing {
            again,
            taken: 0,
            messages: Vec::new(),
            unreadable: Vec::new(),
            next: ids,
        };
        self.hand_over_next(checking, mailboxes, handing)
    }

    /// Reads the next messages, or answers when there are none.
    fn hand_over_next(
        &self,
        checking: Checking,
        mailboxes: Mailboxes,
        mut handing: Handing,
    ) -> Step {
        if handing.next.is_empty() {
            return self.handed_all(checking, mailboxes, handing);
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
            mailboxes,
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
        mailboxes: Mailboxes,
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
                return self.handed_all(checking, mailboxes, handing);
            }
            handing.messages.push(handed);
        }
        // Those that cannot be read stay in front, and never keep the ones after them from coming.
        self.hand_over_next(checking, mailboxes, handing)
    }

    /// Answers a check with what there is to hand over, once it was kept that it was.
    fn handed_all(&self, checking: Checking, mailboxes: Mailboxes, handing: Handing) -> Step {
        let Handing {
            again,
            messages,
            mut unreadable,
            ..
        } = handing;
        let ids: BTreeSet<_> = messages.iter().map(|it| &it.message.id).collect();
        let unread: BTreeSet<_> = unreadable.iter().collect();
        let is_left = |id: &MessageId| !ids.contains(id) && !unread.contains(id);
        let left = mailboxes.unread().into_iter().filter(|it| is_left(it));
        let left = left.count();
        let first = mailboxes.unread().into_iter().filter(|it| ids.contains(it));
        let first = first.cloned().collect();
        let ids: Vec<_> = messages.iter().map(|it| it.message.id.clone()).collect();
        let named = self.config.unreadable_named;
        let more_unreadable = unreadable.len().saturating_sub(named);
        unreadable.truncate(named);
        let checked = CheckedMail {
            address: checking.address.clone(),
            closed: mailboxes.closed(&messages),
            messages,
            unreadable,
            more_unreadable,
            left,
            not_marked: None,
            workspace_not_known: checking.workspace_not_known.clone(),
            waits_for_main: checking.waits_for_main.clone(),
        };
        let marks = checking.check.then == Then::MarkRead && again == Again::New;
        if !marks || ids.is_empty() {
            return Step::done(Answer::Checked(Ok(checked)));
        }
        let changes = MailChanges {
            sent: None,
            mailboxes: mailboxes.hand_over(checking.check.request.clone(), ids),
        };
        Step::Save(
            Box::new(Stage::KeepRead {
                checking,
                checked,
                first,
            }),
            Box::new(changes),
        )
    }

    /// `message` with as much of its body as one check has of it.
    pub(super) fn shortened(&self, message: Message) -> HandedMessage {
        HandedMessage::beginning(message, self.config.body_characters)
    }
}

/// Whoever looks at their mail.
pub(super) struct Looks {
    pub(super) address: Address,
    pub(super) by: Writer,
    pub(super) holders: Vec<Holder>,
    /// As in [`Checking`].
    pub(super) workspace_not_known: Option<String>,
    /// As in [`Checking`].
    pub(super) addresses: Option<AddressBook>,
    /// As in [`Checking`]. It is none of the `holders`.
    without_main: Option<Holder>,
}

pub(super) fn looks(
    actor: &Actor,
    addresses: Result<AddressBook, AddressesError>,
) -> Result<Looks, CheckError> {
    let address = address_of(actor, &addresses).map_err(|error| match error {
        NoSender::NoAddress => CheckError::NoAddress,
        NoSender::AddressesNotKnown { reason } => CheckError::AddressesNotKnown { reason },
    })?;
    let by = writer(actor);
    // A session proves its own address, so it has its own mail whatever else is not known.
    let (holders, workspace_not_known, without_main) = match &addresses {
        Ok(addresses) => {
            let reads = addresses.read_by(&by);
            match addresses.without_main(actor) {
                Ok(without_main) => (reads.holders, reads.not_known, without_main),
                Err(reason) => (reads.holders, Some(reason), None),
            }
        }
        Err(error) => (vec![Holder::from(&by)], Some(error.reason.clone()), None),
    };
    Ok(Looks {
        address,
        by,
        holders,
        workspace_not_known,
        addresses: addresses.ok(),
        without_main,
    })
}

pub(super) fn begin_check(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    check: CheckMail,
) -> Step {
    let Looks {
        address,
        by,
        mut holders,
        workspace_not_known,
        addresses,
        without_main,
    } = match looks(&actor, addresses) {
        Ok(looks) => looks,
        Err(refused) => return Step::done(Answer::Checked(Err(refused))),
    };
    holders.extend(without_main.clone());
    let checking = Checking {
        check,
        address,
        by,
        workspace_not_known,
        addresses,
        without_main,
        waits_for_main: None,
    };
    let of = MailOf::Holders(holders);
    Step::Load(Box::new(Stage::ToCheck(checking)), Wanted::Mailboxes { of })
}

pub(super) fn begin_look(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    sought: Sought,
) -> Step {
    let Looks {
        by,
        holders,
        addresses,
        ..
    } = match looks(&actor, addresses) {
        Ok(looks) => looks,
        Err(refused) => return Step::done(Answer::LookedFor(Err(refused))),
    };
    match sought {
        Sought::Unread => {
            let of = MailOf::Holders(holders);
            Step::Load(
                Box::new(Stage::ToLook { by, addresses }),
                Wanted::Mailboxes { of },
            )
        }
        Sought::AnswersTo(question) => {
            let wanted = safehouse_of(&question, &by);
            Step::Load(Box::new(Stage::ToLookForAnswers { question, by }), wanted)
        }
    }
}

/// Whether something is unread for `by` in the mailboxes that were `loaded`, their own first, but what the agent was just
/// `given`: whoever waits for mail waits for more than that. A damaged one of the workspace
/// brings nothing, and a check says that of it.
pub(super) fn looked(
    by: &Writer,
    loaded: &[LoadedMailbox],
    given: Option<&Given>,
) -> Result<Arrived, CheckError> {
    if let Some(LoadedMailbox::Unreadable { reason, .. }) = loaded.first() {
        return Err(CheckError::NotRead {
            reason: reason.clone(),
        });
    }
    let is_new = |id: &MessageId| given.is_none_or(|it| !it.was_printed(id));
    let has_unread = |it: &LoadedMailbox| match it {
        LoadedMailbox::Read(mailbox) => mailbox.unread_for(by).any(|it| is_new(&it.message)),
        LoadedMailbox::Unreadable { .. } => false,
    };
    Ok(match loaded.iter().any(has_unread) {
        true => Arrived::Yes,
        false => Arrived::NotYet,
    })
}

pub(super) fn looked_for_answers(
    question: &MessageId,
    by: &Writer,
    safehouse: Option<&Safehouse>,
) -> Result<Arrived, CheckError> {
    let answers = answers_to(question, by, safehouse)?;
    Ok(match answers.is_empty() {
        true => Arrived::NotYet,
        false => Arrived::Yes,
    })
}

/// The safehouse of a question that `by` asked.
fn safehouse_of(question: &MessageId, by: &Writer) -> Wanted {
    Wanted::Safehouse {
        named: Reference::Message(question.clone()),
        reader: Reader::These(vec![Holder::from(by)]),
    }
}

/// The answers that `safehouse` has to a question that `by` asked, the first one first. None means that one may still
/// come.
fn answers_to(
    question: &MessageId,
    by: &Writer,
    safehouse: Option<&Safehouse>,
) -> Result<Vec<MessageId>, CheckError> {
    let asked = safehouse.filter(|it| {
        it.message(question)
            .is_some_and(|it| it.by == *by && matches!(it.kind, Kind::Question { .. }))
    });
    let asked = asked.ok_or_else(|| CheckError::NoSuchQuestion {
        question: question.clone(),
    })?;
    let answers = asked.messages().filter(|it| {
        matches!(it.kind, Kind::Answer { .. }) && it.in_reply_to.as_ref() == Some(question)
    });
    let answers: Vec<_> = answers.map(|it| it.id.clone()).collect();
    match closed_by(asked.messages(), question) {
        Some(closed) if answers.is_empty() => Err(CheckError::NoAnswerComes {
            question: question.clone(),
            by: closed.id.clone(),
        }),
        _ => Ok(answers),
    }
}

/// As many characters as a message takes at most in what is printed of a check.
pub(super) fn characters_of(handed: &HandedMessage) -> usize {
    let message = &handed.message;
    let asks = match &message.kind {
        Kind::Question { asks, .. } => THAT_IT_IS_CLOSED + asks.printed(),
        Kind::Note | Kind::Settled { .. } | Kind::Answer { .. } | Kind::Escalation => 0,
    };
    let id = message.id.to_string().len();
    let asked_by = (message.asked_by()).map_or(0, |it| it.to_string().len());
    let names = message.from.to_string().len() + message.to.to_string().len() + asked_by;
    let subject = (message.subject.as_ref()).map_or(0, |it| printed_length(it.as_str()));
    // Its own ID stands there again when it is cut, and it may name the one that it answers, whose ID is as long.
    let around = AROUND_A_MESSAGE + names + 4 * id;
    around + subject + printed_length(message.body.as_str()) + asks
}
