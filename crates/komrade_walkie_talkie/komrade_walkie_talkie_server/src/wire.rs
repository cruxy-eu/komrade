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
        WalkieTalkieOperation::Send(send) => message(send)
            .map(|message| Request::Send(Box::new(message)))
            .map_err(|refused| Reply::of::<wire::Send>(Err(refused))),
        WalkieTalkieOperation::Ask(ask) => question(ask)
            .map(|question| Request::Ask(Box::new(question)))
            .map_err(|refused| Reply::of::<wire::Ask>(Err(refused))),
        WalkieTalkieOperation::TakeBack(take) => take_back(take)
            .map(|settle| Request::Settle(Box::new(settle)))
            .map_err(|refused| Reply::of::<wire::TakeBack>(Err(refused))),
        WalkieTalkieOperation::WentOn(went_on) => went_on_without(went_on)
            .map(|settle| Request::Settle(Box::new(settle)))
            .map_err(|refused| Reply::of::<wire::WentOn>(Err(refused))),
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
                sought: sought(check.answer_to),
                then: match check.then {
                    wire::Then::MarkRead => mail::Then::MarkRead,
                    wire::Then::LeaveUnread => mail::Then::LeaveUnread,
                },
                characters: check.characters,
            }))
        }
        WalkieTalkieOperation::WaitForMail(wait) => Ok(Request::LookFor(sought(wait.answer_to))),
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

fn sought(answer_to: Option<MessageId>) -> mail::Sought {
    answer_to.map_or(mail::Sought::Unread, mail::Sought::AnswersTo)
}

fn only(only: wire::Only) -> mail::Only {
    match only {
        wire::Only::Unread => mail::Only::Unread,
        wire::Only::WaitsForMe => mail::Only::Waiting,
    }
}

fn choices(options: &[wire::Choice]) -> Result<Option<mail::Choices>, wire::SendError> {
    if options.is_empty() {
        return Ok(None);
    }
    let options = options.iter().map(|it| {
        let leads_to = it.leads_to.as_ref().map(MailText::as_str);
        (it.answer.as_str(), leads_to)
    });
    let choices = mail::Choices::new(&options.collect::<Vec<_>>());
    choices.map(Some).map_err(not_valid(wire::Field::Options))
}

fn advice(advice: &wire::Advice) -> Result<mail::Advice, wire::SendError> {
    let why = |why: &MailText| mail::Why::new(why.as_str()).map_err(not_valid(wire::Field::Advice));
    Ok(match advice {
        wire::Advice::Recommends { answer, why: said } => mail::Advice::Recommends {
            answer: *answer,
            why: why(said)?,
        },
        wire::Advice::NoPreference { why: said } => mail::Advice::NoPreference { why: why(said)? },
        wire::Advice::Unknown => {
            return Err(not_valid(wire::Field::Advice)(NOT_KNOWN));
        }
    })
}

const NOT_KNOWN: &str = "the daemon does not know it: it may be older than what asks";

fn undoing(undoing: wire::Undoing) -> Result<mail::Undoing, wire::SendError> {
    match undoing {
        wire::Undoing::CanBeUndone => Ok(mail::Undoing::CanBeUndone),
        wire::Undoing::Final => Ok(mail::Undoing::Final),
        wire::Undoing::Unknown => Err(not_valid(wire::Field::Undoing)(NOT_KNOWN)),
    }
}

fn asked_of(
    to: Option<String>,
    within: Option<wire::SafehouseId>,
    instead_of: Option<wire::MessageReference>,
) -> Result<mail::Asked, wire::SendError> {
    match (to, instead_of) {
        (_, Some(_)) if within.is_some() => Err(not_valid(wire::Field::In)(
            "the question goes on in the safehouse of the one that it takes the place of",
        )),
        (to, Some(question)) => Ok(mail::Asked::InsteadOf {
            question: message_named(question),
            to,
        }),
        (Some(to), None) => Ok(mail::Asked::Somebody { to, within }),
        (None, None) => Err(not_valid(wire::Field::To)("there is none")),
    }
}

fn question(ask: wire::Ask) -> Result<mail::AskQuestion, wire::SendError> {
    let question = mail::Question::with_body(ask.question.as_str(), ask.body.as_str());
    let question = question.map_err(|error| {
        let field = match error {
            mail::QuestionError::BodyTooLong { .. } => wire::Field::Body,
            mail::QuestionError::Empty
            | mail::QuestionError::TooLong { .. }
            | mail::QuestionError::NotASubject { .. } => wire::Field::Question,
        };
        not_valid(field)(error)
    })?;
    let holds_up = ask
        .holds_up
        .as_ref()
        .map(|it| mail::HoldsUp::new(it.as_str()));
    let as_it_is = ask.as_it_is.as_ref().map(|it| mail::Why::new(it.as_str()));
    let asks = mail::Asks::new(
        choices(&ask.options)?,
        ask.advice.as_ref().map(advice).transpose()?,
        ask.undoing.map(undoing).transpose()?,
        holds_up
            .transpose()
            .map_err(not_valid(wire::Field::HoldsUp))?,
        as_it_is
            .transpose()
            .map_err(not_valid(wire::Field::AsItIs))?,
    );
    let asks = asks.map_err(|error| {
        let field = match error {
            mail::AsksError::NothingToRecommend | mail::AsksError::NoSuchAnswer { .. } => {
                wire::Field::Advice
            }
            mail::AsksError::NothingIsMissing => wire::Field::AsItIs,
        };
        not_valid(field)(error)
    })?;
    Ok(mail::AskQuestion {
        request: mail::RequestId::new(&ask.request).map_err(not_valid(wire::Field::Request))?,
        asked: asked_of(ask.to, ask.r#in, ask.instead_of)?,
        question,
        asks: Box::new(asks),
    })
}

fn take_back(take: wire::TakeBack) -> Result<mail::SettleQuestion, wire::SendError> {
    let because = take.because.as_ref().map(|it| mail::Why::new(it.as_str()));
    let because = because
        .transpose()
        .map_err(not_valid(wire::Field::Because))?;
    Ok(mail::SettleQuestion {
        request: mail::RequestId::new(&take.request).map_err(not_valid(wire::Field::Request))?,
        question: message_named(take.question),
        settles: mail::Settles::TakesBack { because },
    })
}

fn went_on_without(went_on: wire::WentOn) -> Result<mail::SettleQuestion, wire::SendError> {
    let with = mail::Why::new(went_on.with.as_str()).map_err(not_valid(wire::Field::With))?;
    Ok(mail::SettleQuestion {
        request: mail::RequestId::new(&went_on.request).map_err(not_valid(wire::Field::Request))?,
        question: message_named(went_on.question),
        settles: mail::Settles::WentOn {
            with,
            took: went_on.took,
        },
    })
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
    let says = match (send.kind, choices(&send.options)?) {
        (wire::SendKind::Question, choices) => mail::Says::Question {
            asks: Box::new(choices.map(mail::Asks::choosing).unwrap_or_default()),
        },
        (_, Some(_)) => {
            return Err(not_valid(wire::Field::Options)(
                "a question alone gives answers to choose from",
            ));
        }
        (wire::SendKind::Note, None) => mail::Says::Note,
        (wire::SendKind::Escalation, None) => mail::Says::Escalation,
    };
    Ok(mail::SendMessage {
        request: mail::RequestId::new(&send.request).map_err(not_valid(wire::Field::Request))?,
        to: send.to,
        near: send.near,
        says,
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
        Answer::PrintedNoted => Reply::of::<wire::DeliveryPrinted>(Ok(())),
        // No operation asks for it.
        Answer::Mine(_) => return None,
    })
}

fn sent_to(sent: mail::Sent) -> wire::Sent {
    wire::Sent {
        id: sent.id,
        safehouse: sent.safehouse,
        to: sent.to,
        closes: sent.closes,
        reaches: match sent.reaches {
            mail::Reaches::Me => wire::Reaches::Me,
            mail::Reaches::Session(session) => wire::Reaches::Session { session },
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
    Reply::of::<wire::TakeDelivery>(delivered.map_err(|error| match error {
        mail::DeliveryError::NotASession => wire::DeliveryError::NotASession,
        mail::DeliveryError::NotItsAgent => wire::DeliveryError::NotItsAgent,
        mail::DeliveryError::AgentNotKnown { reason } => {
            wire::DeliveryError::AgentNotKnown { reason }
        }
        mail::DeliveryError::Mail { error } => wire::DeliveryError::Mail {
            error: check_error(error),
        },
    }))
}

fn handed_mail_to(delivery: mail::HandedMail) -> wire::HandedMail {
    wire::HandedMail {
        address: delivery.address,
        messages: delivery.messages.into_iter().map(handed_to).collect(),
        closed: delivery.closed,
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
        closed: checked.closed,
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
    let (asks, instead_of) = match &message.kind {
        mail::Kind::Question { asks, instead_of } => (asks_to(asks), instead_of.clone()),
        mail::Kind::Note
        | mail::Kind::Settled { .. }
        | mail::Kind::Answer { .. }
        | mail::Kind::Escalation => (wire::Asks::default(), None),
    };
    wire::Message {
        instead_of,
        asked_by: message.asked_by().cloned(),
        kind: kind_to(mail::BareKind::from(&message.kind)),
        id: message.id,
        safehouse: message.safehouse,
        from: message.from,
        written_by: writer_to(&message.by),
        to: message.to,
        in_reply_to: message.in_reply_to,
        subject: message.subject.map(subject_to),
        body: MailText::new(message.body.as_str()),
        asks: (asks != wire::Asks::default()).then(|| Box::new(asks)),
        sent_at: message.sent_at,
        cut: None,
    }
}

fn asks_to(asks: &mail::Asks) -> wire::Asks {
    let options = asks.choices().into_iter().flat_map(mail::Choices::iter);
    let options = options.map(|it| wire::Choice {
        answer: MailText::new(it.answer()),
        leads_to: it.leads_to().map(MailText::new),
    });
    let why = |why: &mail::Why| MailText::new(why.as_str());
    wire::Asks {
        options: options.collect(),
        advice: asks.advice().map(|advice| match advice {
            mail::Advice::Recommends { answer, why: said } => wire::Advice::Recommends {
                answer: *answer,
                why: why(said),
            },
            mail::Advice::NoPreference { why: said } => {
                wire::Advice::NoPreference { why: why(said) }
            }
        }),
        undoing: asks.undoing().map(|undoing| match undoing {
            mail::Undoing::CanBeUndone => wire::Undoing::CanBeUndone,
            mail::Undoing::Final => wire::Undoing::Final,
        }),
        holds_up: asks.holds_up().map(|it| MailText::new(it.as_str())),
        as_it_is: asks.as_it_is().map(why),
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

fn kind_to(kind: mail::BareKind) -> wire::Kind {
    match kind {
        mail::BareKind::Note => wire::Kind::Note,
        mail::BareKind::Question => wire::Kind::Question,
        mail::BareKind::TakenBack => wire::Kind::TakenBack,
        mail::BareKind::WentOn => wire::Kind::WentOn,
        mail::BareKind::Answer => wire::Kind::Answer,
        mail::BareKind::Escalation => wire::Kind::Escalation,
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
        open_question: listed.open_question,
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

fn waiting_to(handed: mail::HandedMessage) -> wire::Waiting {
    let session = match &handed.message.by {
        mail::Writer::Me => None,
        mail::Writer::Session { id } => Some(id.clone()),
    };
    let message = message_to(handed.message);
    wire::Waiting {
        message: message.id,
        safehouse: message.safehouse,
        kind: message.kind,
        from: message.from,
        session,
        subject: message.subject,
        body: message.body,
        asks: message.asks,
        instead_of: message.instead_of,
        sent_at: message.sent_at,
        cut: handed.cut_of.map(|of| wire::Cut { of }),
    }
}

fn went_on_to(went_on: mail::WentOn) -> wire::WentOnWithoutMe {
    let took = match went_on.said.kind {
        mail::Kind::Settled {
            how: mail::Settled::WentOn { took },
        } => took,
        _ => None,
    };
    let said = message_to(went_on.said);
    wire::WentOnWithoutMe {
        message: said.id,
        with: said.body,
        took,
        sent_at: said.sent_at,
        question: waiting_to(went_on.question),
    }
}

/// My mailbox, with each of its lists by ID.
pub(crate) fn my_mail(mine: mail::MyMail) -> wire::MyMail {
    let mut waits: Vec<_> = mine.waits.into_iter().map(waiting_to).collect();
    waits.sort_by(|one, other| one.message.cmp(&other.message));
    let mut went_on: Vec<_> = mine.went_on.into_iter().map(went_on_to).collect();
    went_on.sort_by(|one, other| one.message.cmp(&other.message));
    let mut safehouses: Vec<_> = mine.safehouses.into_iter().map(safehouse_to).collect();
    safehouses.sort_by(|one, other| one.id.cmp(&other.id));
    wire::MyMail {
        me: mine.me,
        unread: mine.unread,
        waits,
        went_on,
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

fn lacking_to(lacking: mail::Lacking) -> wire::Lacking {
    match lacking {
        mail::Lacking::WhatAnswersLeadTo { answers } => {
            wire::Lacking::WhatAnswersLeadTo { answers }
        }
        mail::Lacking::Advice => wire::Lacking::Advice,
    }
}

fn send_error(error: mail::SendError) -> wire::SendError {
    match error {
        mail::SendError::NoAddress => wire::SendError::NoAddress,
        mail::SendError::NotASession => wire::SendError::NotASession,
        mail::SendError::GoesBack { lacks } => wire::SendError::GoesBack {
            lacks: lacks.into_iter().map(lacking_to).collect(),
        },
        mail::SendError::NoSuchMessage { message } => wire::SendError::NoSuchMessage {
            message: match message {
                mail::MessageReference::Id(id) => wire::MessageReference::Id(id),
                mail::MessageReference::Number(number) => wire::MessageReference::Number(number),
            },
        },
        mail::SendError::NotClosed { error } => match error {
            mail::NotClosedError::NotTheirQuestion { message } => {
                wire::SendError::NotYourQuestion { message }
            }
            mail::NotClosedError::IsFinal { question } => wire::SendError::IsFinal { question },
            mail::NotClosedError::StaysFinal { question } => {
                wire::SendError::StaysFinal { question }
            }
            mail::NotClosedError::NoSuchAnswer {
                question,
                answer,
                given,
            } => wire::SendError::NoSuchAnswer {
                question,
                answer,
                given,
            },
            mail::NotClosedError::Answered { question, answer } => {
                wire::SendError::Answered { question, answer }
            }
            mail::NotClosedError::Closed { question, by } => {
                wire::SendError::Closed { question, by }
            }
        },
        mail::SendError::AskedOfAnother { asked } => wire::SendError::AskedOfAnother { asked },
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
        mail::CheckError::NoAnswerComes { question, by } => {
            wire::CheckError::NoAnswerComes { question, by }
        }
        mail::CheckError::NoSuchQuestion { question } => {
            wire::CheckError::NoSuchQuestion { question }
        }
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
