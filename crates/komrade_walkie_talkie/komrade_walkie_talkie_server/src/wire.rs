//! Mail as the wire has it, and what the wire asks as requests of the mail.

use komrade_control_api::Actor;
use komrade_control_server::Reply;
use komrade_walkie_talkie as mail;
use komrade_walkie_talkie_api as wire;
use mail::{Answer, FindAddressError, Request};
use wire::{MailReference, MailText, MessageId, WalkieTalkieOperation};

/// Who asks, as the control plane proved it.
pub(crate) fn actor(actor: Actor) -> mail::Actor {
    match actor {
        Actor::Me => mail::Actor::Me,
        Actor::Session { id, address } => mail::Actor::Session { id, address },
    }
}

/// What an operation asks.
pub(crate) enum Asked {
    Request(Request),
    /// It is a request only once it is known who the agent is.
    Take(mail::TakeDelivery),
    Printed(mail::DeliveryPrinted),
    /// It is a request only once it is known that the agent rests.
    Wake(mail::WaitToWake),
}

/// What `operation` asks, or the reply that refuses it because it can be no request.
pub(crate) fn asked(operation: WalkieTalkieOperation) -> Result<Asked, Reply> {
    let request = match operation {
        WalkieTalkieOperation::TakeDelivery(take) => {
            return Ok(Asked::Take(mail::TakeDelivery {
                agent: agent_from(take.agent),
                turn: mail::Turn {
                    conversation: take.turn.conversation,
                    prompt: take.turn.prompt,
                },
                moment: match take.moment {
                    wire::Moment::Prompt => mail::Moment::Prompt,
                    wire::Moment::ToolBoundary => mail::Moment::ToolBoundary,
                    wire::Moment::TurnEnd => mail::Moment::TurnEnd,
                },
                takes: match take.takes {
                    wire::Takes::Mail => mail::Takes::Mail,
                    wire::Takes::Nothing => mail::Takes::Nothing,
                },
                order: take.order,
                characters: take.characters,
            }));
        }
        WalkieTalkieOperation::DeliveryPrinted(printed) => {
            return Ok(Asked::Printed(mail::DeliveryPrinted {
                agent: agent_from(printed.agent),
                taken: printed.taken,
                order: printed.order,
            }));
        }
        WalkieTalkieOperation::WaitToWake(wait) => {
            return Ok(Asked::Wake(mail::WaitToWake {
                agent: agent_from(wait.agent),
                conversation: wait.conversation,
                since: wait.since,
            }));
        }
        WalkieTalkieOperation::Send(send) => message(send)
            .map(|message| Request::Send(Box::new(message)))
            .map_err(|refused| Reply::of::<wire::Send>(Err(refused))),
        WalkieTalkieOperation::Reply(reply) => reply_to(reply)
            .map(|reply| Request::Reply(Box::new(reply)))
            .map_err(|refused| Reply::of::<wire::Reply>(Err(refused))),
        WalkieTalkieOperation::Check(check) => {
            let request = mail::RequestId::new(&check.request).map_err(|error| {
                Reply::of::<wire::Check>(Err(wire::CheckError::NotValid {
                    reason: error.to_string(),
                }))
            })?;
            Ok(Request::Check(mail::CheckMail {
                request,
                sought: sought(check.replies_to),
                then: match check.then {
                    wire::Then::MarkRead => mail::Then::MarkRead,
                    wire::Then::LeaveUnread => mail::Then::LeaveUnread,
                },
                characters: check.characters,
            }))
        }
        WalkieTalkieOperation::WaitForMail(wait) => Ok(Request::LookFor(sought(wait.replies_to))),
        WalkieTalkieOperation::Safehouses(list) => Ok(Request::List(mail::ListSafehouses {
            of: match list.of {
                None => mail::Whose::Own,
                Some(wire::MessagesOf::Typed { typed, near }) => mail::Whose::Of {
                    address: typed,
                    near,
                },
                Some(wire::MessagesOf::Scope(scope)) => mail::Whose::Within(scope_from(scope)),
            },
            only: list.only.into_iter().map(only).collect(),
            most: list.most,
        })),
        WalkieTalkieOperation::Read(read) => Ok(Request::Read(match read.of {
            MailReference::Safehouse(id) => mail::Reference::Safehouse(id),
            MailReference::Message(id) => mail::Reference::Message(id),
            MailReference::Number(number) => mail::Reference::Number(number),
        })),
        WalkieTalkieOperation::Messages(list) => Ok(Request::Hear(mail::HearMail {
            what: match list.of {
                wire::MessagesOf::Typed { typed, near } => mail::ToHear::Address {
                    address: typed,
                    near,
                },
                wire::MessagesOf::Scope(scope) => mail::ToHear::Within(scope_from(scope)),
            },
            since: match list.since {
                wire::Since::After(after) => mail::Since::After(after),
                wire::Since::Last(count) => mail::Since::Last(count),
            },
            most: list.most,
        })),
        WalkieTalkieOperation::Mark(mark) => match mark.r#as {
            wire::MarkAs::Read => Ok(Request::Mark(match mark.what {
                wire::ToMark::Safehouse { safehouse, up_to } => {
                    mail::MarkRead::Safehouse { safehouse, up_to }
                }
                wire::ToMark::Messages { messages } => mail::MarkRead::Messages { messages },
            })),
        },
    };
    request.map(Asked::Request)
}

fn agent_from(agent: wire::AgentProcess) -> mail::AgentProcess {
    mail::AgentProcess {
        run: agent.run,
        process: agent.process,
    }
}

pub(crate) fn scope_from(scope: wire::Scope) -> mail::Scope {
    match scope {
        wire::Scope::Everything => mail::Scope::Everything,
        wire::Scope::Mine => mail::Scope::Of(mail::Writer::Me),
        wire::Scope::Session { id } => mail::Scope::Of(mail::Writer::Session { id }),
        wire::Scope::Workspace { address } => mail::Scope::In(address),
        wire::Scope::Address { address } => mail::Scope::Called(address),
        wire::Scope::Safehouse { id } => mail::Scope::Safehouse(id),
    }
}

fn scope_to(scope: mail::Scope) -> wire::Scope {
    match scope {
        mail::Scope::Everything => wire::Scope::Everything,
        mail::Scope::Of(mail::Writer::Me) => wire::Scope::Mine,
        mail::Scope::Of(mail::Writer::Session { id }) => wire::Scope::Session { id },
        mail::Scope::In(address) => wire::Scope::Workspace { address },
        mail::Scope::Called(address) => wire::Scope::Address { address },
        mail::Scope::Safehouse(id) => wire::Scope::Safehouse { id },
    }
}

fn sought(replies_to: Option<MessageId>) -> mail::Sought {
    replies_to.map_or(mail::Sought::Unread, mail::Sought::RepliesTo)
}

fn only(only: wire::Only) -> mail::Only {
    match only {
        wire::Only::Unread => mail::Only::Unread,
    }
}

fn message_named(message: wire::MessageReference) -> mail::MessageReference {
    match message {
        wire::MessageReference::Id(id) => mail::MessageReference::Id(id),
        wire::MessageReference::Number(number) => mail::MessageReference::Number(number),
    }
}

fn reply_to(reply: wire::Reply) -> Result<mail::ReplyToMessage, wire::SendError> {
    Ok(mail::ReplyToMessage {
        request: mail::RequestId::new(&reply.request).map_err(not_valid(wire::Field::Request))?,
        message: message_named(reply.message),
        body: mail::ReplyBody::new(reply.body.as_str()).map_err(not_valid(wire::Field::Body))?,
    })
}

fn message(send: wire::Send) -> Result<mail::SendMessage, wire::SendError> {
    Ok(mail::SendMessage {
        request: mail::RequestId::new(&send.request).map_err(not_valid(wire::Field::Request))?,
        to: send.to,
        near: send.near,
        kind: match send.kind {
            wire::SendKind::Note => mail::Kind::Note,
            wire::SendKind::Escalation => mail::Kind::Escalation,
        },
        subject: mail::Subject::new(send.subject.as_str())
            .map_err(not_valid(wire::Field::Subject))?,
        body: mail::Body::new(send.body.as_str()).map_err(not_valid(wire::Field::Body))?,
        within: send.r#in,
    })
}

fn not_valid<E: ToString>(field: wire::Field) -> impl FnOnce(E) -> wire::SendError {
    move |reason| wire::SendError::NotValid {
        field,
        reason: reason.to_string(),
    }
}

/// The reply that `answer` is, in the words of its operation: everything that sends is answered as [`wire::Send`] is. None
/// for my own mail, which is no operation.
pub(crate) fn answered(answer: Answer) -> Option<Reply> {
    Some(match answer {
        Answer::Sent(sent) => Reply::of::<wire::Send>(sent.map(sent_to).map_err(send_error)),
        Answer::Checked(checked) => {
            Reply::of::<wire::Check>(checked.map(checked_to).map_err(check_error))
        }
        Answer::LookedFor(looked) => {
            let waited = looked.map(|arrived| wire::Waited {
                arrived: arrived == mail::Arrived::Yes,
            });
            Reply::of::<wire::WaitForMail>(waited.map_err(check_error))
        }
        Answer::Listed(listed) => {
            Reply::of::<wire::ListSafehouses>(listed.map(listed_to).map_err(list_error))
        }
        Answer::Read(read) => Reply::of::<wire::Read>(read.map(read_to).map_err(read_error)),
        Answer::Heard(heard) => {
            Reply::of::<wire::ListMessages>(heard.map(heard_to).map_err(hear_error))
        }
        Answer::Marked(marked) => Reply::of::<wire::Mark>(marked.map_err(mark_error)),
        Answer::Delivered(delivered) => delivered_to(delivered),
        Answer::Woken(woken) => {
            Reply::of::<wire::WaitToWake>(woken.map(wake_to).map_err(delivery_error))
        }
        Answer::PrintedNoted => Reply::of::<wire::DeliveryPrinted>(Ok(())),
        // No operation asks for it.
        Answer::Mine(_)
        | Answer::NotWoken(_)
        | Answer::KnownDelivery(_)
        | Answer::KnownWake(_)
        | Answer::CannotBeWoken(_) => {
            return None;
        }
    })
}

fn sent_to(sent: mail::Sent) -> wire::Sent {
    wire::Sent {
        id: sent.id,
        safehouse: sent.safehouse,
        to: sent.to,
        reaches: match sent.reaches {
            mail::Reaches::Me => wire::Reaches::Me,
            mail::Reaches::Session(session) => wire::Reaches::Session { session },
            mail::Reaches::NoAgent(session) => wire::Reaches::NoAgent { session },
            mail::Reaches::SessionEnded(session) => wire::Reaches::SessionEnded { session },
            mail::Reaches::SessionWithoutAddress(session) => {
                wire::Reaches::SessionWithoutAddress { session }
            }
            mail::Reaches::NobodyYet => wire::Reaches::NobodyYet,
            mail::Reaches::WorkspaceEnded => wire::Reaches::WorkspaceEnded,
            mail::Reaches::NotKnown => wire::Reaches::NotKnown,
        },
    }
}

pub(crate) fn delivered_to(delivered: Result<mail::Delivery, mail::DeliveryError>) -> Reply {
    let delivered = delivered.map(|delivery| match delivery {
        mail::Delivery::Mail(mail) => wire::Delivery::Mail(handed_mail_to(mail)),
        mail::Delivery::Unread(unread) => wire::Delivery::Unread(wire::Unread {
            address: unread.address,
            messages: (unread.messages.into_iter())
                .map(|mail::UnreadMessage { id, from }| wire::UnreadMessage { id, from })
                .collect(),
        }),
    });
    Reply::of::<wire::TakeDelivery>(delivered.map_err(delivery_error))
}

fn delivery_error(error: mail::DeliveryError) -> wire::DeliveryError {
    match error {
        mail::DeliveryError::NotASession => wire::DeliveryError::NotASession,
        mail::DeliveryError::NotItsAgent => wire::DeliveryError::NotItsAgent,
        mail::DeliveryError::AgentNotKnown { reason } => {
            wire::DeliveryError::AgentNotKnown { reason }
        }
        mail::DeliveryError::Mail { error } => wire::DeliveryError::Mail {
            error: check_error(error),
        },
    }
}

fn wake_to(wake: mail::Wake) -> wire::Wake {
    match wake {
        mail::Wake::Now { address } => wire::Wake::Now { address },
        mail::Wake::NotYet => wire::Wake::NotYet,
        mail::Wake::LetGo => wire::Wake::LetGo,
    }
}

fn handed_mail_to(delivery: mail::HandedMail) -> wire::HandedMail {
    wire::HandedMail {
        address: delivery.address,
        messages: delivery.messages.into_iter().map(handed_to).collect(),
        given_before: delivery.given_before,
        unreadable: delivery.unreadable,
        rest: match delivery.rest {
            mail::Rest::Nothing => None,
            mail::Rest::ComesNext { messages } => Some(wire::Rest::ComesNext { messages }),
            mail::Rest::WaitsForACheck { messages } => {
                Some(wire::Rest::WaitsForACheck { messages })
            }
        },
        workspace_not_known: (delivery.workspace_not_known)
            .map(|reason| wire::WorkspaceNotKnown { reason }),
    }
}

fn handed_to(handed: mail::HandedMessage) -> wire::Message {
    wire::Message {
        cut: handed.cut_of.map(|of| wire::Cut { of }),
        ..message_to(handed.message)
    }
}

fn checked_to(checked: mail::CheckedMail) -> wire::Checked {
    let messages = checked.messages.into_iter();
    wire::Checked {
        address: checked.address,
        messages: messages.map(handed_to).collect(),
        unreadable: checked.unreadable,
        more_unreadable: checked.more_unreadable,
        left: checked.left,
        not_marked: checked.not_marked.map(|reason| wire::NotMarked { reason }),
        workspace_not_known: (checked.workspace_not_known)
            .map(|reason| wire::WorkspaceNotKnown { reason }),
        waits_for_main: checked.waits_for_main.map(|waits| wire::WaitsForMain {
            workspace: waits.workspace,
            unread: waits.unread,
        }),
    }
}

fn message_to(message: mail::Message) -> wire::Message {
    wire::Message {
        in_reply_to: message.replied_to().map(|it| wire::RepliedTo {
            message: it.message.clone(),
            from: it.from.clone(),
        }),
        kind: kind_to(message.kind),
        id: message.id,
        safehouse: message.safehouse,
        from: message.from,
        written_by: writer_to(&message.by),
        to: message.to,
        subject: message.subject.map(subject_to),
        body: MailText::new(message.body.as_str()),
        sent_at: message.sent_at,
        cut: None,
    }
}

fn writer_to(by: &mail::Writer) -> wire::Writer {
    match by {
        mail::Writer::Me => wire::Writer::User,
        mail::Writer::Session { .. } => wire::Writer::Agent,
    }
}

fn subject_to(subject: mail::Subject) -> MailText {
    MailText::new(subject.as_str())
}

fn kind_to(kind: mail::Kind) -> wire::Kind {
    match kind {
        mail::Kind::Note => wire::Kind::Note,
        mail::Kind::Escalation => wire::Kind::Escalation,
    }
}

fn listed_to(listed: mail::ListedSafehouses) -> wire::ListedSafehouses {
    wire::ListedSafehouses {
        of: listed.of,
        safehouses: listed.safehouses.into_iter().map(safehouse_to).collect(),
        unreadable: listed.unreadable,
        more: listed.more,
        workspace_not_known: (listed.workspace_not_known)
            .map(|reason| wire::WorkspaceNotKnown { reason }),
    }
}

fn safehouse_to(listed: mail::ListedSafehouse) -> wire::ListedSafehouse {
    let mail::KeptSafehouse {
        id,
        subject,
        opened_by,
        opened_from,
        with,
        messages,
        last_at,
        last,
    } = listed.safehouse;
    wire::ListedSafehouse {
        id,
        subject: subject_to(subject),
        opened_by: wire::Opener {
            from: opened_from,
            written_by: writer_to(&opened_by),
        },
        with: with.into_iter().collect(),
        messages,
        unread: listed.unread,
        last_at,
        last: last.map(last_to),
    }
}

fn last_to(last: mail::LastMessage) -> wire::LastMessage {
    let (summary, beginning) = match last {
        mail::LastMessage::Read { summary, beginning } => (*summary, beginning),
        mail::LastMessage::Unreadable => return wire::LastMessage::Unreadable,
    };
    let text = match summary.subject {
        Some(subject) if beginning.as_str().is_empty() => subject_to(subject),
        _ => MailText::new(beginning.as_str()),
    };
    wire::LastMessage::Read {
        kind: kind_to(summary.kind),
        from: summary.from,
        written_by: writer_to(&summary.by),
        text,
    }
}

fn heard_to(heard: mail::HeardMail) -> wire::ListedMessages {
    let mail::ScopePage {
        after,
        messages,
        left,
        newest,
    } = heard.page;
    let messages = messages.into_iter().map(|kept| wire::KeptMessage {
        position: kept.position,
        message: kept.message.map(message_to),
    });
    wire::ListedMessages {
        scope: scope_to(heard.scope),
        address: heard.address,
        after,
        messages: messages.collect(),
        left,
        newest,
    }
}

fn read_to(read: mail::ReadSafehouse) -> wire::ReadSafehouse {
    wire::ReadSafehouse {
        id: read.id,
        messages: read.messages.into_iter().map(message_to).collect(),
    }
}

/// My mailbox, with each of its lists by ID.
pub(crate) fn my_mail(mine: mail::MyMail) -> wire::MyMail {
    let mut safehouses: Vec<_> = mine.safehouses.into_iter().map(safehouse_to).collect();
    safehouses.sort_by(|one, other| one.id.cmp(&other.id));
    wire::MyMail {
        me: mine.me,
        unread: mine.unread,
        safehouses,
        unreadable: mine.unreadable.into_iter().collect(),
    }
}

fn ended_to(how: mail::Ended) -> wire::Ended {
    match how {
        mail::Ended::Archived => wire::Ended::Archived,
        mail::Ended::Removed => wire::Ended::Removed,
    }
}

fn send_error(error: mail::SendError) -> wire::SendError {
    match error {
        mail::SendError::NoAddress => wire::SendError::NoAddress,
        mail::SendError::NoSuchMessage { message } => wire::SendError::NoSuchMessage {
            message: match message {
                mail::MessageReference::Id(id) => wire::MessageReference::Id(id),
                mail::MessageReference::Number(number) => wire::MessageReference::Number(number),
            },
        },
        mail::SendError::Address { error } => match error {
            FindAddressError::Unknown { address, nearest } => {
                wire::SendError::UnknownAddress { address, nearest }
            }
            FindAddressError::Ambiguous { address, matches } => {
                wire::SendError::AmbiguousAddress { address, matches }
            }
            FindAddressError::NotKnownNow { reason, .. } => {
                wire::SendError::AddressesNotKnown { reason }
            }
            FindAddressError::WorkspaceGone { workspace, how } => wire::SendError::WorkspaceGone {
                workspace,
                how: ended_to(how),
            },
        },
        mail::SendError::AddressesNotKnown { reason } => {
            wire::SendError::AddressesNotKnown { reason }
        }
        mail::SendError::ToYourself { .. } => wire::SendError::ToYourself,
        mail::SendError::EscalationToMe => wire::SendError::EscalationToUser,
        mail::SendError::NoSuchSafehouse { safehouse } => {
            wire::SendError::NoSuchSafehouse { safehouse }
        }
        mail::SendError::RequestUsed { request } => wire::SendError::RequestUsed {
            request: request.to_string(),
        },
        mail::SendError::SafehouseFull { most } => wire::SendError::SafehouseFull { most },
        mail::SendError::MailboxFull { most, .. } => wire::SendError::MailboxFull { most },
        mail::SendError::TooMany { most, again_at } => wire::SendError::TooMany { most, again_at },
        mail::SendError::NotKept { request, reason } => wire::SendError::NotKept {
            request: request.to_string(),
            reason,
        },
        mail::SendError::EarlierDamaged { request, reason } => wire::SendError::EarlierDamaged {
            request: request.to_string(),
            reason,
        },
        mail::SendError::NotRead { reason } => wire::SendError::NotRead { reason },
        mail::SendError::EarlierNotRead { request, reason } => wire::SendError::EarlierNotRead {
            request: request.to_string(),
            reason,
        },
    }
}

fn check_error(error: mail::CheckError) -> wire::CheckError {
    match error {
        mail::CheckError::NotSentByYou { message } => wire::CheckError::NotSentByYou { message },
        mail::CheckError::NoAddress => wire::CheckError::NoAddress,
        mail::CheckError::AddressesNotKnown { reason } => {
            wire::CheckError::AddressesNotKnown { reason }
        }
        mail::CheckError::NotRead { reason } => wire::CheckError::NotRead { reason },
        mail::CheckError::NotReadNow { reason } => wire::CheckError::NotReadNow { reason },
    }
}

fn list_error(error: mail::ListError) -> wire::ListError {
    match error {
        mail::ListError::NoAddress => wire::ListError::NoAddress,
        mail::ListError::Address { error } => match error {
            FindAddressError::Unknown { address, nearest } => {
                wire::ListError::UnknownAddress { address, nearest }
            }
            FindAddressError::Ambiguous { address, matches } => {
                wire::ListError::AmbiguousAddress { address, matches }
            }
            FindAddressError::NotKnownNow { reason, .. } => {
                wire::ListError::AddressesNotKnown { reason }
            }
            FindAddressError::WorkspaceGone { workspace, how } => wire::ListError::WorkspaceGone {
                workspace,
                how: ended_to(how),
            },
        },
        mail::ListError::AddressesNotKnown { reason } => {
            wire::ListError::AddressesNotKnown { reason }
        }
        mail::ListError::NotYours { address } => wire::ListError::NotYours { address },
        mail::ListError::ScopeNotYours => wire::ListError::ScopeNotYours,
        mail::ListError::NotRead { reason } => wire::ListError::NotRead { reason },
    }
}

fn hear_error(error: mail::HearError) -> wire::MessagesError {
    match error {
        mail::HearError::NotYours => wire::MessagesError::NotYours,
        mail::HearError::Address { error } => match error {
            FindAddressError::Unknown { address, nearest } => {
                wire::MessagesError::UnknownAddress { address, nearest }
            }
            FindAddressError::Ambiguous { address, matches } => {
                wire::MessagesError::AmbiguousAddress { address, matches }
            }
            FindAddressError::NotKnownNow { reason, .. } => {
                wire::MessagesError::AddressesNotKnown { reason }
            }
            FindAddressError::WorkspaceGone { workspace, how } => {
                wire::MessagesError::WorkspaceGone {
                    workspace,
                    how: ended_to(how),
                }
            }
        },
        mail::HearError::AddressesNotKnown { reason } => {
            wire::MessagesError::AddressesNotKnown { reason }
        }
        mail::HearError::NoSuchSafehouse { safehouse } => {
            wire::MessagesError::NoSuchSafehouse { safehouse }
        }
        mail::HearError::NotRead { reason } => wire::MessagesError::NotRead { reason },
    }
}

fn mark_error(error: mail::MarkError) -> wire::MarkError {
    match error {
        mail::MarkError::NotYours => wire::MarkError::NotYours,
        mail::MarkError::AddressesNotKnown { reason } => {
            wire::MarkError::AddressesNotKnown { reason }
        }
        mail::MarkError::NotRead { reason } => wire::MarkError::NotRead { reason },
        mail::MarkError::NotMarked { reason } => wire::MarkError::NotMarked { reason },
    }
}

fn read_error(error: mail::ReadError) -> wire::ReadError {
    match error {
        mail::ReadError::NoAddress => wire::ReadError::NoAddress,
        mail::ReadError::AddressesNotKnown { reason } => {
            wire::ReadError::AddressesNotKnown { reason }
        }
        mail::ReadError::NotFound { named } => wire::ReadError::NotFound { of: named },
        mail::ReadError::NotRead { reason } => wire::ReadError::NotRead { reason },
    }
}
