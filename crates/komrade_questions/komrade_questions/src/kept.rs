//! What is kept of the questions, and where: each has one place from the moment it is asked, which is also its place in the
//! decision log once it is over.
//!
//! The core names what has to be kept, and calls none of this: the edge does.

use chrono::{DateTime, Utc};
use komrade_kernel::QuestionId;

use crate::changing::Change;
use crate::questions::{How, Over, Question, Sent};

/// A question as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptQuestion {
    /// With what I answered, when I did. It comes back to the list when the daemon starts again.
    Open {
        question: Question,
        sent: Option<Sent>,
    },
    /// It is in the log for good.
    Over(Over),
}

/// Why something is no question that is kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeptQuestionError {
    #[error("its agent has an answer from here, and there is none")]
    NoAnswer,
    #[error("another answer takes the place of one from here, and there is none")]
    NothingToChange,
}

impl KeptQuestion {
    /// `question` with what I answered, when I did, and with how and when it ended, once it is over.
    pub fn new(
        question: Question,
        sent: Option<Sent>,
        ended: Option<(How, DateTime<Utc>)>,
    ) -> Result<Self, KeptQuestionError> {
        match (sent, ended) {
            (None, Some((How::Answered | How::InItsMailbox, _))) => {
                Err(KeptQuestionError::NoAnswer)
            }
            (sent, None) => Ok(Self::Open { question, sent }),
            (sent, Some((how, at))) => Ok(Self::Over(Over {
                question,
                sent,
                how,
                at,
                changes: Vec::new(),
            })),
        }
    }

    /// The same with what I answered `later`, each in the place of the one before.
    pub fn with_changes(self, later: Vec<Change>) -> Result<Self, KeptQuestionError> {
        match self {
            it if later.is_empty() => Ok(it),
            Self::Over(over) if over.sent.is_some() => Ok(Self::Over(Over {
                changes: later,
                ..over
            })),
            Self::Open { .. } | Self::Over(_) => Err(KeptQuestionError::NothingToChange),
        }
    }

    pub fn question(&self) -> &Question {
        match self {
            Self::Open { question, .. } | Self::Over(Over { question, .. }) => question,
        }
    }
}

/// What a store has for a daemon that starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedQuestions {
    /// Every question that is not over, the last ones that are, and every other one whose asker is still to be told what I
    /// answered after that.
    pub questions: Vec<KeptQuestion>,
    /// Those that are not over, and are nothing that this build reads.
    pub unreadable: Vec<QuestionId>,
    /// Those that were deleted.
    pub deleted: Vec<QuestionId>,
}

/// One question of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogRow {
    Over(Box<Over>),
    /// It is there, and is nothing that this build reads.
    Unreadable {
        id: QuestionId,
        reason: String,
    },
}

impl LogRow {
    pub fn id(&self) -> &QuestionId {
        match self {
            Self::Over(over) => &over.question.id,
            Self::Unreadable { id, .. } => id,
        }
    }
}

/// Questions of the log that follow one another, the one that ended last first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogPage {
    pub rows: Vec<LogRow>,
    /// The last of them when there are older ones: those before it are the next page.
    pub older: Option<QuestionId>,
}

impl LogPage {
    /// The first `most` of `rows`, which has one more when there is one.
    pub fn first(most: usize, mut rows: Vec<LogRow>) -> Self {
        let has_more = rows.len() > most;
        rows.truncate(most);
        let last = rows.last().filter(|_| has_more);
        Self {
            older: last.map(|it| it.id().clone()),
            rows,
        }
    }
}

/// Where the questions of a daemon are kept.
pub trait QuestionStore: Send + Sync {
    /// Every question that is not over, and of those that are the last `over` and each one that [waits to be
    /// told](Over::has_a_change_to_tell), however long ago it ended. One of these that cannot be read is left out: a
    /// [`page`](Self::page) has it.
    fn load(
        &self,
        over: usize,
    ) -> impl Future<Output = Result<LoadedQuestions, QuestionStoreError>> + Send;

    /// Keeps `question`, in place of what was kept with its ID.
    fn save(
        &self,
        question: &KeptQuestion,
    ) -> impl Future<Output = Result<(), QuestionStoreError>> + Send;

    /// Takes out all that is kept of the question `id`, and keeps that it was deleted. One that is not there is deleted as well.
    ///
    /// Nothing holds a later [`save`](Self::save) of the same ID back, which keeps it again: [`Questions`](crate::Questions)
    /// asks for none.
    fn delete(
        &self,
        id: &QuestionId,
    ) -> impl Future<Output = Result<(), QuestionStoreError>> + Send;

    /// The question `id` of the log. `None` when it is not over, or nobody asked it.
    fn one(
        &self,
        id: &QuestionId,
    ) -> impl Future<Output = Result<Option<LogRow>, QuestionStoreError>> + Send;

    /// Those that are over, the one that ended last first and `most` at most: the last ones, or those before the question
    /// `before`. Of two that ended in one moment, the one with the later ID comes first.
    ///
    /// `None` when `before` is not in the log.
    fn page(
        &self,
        before: Option<&QuestionId>,
        most: usize,
    ) -> impl Future<Output = Result<Option<LogPage>, QuestionStoreError>> + Send;
}

/// Why the questions were not read or written. No `reason` repeats what somebody asked or answered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuestionStoreError {
    /// It may work the next time.
    #[error("the questions are not available: {reason}")]
    Unavailable { reason: String },
    /// What keeps them is damaged, and says the same each time.
    #[error("the questions cannot be read or written: {reason}")]
    Damaged { reason: String },
}

impl QuestionStoreError {
    pub fn into_reason(self) -> String {
        match self {
            Self::Unavailable { reason } | Self::Damaged { reason } => reason,
        }
    }
}

/// Every store of the questions, as one trait: what the feature keeps in a daemon's archive.
pub trait QuestionStores: Send + Sync {
    type QuestionStore: QuestionStore;

    fn questions(&self) -> &Self::QuestionStore;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asked::{Asked, Choice, Facts, Part, Parts, Pick};
    use crate::asker::{AgentStart, Asker, Standing};
    use crate::given::{Given, PartGiven};

    fn parts() -> Parts {
        let choices = vec![Choice::new("red", None), Choice::new("blue", None)];
        Parts::new(vec![Part::new(
            "Which one?",
            None,
            choices,
            None,
            Pick::One,
        )])
        .unwrap()
    }

    fn question(id: &str) -> Question {
        Question {
            id: id.parse().unwrap(),
            asker: Asker {
                session: "a1b2c3d4".into(),
                start: AgentStart::new("one"),
                standing: Standing::StandsStill,
                process: None,
                helper: None,
                prompt: None,
                order: 1,
            },
            address: None,
            refs: Vec::new(),
            asked: Asked::Choice(parts()),
            facts: Facts::default(),
            code: None,
            asked_at: DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_question_that_its_agent_has_an_answer_to_from_here_has_one() {
        let asked = question("q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8");
        let answer = PartGiven {
            answers: [2].into(),
            words: None,
        };
        let sent = Sent {
            given: Given::to(&parts(), vec![answer]).unwrap(),
            at: DateTime::UNIX_EPOCH,
        };
        let ended = |how| Some((how, DateTime::UNIX_EPOCH));
        let kept = |sent, ended| KeptQuestion::new(asked.clone(), sent, ended);

        let no_answer = kept(None, ended(How::Answered));
        assert_eq!(no_answer, Err(KeptQuestionError::NoAnswer));
        for sent in [None, Some(sent.clone())] {
            let open = kept(sent.clone(), None);
            assert!(matches!(open, Ok(KeptQuestion::Open { sent: kept, .. }) if kept == sent));
        }
        for (sent, how) in [
            (Some(sent.clone()), How::Answered),
            (Some(sent.clone()), How::WentOn),
            (Some(sent), How::NotKnown),
            (None, How::NotKnown),
            (None, How::AskerGone),
        ] {
            let over = kept(sent, ended(how));
            assert!(matches!(over, Ok(KeptQuestion::Over(_))));
        }
    }

    #[test]
    fn only_a_question_that_is_over_and_that_i_answered_has_another_answer() {
        let sent = Sent {
            given: Given::to(
                &parts(),
                vec![PartGiven {
                    answers: [1].into(),
                    words: None,
                }],
            )
            .unwrap(),
            at: DateTime::UNIX_EPOCH,
        };
        let change = crate::Change {
            sent: sent.clone(),
            reached: crate::Reached::NotYet,
        };
        let asked = question("q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8");
        let with_one = |sent, ended| {
            let kept = KeptQuestion::new(asked.clone(), sent, ended).unwrap();
            kept.with_changes(vec![change.clone()])
        };
        let ended = Some((How::NotKnown, DateTime::UNIX_EPOCH));
        let refused = Err(KeptQuestionError::NothingToChange);
        assert_eq!(with_one(Some(sent.clone()), None), refused);
        assert_eq!(with_one(None, ended.clone()), refused);
        assert!(with_one(Some(sent), ended).is_ok());
    }

    #[test]
    fn a_page_says_whether_there_are_older_ones() {
        let row = |character: &str| LogRow::Unreadable {
            id: format!("q-{}", character.repeat(QuestionId::LENGTH))
                .parse()
                .unwrap(),
            reason: "a test made it so".to_owned(),
        };
        let rows = vec![row("a"), row("b")];

        let first = LogPage::first(1, rows.clone());
        assert_eq!(
            (first.rows.len(), first.older.as_ref()),
            (1, Some(rows[0].id()))
        );
        let all = LogPage::first(2, rows.clone());
        assert_eq!((all.rows.len(), all.older), (2, None));
        assert_eq!(LogPage::first(0, rows).older, None);
    }
}
