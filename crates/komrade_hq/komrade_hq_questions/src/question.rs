//! What an agent asks me, and how that stands or ended.

use std::cmp::Ordering;

use komrade_hq_shell::{PullRequestRef, Timestamp};
use komrade_kernel::{QuestionId, SessionAddress, SessionId, TicketKey};
pub use komrade_questions_api::{
    Advice, AnsweredWhere, Change, Choice, Facts, How, Pick, Reached, Sent, Undoing,
};
use komrade_questions_api::{CodePiece, PartGiven, QuestionText};

use crate::writing::Saying;

/// What names one thing on the list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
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
    /// The code that it is about.
    pub code: Vec<CodePiece>,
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

impl Kind {
    /// Whether a key answers it as soon as I am at it, and `⏎` with what is recommended. What nothing takes back has to
    /// stand before me first, and I choose it myself.
    pub(crate) fn is_answered_at_once(self) -> bool {
        match self {
            Self::Final => false,
            Self::Question | Self::Plan | Self::Permission | Self::Alarm | Self::SomethingElse => {
                true
            }
        }
    }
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
    /// What I answered after that, each in the place of the one before.
    pub changes: Vec<Change>,
    /// What I answered from here last, which another answer takes the place of.
    pub last_answer: Option<Sent>,
}

impl Ended {
    /// Whether its agent has my last answer, or is about to. The same one again would tell it nothing.
    pub fn is_told_the_last(&self) -> bool {
        match self.changes.last() {
            Some(change) => change.reached != Reached::Nobody,
            None => matches!(self.how, How::Answered | How::InItsMailbox),
        }
    }

    /// When the answer that counts was given, or it ended without another one.
    pub fn answered_at(&self) -> Timestamp {
        self.changes.last().map_or(self.at, |it| it.sent.at)
    }

    /// What I answered first, when another answer counts.
    pub fn first(&self) -> Option<&Sent> {
        self.sent.as_ref().filter(|_| !self.changes.is_empty())
    }

    /// What I answered, as far as that is known: when nobody knows it, none of its answers is mine.
    pub fn given(&self) -> &[PartGiven] {
        match (&self.last_answer, &self.how) {
            (Some(sent), _) => &sent.given,
            (None, How::InItsTerminal { given }) => given.as_deref().unwrap_or_default(),
            (
                None,
                How::Answered
                | How::InItsMailbox
                | How::WentOn
                | How::NotKnown
                | How::AskerGone
                | How::Unknown,
            ) => &[],
        }
    }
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

    /// Whether `saying` answers it, which is for a question of one part. What nothing takes back is mine to decide.
    pub fn takes(&self, saying: Saying) -> bool {
        let is_of_one_part = self.parts().len() == 1;
        match (self.kind(), saying) {
            (Kind::Final, Saying::YouDecide) => false,
            (Kind::Final, Saying::Explain | Saying::NoneOfThese)
            | (
                Kind::Question | Kind::Plan | Kind::Permission | Kind::Alarm | Kind::SomethingElse,
                _,
            ) => is_of_one_part,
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
