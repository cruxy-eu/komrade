//! Deleting a question for good. I am asked once before, and the daemon says whether it is done.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::QuestionId;

use crate::question::ItemId;

/// How a question stands that I may delete.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Deletion {
    #[default]
    NotOffered,
    Offered,
    /// I am asked whether I mean it, and am at this answer.
    IsAsked {
        at: DeletionAnswer,
    },
    OnItsWay,
    /// It is there still, and I can delete it again.
    NotDeleted {
        reason: String,
    },
}

/// What I can say when I am asked. I start on the one that loses nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DeletionAnswer {
    #[default]
    KeepIt,
    DeleteForGood,
}

impl DeletionAnswer {
    fn other(self) -> Self {
        match self {
            Self::KeepIt => Self::DeleteForGood,
            Self::DeleteForGood => Self::KeepIt,
        }
    }
}

/// What came of deleting a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeletionOutcome {
    Deleted,
    /// Nobody is shown it any more, and the archive may still have it.
    MayBeInTheArchive {
        reason: String,
    },
    NotDeleted {
        reason: String,
    },
}

/// What I delete in this window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Deleting {
    asked: Option<(QuestionId, DeletionAnswer)>,
    /// Those of which the daemon did not say yet what came of it. One can be off every list by then.
    on_the_way: BTreeSet<QuestionId>,
    /// Why, of each that was not deleted.
    not_deleted: BTreeMap<QuestionId, String>,
    /// Those that the daemon which runs now took off every list. What was asked for before that may still bring one.
    deleted: BTreeSet<QuestionId>,
}

impl Deleting {
    pub(crate) fn stands(&self, question: &QuestionId) -> Deletion {
        if self.on_the_way.contains(question) {
            return Deletion::OnItsWay;
        }
        if let Some((asked, at)) = &self.asked
            && asked == question
        {
            return Deletion::IsAsked { at: *at };
        }
        match self.not_deleted.get(question) {
            Some(reason) => Deletion::NotDeleted {
                reason: reason.clone(),
            },
            None => Deletion::Offered,
        }
    }

    pub(crate) fn has_deleted(&self, question: &QuestionId) -> bool {
        self.deleted.contains(question)
    }

    pub(crate) fn asks(&mut self, question: QuestionId) {
        self.asked = Some((question, DeletionAnswer::default()));
    }

    pub(crate) fn goes_to_the_other_answer(&mut self) {
        if let Some((_, at)) = &mut self.asked {
            *at = at.other();
        }
    }

    /// I do not mean it, or went on to something else.
    pub(crate) fn leaves(&mut self) {
        self.asked = None;
    }

    /// Nobody is asked about a question that is out of sight.
    pub(crate) fn is_at(&mut self, at: Option<&ItemId>) {
        self.asked
            .take_if(|(it, _)| at != Some(&ItemId::Question(it.clone())));
    }

    /// The question that is deleted now that I said so.
    pub(crate) fn agrees(&mut self) -> Option<QuestionId> {
        let (question, _) = self.asked.take()?;
        self.not_deleted.remove(&question);
        self.on_the_way.insert(question.clone());
        Some(question)
    }

    /// The daemon said what came of deleting `question`, or cannot be heard.
    pub(crate) fn came(&mut self, question: &QuestionId) {
        self.on_the_way.remove(question);
    }

    pub(crate) fn is_not_deleted(&mut self, question: QuestionId, reason: String) {
        self.not_deleted.insert(question, reason);
    }

    /// Another daemon runs now. It has a question again that the archive kept.
    pub(crate) fn is_another_daemon(&mut self) {
        self.deleted.clear();
    }

    /// `question` is off every list. Only what came of the request says whether the archive has it still.
    pub(crate) fn is_gone(&mut self, question: &QuestionId) {
        self.asked.take_if(|(it, _)| it == question);
        self.not_deleted.remove(question);
        self.deleted.insert(question.clone());
    }
}
