//! What an agent asks me, and how that stands or ended.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;

use komrade_hq_shell::{PullRequestRef, Timestamp};
use komrade_kernel::{ProjectName, SessionAddress, SessionId};

/// What names a question.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct QuestionId(String);

impl QuestionId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What names one thing on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemId {
    Question(QuestionId),
    /// Whatever this session waits for in its terminal.
    Terminal(SessionId),
}

impl ItemId {
    /// Any order that is the same each time, for two that are alike in everything else.
    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Question(one), Self::Question(other)) => one.cmp(other),
            (Self::Terminal(one), Self::Terminal(other)) => one.as_str().cmp(other.as_str()),
            (Self::Question(_), Self::Terminal(_)) => Ordering::Less,
            (Self::Terminal(_), Self::Question(_)) => Ordering::Greater,
        }
    }
}

/// What somebody asked or answered.
///
/// Its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct QuestionText(String);

impl QuestionText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for QuestionText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "QuestionText({} bytes)", self.0.len())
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

/// Something that a question is about, next to the workspace of its agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    Project(ProjectName),
    PullRequest(PullRequestRef),
    Ticket(TicketName),
}

/// What a ticket is called where it is kept, such as `SHOP-41`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketName(String);

impl TicketName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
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
    /// A question whose answer nothing takes back.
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub answer: QuestionText,
    pub leads_to: Option<QuestionText>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advice {
    /// The number of the answer, from 1.
    Recommends {
        answer: usize,
        why: Option<QuestionText>,
    },
    Nothing {
        why: QuestionText,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    One,
    Several,
}

/// What its agent said around a question, as far as it did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// What else waits for the answer.
    pub holds_up: Option<QuestionText>,
    /// What happens when I say nothing.
    pub without_an_answer: Option<QuestionText>,
    pub undoing: Option<Undoing>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undoing {
    CanBeUndone,
    Final,
}

/// A question that is not over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenQuestion {
    pub question: Question,
    pub standing: Standing,
    pub answered: AnsweredWhere,
    /// What I answered, when its agent does not have it yet.
    pub sent: Option<Sent>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnsweredWhere {
    Here,
    InItsTerminal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub given: Vec<Given>,
    pub at: Timestamp,
}

/// The answer to one part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given {
    /// The numbers of the answers that I chose, from 1.
    pub answers: BTreeSet<usize>,
    pub words: Option<QuestionText>,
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
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    AnsweredHere {
        given: Vec<Given>,
    },
    /// Without what I said when nobody could read that.
    AnsweredInItsTerminal {
        given: Option<Vec<Given>>,
    },
    /// Its agent did not wait for me.
    WentOn {
        with: Option<QuestionText>,
    },
}

impl Question {
    pub fn kind(&self) -> Kind {
        match &self.asked {
            Asked::Choice { .. } if self.facts.undoing == Some(Undoing::Final) => Kind::Final,
            Asked::Choice { .. } => Kind::Question,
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
    /// The number of the answer that its agent recommends, and why.
    pub fn recommends(&self) -> Option<(usize, Option<&QuestionText>)> {
        match self.advice.as_ref()? {
            Advice::Recommends { answer, why } => (1..=self.choices.len())
                .contains(answer)
                .then_some((*answer, why.as_ref())),
            Advice::Nothing { .. } => None,
        }
    }
}
