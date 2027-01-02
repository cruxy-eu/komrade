//! The code that a question is about. The daemon tells an open question with its lines, and one that is over without
//! them: they are read once I am at it.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::QuestionId;
use komrade_questions_api::{self as api, CodeLines, CodePiece};

use crate::question::{ItemId, Question};

/// Of so many questions the lines stay here that were read.
const KEPT: usize = 50;

/// So many lines show at first, of all pieces together and of each one some, so that the answers stay near.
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
    let all: Vec<_> = code.iter().map(|it| lines_in(it, is)).collect();
    match shows {
        CodeShows::FirstLines => first_lines(&all),
        CodeShows::All => all,
    }
}

/// As many of each piece as of every other one, and what a short one leaves goes to the longer ones. So no file stands
/// there without a line.
fn first_lines(all: &[usize]) -> Vec<usize> {
    let mut shown = vec![0; all.len()];
    for _ in 0..FIRST_LINES {
        let has_more = (0..all.len()).filter(|at| shown[*at] < all[*at]);
        let Some(least) = has_more.min_by_key(|at| shown[*at]) else {
            break;
        };
        shown[least] += 1;
    }
    shown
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
    /// Why, of each that could not be read.
    not_read: BTreeMap<QuestionId, String>,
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
        match (self.not_read.get(id), self.on_the_way.contains(id)) {
            (_, true) => CodeIs::OnTheWay,
            (Some(reason), false) => CodeIs::NotRead {
                reason: reason.clone(),
            },
            (None, false) => CodeIs::NotAsked,
        }
    }

    /// The question whose code is to be read now that I am at `question`, once.
    pub(crate) fn is_at(&mut self, question: &Question) -> Option<QuestionId> {
        let id = lacks_lines(question)?;
        let is_known = self.read.iter().any(|(it, _)| it == id) || self.not_read.contains_key(id);
        (!is_known && self.on_the_way.insert(id.clone())).then(|| id.clone())
    }

    pub(crate) fn said(&mut self, question: QuestionId, said: CodeSaid) {
        self.on_the_way.remove(&question);
        match said {
            CodeSaid::Code(code) => self.keeps(question, code),
            CodeSaid::NotRead { reason } => {
                self.not_read.insert(question, reason);
            }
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

    pub(crate) fn lets_go(&mut self, question: &QuestionId) {
        self.read.retain(|(it, _)| it != question);
        self.on_the_way.remove(question);
        self.not_read.remove(question);
    }

    /// What was not read of `question` is tried once more, as when I come to it again.
    pub(crate) fn tries_again(&mut self, question: &ItemId) {
        if let ItemId::Question(id) = question {
            self.not_read.remove(id);
        }
    }

    /// The daemon was away, so all that was not read is tried once more when I am at it.
    pub(crate) fn tries_all_again(&mut self) {
        self.not_read.clear();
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
