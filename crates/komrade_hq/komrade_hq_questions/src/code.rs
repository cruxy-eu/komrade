//! The code that a question is about. The daemon tells an open question with its lines, and one that is over without
//! them: they are read once I am at it.

use std::collections::BTreeSet;

use komrade_kernel::QuestionId;
use komrade_questions_api::{self as api, CodeLines, CodePiece};

use crate::question::{ItemId, Question};

/// Of so many questions the lines stay here that were read.
const KEPT: usize = 50;

/// So many lines show at first, of all pieces together, so that the answers stay near.
pub(crate) const FIRST_LINES: usize = 16;

/// How much of the code of a question shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CodeShows {
    #[default]
    FirstLines,
    All,
}

/// Where the code is scrolled to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sideways {
    Left,
    Right,
}

/// How many lines of `piece` there are to show. One whose lines are on their way has room for them.
fn lines_in(piece: &CodePiece, is: &CodeIs) -> usize {
    match (&piece.lines, is) {
        (CodeLines::Here { text, .. }, _) => text.len(),
        (CodeLines::LeftOut { .. }, CodeIs::NotRead { .. }) | (CodeLines::Unknown, _) => 0,
        (CodeLines::LeftOut { count }, CodeIs::Here | CodeIs::NotAsked | CodeIs::OnTheWay) => {
            *count
        }
    }
}

/// How many lines show of each piece of `code`.
pub(crate) fn lines_that_show(code: &[CodePiece], is: &CodeIs, shows: CodeShows) -> Vec<usize> {
    let mut left = match shows {
        CodeShows::FirstLines => FIRST_LINES,
        CodeShows::All => usize::MAX,
    };
    let shown = code.iter().map(|piece| {
        let shown = lines_in(piece, is).min(left);
        left -= shown;
        shown
    });
    shown.collect()
}

/// How many lines `code` has, when not all of them show at first.
pub(crate) fn rest_of_the_code(code: &[CodePiece], is: &CodeIs) -> Option<usize> {
    let all = code.iter().map(|it| lines_in(it, is)).sum();
    (all > FIRST_LINES).then_some(all)
}

/// What came of reading the code of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeSaid {
    Code(Vec<CodePiece>),
    NotRead { reason: String },
}

/// Whether the code of the question that I am at is there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CodeIs {
    /// All that there is of it, which may be none.
    #[default]
    Here,
    /// I am not at it with its answers, so nobody asked for the lines.
    NotAsked,
    OnTheWay,
    NotRead {
        reason: String,
    },
}

/// The code of the questions that are told without it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ReadCode {
    /// The last one that was read at the end.
    read: Vec<(QuestionId, Vec<CodePiece>)>,
    on_the_way: BTreeSet<QuestionId>,
    not_read: Option<(QuestionId, String)>,
}

impl ReadCode {
    /// Puts the lines into `question` when they were read.
    pub(crate) fn completes(&self, question: &mut Question) -> CodeIs {
        let Some(id) = lacks_lines(question) else {
            return CodeIs::Here;
        };
        if let Some((_, code)) = self.read.iter().find(|(it, _)| it == id) {
            question.code.clone_from(code);
            return CodeIs::Here;
        }
        match &self.not_read {
            Some((it, reason)) if it == id => CodeIs::NotRead {
                reason: reason.clone(),
            },
            Some(_) | None if self.on_the_way.contains(id) => CodeIs::OnTheWay,
            Some(_) | None => CodeIs::NotAsked,
        }
    }

    /// The question whose code is to be read now that I am at `question`, once.
    pub(crate) fn is_at(&mut self, question: &Question) -> Option<QuestionId> {
        let id = lacks_lines(question)?;
        let is_known = self.read.iter().any(|(it, _)| it == id)
            || self.not_read.as_ref().is_some_and(|(it, _)| it == id);
        (!is_known && self.on_the_way.insert(id.clone())).then(|| id.clone())
    }

    pub(crate) fn said(&mut self, question: QuestionId, said: CodeSaid) {
        self.on_the_way.remove(&question);
        match said {
            CodeSaid::Code(code) => self.keeps(question, code),
            CodeSaid::NotRead { reason } => self.not_read = Some((question, reason)),
        }
    }

    /// `question` is not open any more, and is told without its lines from now on. They need not be read again.
    pub(crate) fn was_open(&mut self, question: &api::Question) {
        let is_here = |it: &CodePiece| match &it.lines {
            CodeLines::Here { .. } => true,
            CodeLines::LeftOut { .. } | CodeLines::Unknown => false,
        };
        if !question.code.is_empty() && question.code.iter().all(is_here) {
            self.keeps(question.id.clone(), question.code.clone());
        }
    }

    fn keeps(&mut self, question: QuestionId, code: Vec<CodePiece>) {
        self.read.retain(|(it, _)| *it != question);
        self.read.push((question, code));
        let too_many = self.read.len().saturating_sub(KEPT);
        self.read.drain(..too_many);
    }

    /// What was not read is tried once more, as when I come to it again.
    pub(crate) fn tries_again(&mut self) {
        self.not_read = None;
    }
}

/// The ID of `question` when it was told without its lines.
fn lacks_lines(question: &Question) -> Option<&QuestionId> {
    let is_left_out = |it: &CodePiece| match &it.lines {
        CodeLines::LeftOut { .. } => true,
        CodeLines::Here { .. } | CodeLines::Unknown => false,
    };
    match &question.id {
        ItemId::Question(id) => question.code.iter().any(is_left_out).then_some(id),
        ItemId::Terminal { .. } => None,
    }
}
