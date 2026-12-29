//! What the daemon says of the questions, in the types of this feature.
//!
//! An agent that asks in a dialog says less than one that asks with `komrade ask`. The screen has no line for what is
//! missing.

use komrade_control_api::StreamMessage;
use komrade_hq_shell::PullRequestRef;
use komrade_questions_api as api;
use komrade_questions_api::PartGiven;

use crate::question::{
    AnsweredWhere, Asked, Asker, DecidedQuestion, Ended, Facts, How, ItemId, OpenQuestion, Part,
    Question, Reference, Standing,
};
use crate::words;

/// A message of the live stream of the questions.
pub type QuestionsMessage = StreamMessage<api::OpenQuestions, api::QuestionsChange>;

/// All that waits for me: the questions, and whoever stands still in a terminal without one.
pub(crate) fn open(all: &api::OpenQuestions) -> Vec<OpenQuestion> {
    let questions = all.questions.iter().map(OpenQuestion::from);
    let in_terminals = all.in_terminals.iter().map(OpenQuestion::from);
    questions.chain(in_terminals).collect()
}

/// What was answered to a question that is over, when that is known.
pub(crate) fn counts(over: &api::Over) -> Option<Vec<PartGiven>> {
    let sent = || over.sent.as_ref().map(|it| it.given.clone());
    match &over.how {
        api::How::InItsTerminal { given } => given.clone(),
        api::How::WentOn => None,
        // The daemon has what I sent, whatever its agent did with it.
        api::How::Answered | api::How::NotKnown | api::How::AskerGone | api::How::Unknown => sent(),
    }
}

impl From<&api::OpenQuestion> for OpenQuestion {
    fn from(open: &api::OpenQuestion) -> Self {
        Self {
            question: Question::from(&open.question),
            standing: match open.question.standing {
                api::Standing::StandsStill => Standing::StandsStill {
                    since: open.question.asked_at,
                },
                api::Standing::WorksOn => Standing::WorksOn,
                api::Standing::Unknown => Standing::NotKnown,
            },
            answered: open.answered,
            sent: open.sent.clone(),
            waits_for_me: open.waits_for_me(),
        }
    }
}

impl From<&api::Over> for DecidedQuestion {
    fn from(over: &api::Over) -> Self {
        let sent = over.sent.clone();
        let how = match &over.how {
            api::How::Answered => How::AnsweredHere {
                given: sent.iter().flat_map(|it| it.given.clone()).collect(),
            },
            api::How::InItsTerminal { given } => How::AnsweredInItsTerminal {
                given: given.clone(),
            },
            api::How::WentOn => How::WentOn { with: None },
            api::How::NotKnown => How::NotKnown,
            api::How::AskerGone => How::AskerGone,
            api::How::Unknown => How::Unknown,
        };
        Self {
            question: Question::from(&over.question),
            ended: Ended {
                how,
                sent,
                at: over.at,
            },
        }
    }
}

impl From<&api::InTerminal> for OpenQuestion {
    fn from(waits: &api::InTerminal) -> Self {
        let asked = match waits.on {
            api::StandsStillOn::Permission => Asked::Permission { wants: None },
            api::StandsStillOn::Login => Asked::Alarm {
                title: api::QuestionText::new(words::LOGIN),
                more: None,
            },
            api::StandsStillOn::Question
            | api::StandsStillOn::NotSaid
            | api::StandsStillOn::Unknown => Asked::SomethingElse,
        };
        Self {
            question: Question {
                id: ItemId::Terminal {
                    session: waits.asker.session.clone(),
                    helper: waits.asker.helper.clone(),
                },
                asker: Asker::from(&waits.asker),
                references: Vec::new(),
                asked,
                facts: Facts::default(),
                asked_at: waits.since,
            },
            standing: Standing::StandsStill { since: waits.since },
            answered: AnsweredWhere::InItsTerminal,
            sent: None,
            waits_for_me: true,
        }
    }
}

impl From<&api::Question> for Question {
    fn from(question: &api::Question) -> Self {
        Self {
            id: ItemId::Question(question.id.clone()),
            asker: Asker::from(&question.asker),
            references: question.refs.iter().filter_map(reference).collect(),
            asked: match &question.asked {
                api::Asked::Choice { parts } => Asked::Choice {
                    parts: parts.iter().map(Part::from).collect(),
                },
                // Its terminal shows what this app does not know.
                api::Asked::Unknown => Asked::SomethingElse,
            },
            facts: question.facts.clone(),
            asked_at: question.asked_at,
        }
    }
}

impl From<&api::Asker> for Asker {
    fn from(asker: &api::Asker) -> Self {
        Self {
            session: asker.session.clone(),
            address: asker.address.clone(),
        }
    }
}

/// None for a kind that this app does not know.
fn reference(it: &api::QuestionRef) -> Option<Reference> {
    match it {
        api::QuestionRef::PullRequest { repository, number } => {
            Some(Reference::PullRequest(PullRequestRef {
                repository: repository.clone(),
                number: number.get(),
            }))
        }
        api::QuestionRef::Ticket { key } => Some(Reference::Ticket(key.clone())),
        api::QuestionRef::Unknown => None,
    }
}

impl From<&api::Part> for Part {
    fn from(part: &api::Part) -> Self {
        Self {
            title: part.title.clone(),
            text: part.text.clone(),
            more: part.background.clone(),
            choices: part.choices.clone(),
            advice: part.advice.clone(),
            pick: part.pick,
            is_cut: part.is_cut,
        }
    }
}
