//! What is sent: a message, a question and a reply, and the first answer to a request that comes again.

use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use komrade_kernel::{
    Address, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};

use super::{Mine, NoSender, Stage, Step, ToSend, WalkieTalkie, Wanted, address_of};
use crate::addresses::{AddressBook, AddressesError, SessionStands};
use crate::contracts::{MailBook, MailChanges, NewMessage};
use crate::events::Moved;
use crate::mailbox::{Entry, Read, Wants};
use crate::message::{
    BareKind, Comes, Draft, Holder, Kind, Message, Safehouse, Says, Writer, wants_answer_of,
};
use crate::requests::{
    Actor, Answer, AskQuestion, Reaches, ReplyToMessage, SendError, SendMessage, Sent,
};
use crate::scope::Filed;
use crate::text::RequestId;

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
    Reply(ReplyToMessage),
}

impl Writes {
    pub(super) fn request(&self) -> &RequestId {
        match self {
            Self::Message(message) => &message.request,
            Self::Reply(reply) => &reply.request,
        }
    }
}

#[derive(Debug)]
pub(super) struct Replying {
    pub(super) reply: ReplyToMessage,
    pub(super) from: Address,
    pub(super) by: Writer,
    pub(super) addresses: AddressBook,
}

/// What is sent, once it is known what it goes on from.
#[derive(Debug)]
pub(super) enum Written {
    Message(SendMessage),
    Reply {
        reply: ReplyToMessage,
        to: MessageId,
        safehouse: Box<Safehouse>,
        /// Whose mailbox has what it answers, when it is an answer.
        asked: Option<Holder>,
    },
}

impl Written {
    pub(super) fn request(&self) -> &RequestId {
        match self {
            Self::Message(message) => &message.request,
            Self::Reply { reply, .. } => &reply.request,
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
        if reads.holders.contains(&to.holder) {
            return Err(SendError::ToYourself {
                address: to.address,
            });
        }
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
            Written::Reply {
                reply,
                to,
                safehouse,
                ..
            } => (Writes::Reply(reply), Some((*safehouse, to))),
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
            (Writes::Reply(reply), Some((safehouse, to))) => safehouse
                .answer(&to, draft(reply.request, None, reply.body.into()))
                .map_err(|_| SendError::NoSuchMessage {
                    message: reply.message,
                })?,
            (Writes::Reply(reply), None) => {
                return Err(SendError::NoSuchMessage {
                    message: reply.message,
                });
            }
        };
        if let Writer::Session { id } = &by {
            // Whoever took a question gets its answer: without it, the question would stay open for ever. So it is with an
            // escalation, whose sender stands still until then.
            let closes = matches!(
                message.kind,
                Kind::Answer {
                    comes: Comes::First
                }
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
        if let (Some(answered), Some(mut asked)) = (&sent.closes, found.asked) {
            asked.close(answered);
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

/// The message that `question` is.
pub(super) fn as_message(question: AskQuestion) -> SendMessage {
    SendMessage {
        request: question.request,
        to: question.to,
        near: None,
        says: Says::Question {
            asks: question.asks,
        },
        subject: question.question.subject,
        body: question.question.body,
        within: question.within,
    }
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
        Writes::Reply(reply) => is_the_same_reply(before, reply),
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
        Writes::Reply(reply) => {
            let wanted = Wanted::Safehouse {
                named: reply.message.clone().into(),
                reader: addresses.reader(&by),
            };
            let replying = Replying {
                reply,
                from,
                by,
                addresses,
            };
            return Ok(Step::Load(Box::new(Stage::ToReply(replying)), wanted));
        }
    };
    let near = workspace_of(&from).or_else(|| message.near.clone());
    let (holder, address) = addresses
        .recipient(&message.to, near.as_ref())
        .map_err(|error| SendError::Address { error })?;
    if let (Writer::Session { .. }, Holder::Me, Says::Question { asks }) =
        (&by, &holder, &message.says)
    {
        let lacks = asks.lacks();
        if !lacks.is_empty() {
            return Err(SendError::GoesBack { lacks });
        }
    }
    Ok(load_to_send(Sending {
        written: Written::Message(message),
        from,
        by,
        to: Recipient { holder, address },
        addresses,
    }))
}

/// Sends a reply to a message of `safehouse`, to whoever wrote that, or to whom the replier wrote it themselves.
pub(super) fn reply_in(
    replying: Replying,
    safehouse: Option<Box<Safehouse>>,
) -> Result<Step, SendError> {
    let Replying {
        reply,
        from,
        by,
        addresses,
    } = replying;
    let no_such_message = || match addresses.read_by(&by).not_known {
        Some(reason) => SendError::AddressesNotKnown { reason },
        None => SendError::NoSuchMessage {
            message: reply.message.clone(),
        },
    };
    let safehouse = safehouse.ok_or_else(no_such_message)?;
    let reader = addresses.reader(&by);
    let message = (safehouse.messages())
        .find(|it| reply.message.names(&it.id) && reader.sees(it))
        .ok_or_else(no_such_message)?;
    let (holder, last) = if message.by == by {
        (message.holder.clone(), &message.to)
    } else {
        (Holder::from(&message.by), &message.from)
    };
    let address = addresses
        .last_of(&holder, last)
        .map_err(|error| SendError::Address { error })?;
    let asked = wants_answer_of(message, &by).then(|| message.holder.clone());
    let written = Written::Reply {
        to: message.id.clone(),
        asked,
        reply,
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
        Written::Reply { asked, .. } => (asked.clone(), None),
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
    let Some(typed_to) = &before.typed_to else {
        // It was a reply.
        return false;
    };
    let is_to_the_same =
        *typed_to == message.to || message.to.parse().is_ok_and(|to: Address| before.to == to);
    let opened = SafehouseId::opened_by(&before.id);
    before.subject.as_ref() == Some(&message.subject)
        && before.body == message.body
        && before.kind == Kind::from(message.says.clone())
        && before.safehouse == *message.within.as_ref().unwrap_or(&opened)
        && is_to_the_same
}

fn is_the_same_reply(before: &Message, reply: &ReplyToMessage) -> bool {
    let replied_to = before.in_reply_to.as_ref();
    before.typed_to.is_none()
        && replied_to.is_some_and(|it| reply.message.names(it))
        && before.body == *reply.body.as_body()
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
        closes: match message.kind {
            Kind::Answer {
                comes: Comes::First,
            } => message.in_reply_to.clone(),
            _ => None,
        },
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
        Kind::Note | Kind::Answer { .. } => Wants::Nothing,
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
