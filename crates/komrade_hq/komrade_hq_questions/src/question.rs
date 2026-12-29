//! What an agent asks me, and how that stands or ended.

use std::cmp::Ordering;

use komrade_hq_shell::{PullRequestRef, Timestamp};
use komrade_kernel::{QuestionId, SessionAddress, SessionId, TicketKey};
pub use komrade_questions_api::{Advice, AnsweredWhere, Choice, Facts, Pick, Sent, Undoing};
use komrade_questions_api::{PartGiven, QuestionText};

/// What names one thing on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemId {
    Question(QuestionId),
    /// Whatever this session waits for in its terminal, or a helper of its agent.
    Terminal {
        session: SessionId,
        helper: Option<String>,
    },
}

impl ItemId {
    /// Any order that is the same each time, for two that are alike in everything else.
    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Question(one), Self::Question(other)) => one.cmp(other),
            (
                Self::Terminal { session, helper },
                Self::Terminal {
                    session: other,
                    helper: other_helper,
                },
            ) => {
                let by_session = session.as_str().cmp(other.as_str());
                by_session.then_with(|| helper.cmp(other_helper))
            }
            (Self::Question(_), Self::Terminal { .. }) => Ordering::Less,
            (Self::Terminal { .. }, Self::Question(_)) => Ordering::Greater,
        }
    }
}

/// Something that an agent wants of me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: ItemId,
    pub asker: Asker,
    /// What it is about, as far as anybody knew when it was asked.
    pub references: Vec<Reference>,
    pub asked: Asked,
    pub facts: Facts,
    pub asked_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asker {
    pub session: SessionId,
    /// Missing for a session that is in no workspace.
    pub address: Option<SessionAddress>,
}

/// Something that a question is about. Its project is no such thing: the address of whoever asks names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    PullRequest(PullRequestRef),
    Ticket(TicketKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// To choose, or to say in my own words. Several parts are answered as a whole.
    Choice { parts: Vec<Part> },
    /// Whether it may do what it planned.
    Plan {
        title: QuestionText,
        plan: QuestionText,
    },
    /// Whether it may do something, such as run this command.
    Permission { wants: Option<QuestionText> },
    /// I have to do something that it cannot do itself.
    Alarm {
        title: QuestionText,
        more: Option<QuestionText>,
    },
    /// It waits for something in its terminal that nobody says more of.
    SomethingElse,
}

/// The kind of a question, for a list that tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Question,
    /// A question whose answer nothing takes back, or may not.
    Final,
    Plan,
    Permission,
    Alarm,
    SomethingElse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// A few words for it, which tell several parts apart.
    pub title: Option<QuestionText>,
    pub text: QuestionText,
    /// What is good to know for it.
    pub more: Option<QuestionText>,
    /// Without any, only my own words answer it.
    pub choices: Vec<Choice>,
    pub advice: Option<Advice>,
    pub pick: Pick,
    /// Whether something of it was too long, and is not all here.
    pub is_cut: bool,
}

/// A question that is not over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenQuestion {
    pub question: Question,
    pub standing: Standing,
    pub answered: AnsweredWhere,
    /// What I answered, when its agent does not have it yet.
    pub sent: Option<Sent>,
    /// Whether it needs me, as the daemon counts it: also when nobody took what I answered.
    pub waits_for_me: bool,
}

/// Whether the agent that asks stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    StandsStill {
        since: Timestamp,
    },
    WorksOn,
    /// Nobody says it.
    NotKnown,
}

/// A question that is over, and is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecidedQuestion {
    pub question: Question,
    pub ended: Ended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub how: How,
    /// What I answered from here, whatever its agent went on with.
    pub sent: Option<Sent>,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    AnsweredHere {
        given: Vec<PartGiven>,
    },
    /// Without what I said when nobody could read that.
    AnsweredInItsTerminal {
        given: Option<Vec<PartGiven>>,
    },
    /// Its agent did not wait for me.
    WentOn {
        with: Option<QuestionText>,
    },
    /// Its agent went on, and I may have answered in its terminal.
    NotKnown,
    /// Its agent runs no more.
    AskerGone,
    /// In a way that this app does not know.
    Unknown,
}

impl Question {
    pub fn kind(&self) -> Kind {
        match &self.asked {
            Asked::Choice { .. } => match self.facts.undoing {
                // What this app does not know may be as final, so no key answers it by itself.
                Some(Undoing::Final | Undoing::Unknown) => Kind::Final,
                Some(Undoing::CanBeUndone) | None => Kind::Question,
            },
            Asked::Plan { .. } => Kind::Plan,
            Asked::Permission { .. } => Kind::Permission,
            Asked::Alarm { .. } => Kind::Alarm,
            Asked::SomethingElse => Kind::SomethingElse,
        }
    }

    /// Its parts, when it is one to choose in.
    pub fn parts(&self) -> &[Part] {
        match &self.asked {
            Asked::Choice { parts } => parts,
            Asked::Plan { .. }
            | Asked::Permission { .. }
            | Asked::Alarm { .. }
            | Asked::SomethingElse => &[],
        }
    }
}

impl OpenQuestion {
    /// Where it is answered: whatever is no choice has to be in its terminal, also when nobody says so.
    pub fn answered_where(&self) -> AnsweredWhere {
        match &self.question.asked {
            Asked::Choice { .. } => self.answered,
            Asked::Plan { .. }
            | Asked::Permission { .. }
            | Asked::Alarm { .. }
            | Asked::SomethingElse => AnsweredWhere::InItsTerminal,
        }
    }
}

impl Part {
    /// Whether there is an answer with this number.
    pub fn offers(&self, number: usize) -> bool {
        (1..=self.choices.len()).contains(&number)
    }

    /// The number of the answer that its agent recommends, and why.
    pub fn recommends(&self) -> Option<(usize, Option<&QuestionText>)> {
        match self.advice.as_ref()? {
            Advice::Recommends { answer, why } => {
                self.offers(*answer).then_some((*answer, why.as_ref()))
            }
            Advice::Nothing { .. } | Advice::Unknown => None,
        }
    }
}
