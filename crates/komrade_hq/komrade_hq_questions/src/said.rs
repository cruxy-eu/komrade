//! What the daemon says of the questions, in the types of this feature.
//!
//! What travels says less than the screen can show: nobody says yet what waits for an answer, whether it can be undone, or
//! why something is recommended. The screen has no line for what is missing.

use komrade_control_api::StreamMessage;
use komrade_questions_api as api;
use komrade_questions_api::PartGiven;

use crate::question::{
    Advice, AnsweredWhere, Asked, Asker, Facts, ItemId, OpenQuestion, Part, Question, Standing,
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
            // It asks in a dialog, which it does not go on without.
            standing: Standing::StandsStill {
                since: open.question.asked_at,
            },
            answered: open.answered,
            sent: open.sent.clone(),
            waits_for_me: open.waits_for_me(),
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
            references: Vec::new(),
            asked: match &question.asked {
                api::Asked::Choice { parts } => Asked::Choice {
                    parts: parts.iter().map(Part::from).collect(),
                },
                // Its terminal shows what this app does not know.
                api::Asked::Unknown => Asked::SomethingElse,
            },
            facts: Facts::default(),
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
fn advice(it: &api::Advice) -> Option<Advice> {
    match it {
        api::Advice::Recommends { answer, why } => Some(Advice::Recommends {
            answer: *answer,
            why: why.clone(),
        }),
        api::Advice::Nothing { why } => Some(Advice::Nothing { why: why.clone() }),
        api::Advice::Unknown => None,
    }
}

impl From<&api::Part> for Part {
    fn from(part: &api::Part) -> Self {
        Self {
            title: part.title.clone(),
            text: part.text.clone(),
            more: None,
            choices: part.choices.clone(),
            advice: part.advice.as_ref().and_then(advice),
            pick: part.pick,
            is_cut: part.is_cut,
        }
    }
}
