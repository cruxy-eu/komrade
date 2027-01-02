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
    /// I am asked whether I mean it.
    IsAsked,
    OnItsWay,
    /// It is there still, and I can delete it again.
    NotDeleted {
        reason: String,
    },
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
    asked: Option<QuestionId>,
    on_the_way: BTreeSet<QuestionId>,
    /// Why, of each that was not deleted.
    not_deleted: BTreeMap<QuestionId, String>,
    /// Those that are gone. What was asked for before that may still bring one.
    deleted: BTreeSet<QuestionId>,
}

impl Deleting {
    pub(crate) fn stands(&self, question: &QuestionId) -> Deletion {
        if self.on_the_way.contains(question) {
            return Deletion::OnItsWay;
        }
        if self.asked.as_ref() == Some(question) {
            return Deletion::IsAsked;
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
        self.asked = Some(question);
    }

    /// I do not mean it, or went on to something else.
    pub(crate) fn leaves(&mut self) {
        self.asked = None;
    }

    /// Nobody is asked about a question that is out of sight.
    pub(crate) fn is_at(&mut self, at: Option<&ItemId>) {
        self.asked
            .take_if(|it| at != Some(&ItemId::Question(it.clone())));
    }

    /// The question that is deleted now that I said so.
    pub(crate) fn agrees(&mut self) -> Option<QuestionId> {
        let question = self.asked.take()?;
        self.not_deleted.remove(&question);
        self.on_the_way.insert(question.clone());
        Some(question)
    }

    pub(crate) fn is_not_deleted(&mut self, question: QuestionId, reason: String) {
        // Somebody may have said since that it is gone.
        if self.on_the_way.remove(&question) {
            self.not_deleted.insert(question, reason);
        }
    }

    pub(crate) fn is_gone(&mut self, question: &QuestionId) {
        self.asked.take_if(|it| it == question);
        self.on_the_way.remove(question);
        self.not_deleted.remove(question);
        self.deleted.insert(question.clone());
    }
}
