//! What is sent: a message, a question, a reply and what settles a question, and the first answer to a request that comes
//! again.

use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use komrade_kernel::{
    Address, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};

use super::{Mine, NoSender, Stage, Step, ToSend, WalkieTalkie, Wanted, address_of};
use crate::addresses::{AddressBook, AddressesError, SessionStands};
use crate::asks::Asks;
use crate::contracts::{MailBook, MailChanges, NewMessage};
use crate::events::Moved;
use crate::mailbox::{Entry, Read, Wants};
use crate::message::{
    BareKind, Comes, Draft, Holder, Kind, Message, NotClosedError, Safehouse, Says, Settled,
    Writer, wants_answer_of,
};
use crate::requests::{
    Actor, Answer, AskQuestion, Asked, MessageReference, Reaches, ReplyToMessage, SendError,
    SendMessage, Sent, SettleQuestion, Settles,
};
use crate::scope::Filed;
use crate::text::{Body, RequestId, Subject};

#[derive(Debug)]
pub(super) struct Unsent {
    pub(super) writes: Writes,
    pub(super) actor: Actor,
    pub(super) addresses: Result<AddressBook, AddressesError>,
}

/// What somebody wants to send.
#[derive(Debug)]
pub(super) enum Writes {
    Message(SendMessage),
    GoesOn(GoesOn),
}

impl Writes {
    pub(super) fn request(&self) -> &RequestId {
        match self {
            Self::Message(message) => &message.request,
            Self::GoesOn(goes_on) => goes_on.request(),
        }
    }
}

/// What goes on from one message, which it names, and goes to whoever is at the other end of that.
#[derive(Debug)]
pub(super) enum GoesOn {
    Reply(ReplyToMessage),
    Settle(SettleQuestion),
    Instead(AskInstead),
}

impl GoesOn {
    pub(super) fn request(&self) -> &RequestId {
        match self {
            Self::Reply(reply) => &reply.request,
            Self::Settle(settle) => &settle.request,
            Self::Instead(instead) => &instead.request,
        }
    }

    fn from(&self) -> &MessageReference {
        match self {
            Self::Reply(reply) => &reply.message,
            Self::Settle(settle) => &settle.question,
            Self::Instead(instead) => &instead.question,
        }
    }
}

/// A question that takes the place of another one.
#[derive(Debug)]
pub(super) struct AskInstead {
    request: RequestId,
    question: MessageReference,
    to: Option<String>,
    subject: Subject,
    body: Body,
    asks: Box<Asks>,
}

#[derive(Debug)]
pub(super) struct GoingOn {
    pub(super) writes: GoesOn,
    pub(super) from: Address,
    pub(super) by: Writer,
    pub(super) addresses: AddressBook,
}

/// What is sent, once it is known what it goes on from.
#[derive(Debug)]
pub(super) enum Written {
    Message(SendMessage),
    GoesOn {
        writes: GoesOn,
        on: MessageId,
        safehouse: Box<Safehouse>,
        /// Whose mailbox has what it answers, when it is an answer.
        asked: Option<Holder>,
        /// What says there that somebody went on without this answer.
        went_on: Option<MessageId>,
    },
}

impl Written {
    pub(super) fn request(&self) -> &RequestId {
        match self {
            Self::Message(message) => &message.request,
            Self::GoesOn { writes, .. } => writes.request(),
        }
    }
}

#[derive(Debug)]
pub(super) struct Sending {
    pub(super) written: Written,
    pub(super) from: Address,
    pub(super) by: Writer,
    pub(super) to: Recipient,
    /// The senders whose workspace ended are found in it.
    pub(super) addresses: AddressBook,
}

/// Whom a message goes to, and what they are called now.
#[derive(Debug)]
pub(super) struct Recipient {
    holder: Holder,
    address: Address,
}

impl WalkieTalkie {
    /// Decides on a message that was not sent before.
    pub(super) fn send(
        &mut self,
        sending: Sending,
        found: ToSend,
        now: DateTime<Utc>,
    ) -> Result<Step, SendError> {
        let Sending {
            written,
            from,
            by,
            to,
            addresses,
        } = sending;
        let reader = addresses.reader(&by);
        let reads = addresses.read_by(&by);
        // A question to a workspace is taken back all the same by whoever is its main session since.
        let settles = matches!(
            written,
            Written::GoesOn {
                writes: GoesOn::Settle(_),
                ..
            }
        );
        if !settles && reads.holders.contains(&to.holder) {
            return Err(SendError::ToYourself {
                address: to.address,
            });
        }
        let went_on = match &written {
            Written::GoesOn { went_on, .. } => went_on.clone(),
            Written::Message(_) => None,
        };
        let (writes, goes_on) = match written {
            Written::Message(message) => {
                let goes_on = match &message.within {
                    None => None,
                    Some(id) => {
                        let last = found.within.and_then(|safehouse| {
                            let last = safehouse.messages().rev().find(|it| reader.sees(it));
                            let last = last?.id.clone();
                            Some((safehouse, last))
                        });
                        Some(last.ok_or_else(|| match reads.not_known {
                            Some(reason) => SendError::AddressesNotKnown { reason },
                            None => SendError::NoSuchSafehouse {
                                safehouse: id.clone(),
                            },
                        })?)
                    }
                };
                (Writes::Message(message), goes_on)
            }
            Written::GoesOn {
                writes,
                on,
                safehouse,
                ..
            } => (Writes::GoesOn(writes), Some((*safehouse, on))),
        };
        let within = goes_on.as_ref().map(|(safehouse, _)| safehouse);
        let mut mailbox = found.mailbox;
        let before = within.map_or(0, Safehouse::count);
        let is_mine = by == Writer::Me
            || to.holder == Holder::Me
            || within
                .is_some_and(|safehouse| safehouse.messages().any(|it| it.concerns(&Holder::Me)));
        let book = match found.book {
            Some(book) => book.next(),
            None => MailBook {
                mark: self.fresh.clone(),
                last: NonZeroU64::MIN,
            },
        };
        let draft = |request, typed_to, body| Draft {
            id: MessageId::new(book.mark.clone(), book.last),
            from,
            by: by.clone(),
            to: to.address,
            holder: to.holder,
            typed_to,
            body,
            request,
            sent_at: now,
        };
        let message = match (writes, goes_on) {
            (Writes::Message(message), goes_on) => {
                let draft = draft(message.request, Some(message.to), message.body);
                match goes_on {
                    None => Safehouse::open(draft, message.says, message.subject),
                    Some((safehouse, last)) => safehouse
                        .go_on(&last, draft, message.says, message.subject)
                        .map_err(|error| SendError::NoSuchSafehouse {
                            safehouse: error.safehouse,
                        })?,
                }
            }
            (Writes::GoesOn(writes), Some((safehouse, on))) => match writes {
                GoesOn::Reply(reply) => safehouse
                    .answer(&on, draft(reply.request, None, reply.body.into()))
                    .map_err(|_| SendError::NoSuchMessage {
                        message: reply.message,
                    })?,
                GoesOn::Settle(settle) => {
                    let (how, said) = settled(settle.settles);
                    safehouse
                        .settle(&on, draft(settle.request, None, said), how)
                        .map_err(not_closed)?
                }
                GoesOn::Instead(instead) => {
                    let draft = draft(instead.request, instead.to, instead.body);
                    safehouse
                        .ask_instead(&on, draft, instead.asks, instead.subject)
                        .map_err(not_closed)?
                }
            },
            (Writes::GoesOn(writes), None) => {
                return Err(SendError::NoSuchMessage {
                    message: writes.from().clone(),
                });
            }
        };
        let own_question = message.closes().filter(|_| message.asked_by().is_none());
        if let Some(question) = own_question {
            // Whoever was asked has the question in the same mailbox that this comes to.
            mailbox.close(question);
        }
        if let Writer::Session { id } = &by {
            // Whoever took a question gets its answer: without it, the question would stay open for ever. So it is with an
            // escalation, whose sender stands still until then, and with a question that nobody has to answer any more.
            let closes = matches!(
                message.kind,
                Kind::Answer {
                    comes: Comes::First
                } | Kind::Settled { .. }
            );
            let most = self.config.messages_in_a_safehouse;
            if before >= most && !closes {
                return Err(SendError::SafehouseFull { most });
            }
            self.check_sends(id, now)?;
            let most = self.config.entries_in_a_mailbox;
            if mailbox.entries().len() >= most {
                mailbox.drop_questions_of(|it| addresses.is_gone(&it.by, &it.from));
            }
            let is_full = mailbox.entries().len() >= most;
            if is_full && message.holder != Holder::Me && !closes {
                return Err(SendError::MailboxFull {
                    address: message.to,
                    most,
                });
            }
        }
        mailbox.receive(Entry {
            message: message.id.clone(),
            safehouse: message.safehouse.clone(),
            from: message.from.clone(),
            by: message.by.clone(),
            position: book.last.get(),
            read: Read::Unread,
            wants: wants(&message.kind),
        });
        let mut mailboxes = vec![mailbox];
        let sent = sent(&message, &addresses);
        let dealt_with = sent.closes.as_ref().or(went_on.as_ref());
        if let (Some(message), Some(mut asked)) = (dealt_with, found.asked) {
            asked.close(message);
            mailboxes.push(asked);
        }
        let stage = Stage::KeepSent {
            request: message.request.clone(),
            sent,
            moved: moved(&message),
            position: book.last.get(),
            filed: Box::new(Filed::from(&message)),
            by,
            mine: if is_mine {
                Mine::Changed
            } else {
                Mine::Untouched
            },
        };
        let changes = MailChanges {
            sent: Some(NewMessage { book, message }),
            mailboxes,
        };
        Ok(Step::Save(Box::new(stage), Box::new(changes)))
    }

    /// Whether `session` may send one more now.
    fn check_sends(&mut self, session: &SessionId, now: DateTime<Utc>) -> Result<(), SendError> {
        let within = self.config.sends_within;
        self.sends.retain(|_, sends| {
            // A clock that was set back leaves moments that are still to come: they would hold the session for as long.
            sends.retain(|sent| *sent <= now && now.signed_duration_since(sent) < within);
            !sends.is_empty()
        });
        let most = self.config.sends;
        match self.sends.get(session) {
            Some(sends) if sends.len() >= most => Err(SendError::TooMany {
                most,
                again_at: sends[sends.len() - most] + within,
            }),
            _ => Ok(()),
        }
    }
}

/// The workspace that the short forms of `address` start from.
pub(super) fn workspace_of(address: &Address) -> Option<WorkspaceAddress> {
    match address {
        Address::Name { .. } => None,
        Address::Workspace { workspace } | Address::Session { workspace, .. } => {
            Some(workspace.clone())
        }
    }
}

pub(super) fn refused(error: SendError) -> Step {
    Step::done(Answer::Sent(Err(error)))
}

/// What sends `question`.
pub(super) fn as_writes(question: AskQuestion) -> Writes {
    let AskQuestion {
        request,
        asked,
        question,
        asks,
    } = question;
    let (subject, body) = (question.subject, question.body);
    match asked {
        Asked::Somebody { to, within } => Writes::Message(SendMessage {
            request,
            to,
            near: None,
            says: Says::Question { asks },
            subject,
            body,
            within,
        }),
        Asked::InsteadOf { question, to } => Writes::GoesOn(GoesOn::Instead(AskInstead {
            request,
            question,
            to,
            subject,
            body,
            asks,
        })),
    }
}

/// How a question is settled, and what its asker says of that.
fn settled(settles: Settles) -> (Settled, Body) {
    match settles {
        Settles::TakesBack { because } => {
            let because = because.map(Body::from).unwrap_or_default();
            (Settled::TakenBack, because)
        }
        Settles::WentOn { with, took } => (Settled::WentOn { took }, with.into()),
    }
}

fn not_closed(error: NotClosedError) -> SendError {
    SendError::NotClosed { error }
}

pub(super) fn begin_send(unsent: Unsent) -> Step {
    let wanted = Wanted::SentBefore {
        by: writer(&unsent.actor),
        request: unsent.writes.request().clone(),
    };
    Step::Load(Box::new(Stage::BeforeSending(unsent)), wanted)
}

pub(super) fn writer(actor: &Actor) -> Writer {
    match actor {
        Actor::Me => Writer::Me,
        Actor::Session { id, .. } => Writer::Session { id: id.clone() },
    }
}

/// The first answer to a request that comes again, whatever became of the sender, the recipient and the limits since.
pub(super) fn sent_before(before: &Message, unsent: &Unsent) -> Result<Sent, SendError> {
    let is_the_same = match &unsent.writes {
        Writes::Message(message) => is_the_same(before, message),
        Writes::GoesOn(GoesOn::Reply(reply)) => is_the_same_reply(before, reply),
        Writes::GoesOn(GoesOn::Settle(settle)) => settles_the_same(before, settle),
        Writes::GoesOn(GoesOn::Instead(instead)) => asks_the_same_instead(before, instead),
    };
    if !is_the_same {
        return Err(SendError::RequestUsed {
            request: unsent.writes.request().clone(),
        });
    }
    Ok(match &unsent.addresses {
        Ok(addresses) => sent(before, addresses),
        Err(_) => sent_to_whoever_was_there(before),
    })
}

pub(super) fn send_new(unsent: Unsent) -> Result<Step, SendError> {
    let Unsent {
        writes,
        actor,
        addresses,
    } = unsent;
    let from = address_of(&actor, &addresses).map_err(|no| match no {
        NoSender::NoAddress => SendError::NoAddress,
        NoSender::AddressesNotKnown { reason } => SendError::AddressesNotKnown { reason },
    })?;
    let addresses = addresses.map_err(|error| SendError::AddressesNotKnown {
        reason: error.reason,
    })?;
    let by = writer(&actor);
    let message = match writes {
        Writes::Message(message) => message,
        Writes::GoesOn(writes) => {
            let wanted = Wanted::Safehouse {
                named: writes.from().clone().into(),
                reader: addresses.reader(&by),
            };
            let going_on = GoingOn {
                writes,
                from,
                by,
                addresses,
            };
            return Ok(Step::Load(Box::new(Stage::ToGoOn(going_on)), wanted));
        }
    };
    let near = workspace_of(&from).or_else(|| message.near.clone());
    let (holder, address) = addresses
        .recipient(&message.to, near.as_ref())
        .map_err(|error| SendError::Address { error })?;
    if let Says::Question { asks } = &message.says {
        can_be_decided(asks, &by, &holder)?;
    }
    Ok(load_to_send(Sending {
        written: Written::Message(message),
        from,
        by,
        to: Recipient { holder, address },
        addresses,
    }))
}

/// Refuses a question of an agent to me that does not say what I need to decide on it.
fn can_be_decided(asks: &Asks, by: &Writer, asked: &Holder) -> Result<(), SendError> {
    match (by, asked) {
        (Writer::Session { .. }, Holder::Me) => match asks.lacks() {
            lacks if lacks.is_empty() => Ok(()),
            lacks => Err(SendError::GoesBack { lacks }),
        },
        _ => Ok(()),
    }
}

/// Goes on from a message of `safehouse`: to whoever wrote that, or to whom the sender wrote it themselves.
pub(super) fn go_on_in(
    going_on: GoingOn,
    safehouse: Option<Box<Safehouse>>,
) -> Result<Step, SendError> {
    let GoingOn {
        writes,
        from,
        by,
        addresses,
    } = going_on;
    let no_such_message = || match addresses.read_by(&by).not_known {
        Some(reason) => SendError::AddressesNotKnown { reason },
        None => SendError::NoSuchMessage {
            message: writes.from().clone(),
        },
    };
    let safehouse = safehouse.ok_or_else(no_such_message)?;
    let reader = addresses.reader(&by);
    let message = (safehouse.messages())
        .find(|it| writes.from().names(&it.id) && reader.sees(it))
        .ok_or_else(no_such_message)?;
    match &writes {
        GoesOn::Reply(_) | GoesOn::Settle(_) => {}
        GoesOn::Instead(instead) => {
            let question = safehouse.open_question_of(&by, &message.id);
            let question = question.map_err(not_closed)?;
            if let Some(to) = &instead.to {
                let (holder, _) = addresses
                    .recipient(to, workspace_of(&from).as_ref())
                    .map_err(|error| SendError::Address { error })?;
                if holder != question.holder {
                    return Err(SendError::AskedOfAnother {
                        asked: question.to.clone(),
                    });
                }
            }
            can_be_decided(&instead.asks, &by, &question.holder)?;
        }
    }
    let (holder, last) = if message.by == by {
        (message.holder.clone(), &message.to)
    } else {
        (Holder::from(&message.by), &message.from)
    };
    let address = match (addresses.last_of(&holder, last), &writes) {
        (Ok(address), _) => address,
        // Nobody has to be there for a question to be settled, and somebody may wait for its answer until it is.
        (Err(_), GoesOn::Settle(_)) => last.clone(),
        (Err(error), _) => return Err(SendError::Address { error }),
    };
    let went_on = safehouse.went_on_without(message, &by);
    let went_on = went_on.map(|it| it.id.clone());
    let answers = wants_answer_of(message, &by) || went_on.is_some();
    let asked = answers.then(|| message.holder.clone());
    let written = Written::GoesOn {
        on: message.id.clone(),
        asked,
        went_on,
        writes,
        safehouse,
    };
    Ok(load_to_send(Sending {
        written,
        from,
        by,
        to: Recipient { holder, address },
        addresses,
    }))
}

fn load_to_send(sending: Sending) -> Step {
    let (asked, within) = match &sending.written {
        Written::Message(message) => (None, message.within.clone()),
        Written::GoesOn { asked, .. } => (asked.clone(), None),
    };
    let wanted = Wanted::ToSend {
        to: sending.to.holder.clone(),
        asked,
        within,
        reader: sending.addresses.reader(&sending.by),
    };
    Step::Load(Box::new(Stage::ToSend(sending)), wanted)
}

/// Whether `message` is the one that was sent `before` with the same request.
///
/// The recipient is not looked up again: a short form can mean somebody else by now, or nobody.
fn is_the_same(before: &Message, message: &SendMessage) -> bool {
    let opened = SafehouseId::opened_by(&before.id);
    before.subject.as_ref() == Some(&message.subject)
        && before.body == message.body
        && before.kind == Kind::from(message.says.clone())
        && before.safehouse == *message.within.as_ref().unwrap_or(&opened)
        && is_to_the_same(before, &message.to)
}

/// Whether `before` was written to what `typed` means. A reply was written to nobody by name.
fn is_to_the_same(before: &Message, typed: &str) -> bool {
    (before.typed_to.as_deref()).is_some_and(|before| before == typed)
        || (before.typed_to.is_some() && typed.parse().is_ok_and(|to: Address| before.to == to))
}

fn is_the_same_reply(before: &Message, reply: &ReplyToMessage) -> bool {
    // Nothing else but what settles a question is without a subject.
    before.subject.is_none()
        && !matches!(before.kind, Kind::Settled { .. })
        && goes_on_from(before, &reply.message)
        && before.body == *reply.body.as_body()
}

fn settles_the_same(before: &Message, settle: &SettleQuestion) -> bool {
    let (how, said) = settled(settle.settles.clone());
    before.kind == Kind::Settled { how }
        && goes_on_from(before, &settle.question)
        && before.body == said
}

fn asks_the_same_instead(before: &Message, instead: &AskInstead) -> bool {
    let Kind::Question {
        asks,
        instead_of: Some(question),
    } = &before.kind
    else {
        return false;
    };
    instead.question.names(question)
        && *asks == instead.asks
        && before.subject.as_ref() == Some(&instead.subject)
        && before.body == instead.body
        && match &instead.to {
            None => before.typed_to.is_none(),
            Some(to) => is_to_the_same(before, to),
        }
}

fn goes_on_from(before: &Message, named: &MessageReference) -> bool {
    (before.in_reply_to.as_ref()).is_some_and(|it| named.names(it))
}

/// What is answered about `message`, by the `addresses` of now.
fn sent(message: &Message, addresses: &AddressBook) -> Sent {
    let reaches = match (&message.holder, &message.to) {
        (Holder::Session { id }, Address::Session { session, workspace }) => {
            let session = SessionAddress {
                session: session.clone(),
                workspace: workspace.clone(),
            };
            match addresses.standing_of(id, &session) {
                SessionStands::AtAnAddress | SessionStands::NotKnown => Reaches::Session(session),
                SessionStands::WithoutAddress => Reaches::SessionWithoutAddress(session),
                SessionStands::Ended => Reaches::SessionEnded(session),
            }
        }
        (holder @ Holder::Workspace { address, .. }, _) => addresses.reaches_in(holder, address),
        _ => return sent_to_whoever_was_there(message),
    };
    Sent {
        reaches,
        ..sent_to_whoever_was_there(message)
    }
}

/// What is answered about `message` when nobody knows whether its recipient is still there.
fn sent_to_whoever_was_there(message: &Message) -> Sent {
    Sent {
        closes: message.closes().cloned(),
        id: message.id.clone(),
        safehouse: message.safehouse.clone(),
        to: message.to.clone(),
        reaches: match (&message.holder, &message.to) {
            (Holder::Me, _) => Reaches::Me,
            (Holder::Session { .. }, Address::Session { session, workspace }) => {
                Reaches::Session(SessionAddress {
                    session: session.clone(),
                    workspace: workspace.clone(),
                })
            }
            // Which session reads the mail of a workspace changes.
            _ => Reaches::NotKnown,
        },
    }
}

fn wants(kind: &Kind) -> Wants {
    match kind {
        Kind::Settled {
            how: Settled::WentOn { .. },
        } => Wants::ToBeKnown,
        Kind::Note | Kind::Answer { .. } | Kind::Settled { .. } => Wants::Nothing,
        Kind::Question { .. } => Wants::AnAnswer,
        Kind::Escalation => Wants::Action,
    }
}

fn moved(message: &Message) -> Moved {
    Moved {
        message: message.id.clone(),
        safehouse: message.safehouse.clone(),
        from: message.from.clone(),
        to: message.to.clone(),
        kind: BareKind::from(&message.kind),
        at: message.sent_at,
    }
}
