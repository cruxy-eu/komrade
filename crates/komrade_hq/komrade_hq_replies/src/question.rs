//! What names a question of an agent, and an answer to it.

use std::collections::BTreeSet;
use std::fmt;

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

/// The answer to one part of a question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given {
    /// The numbers of the answers that I chose, from 1.
    pub answers: BTreeSet<usize>,
    pub words: Option<QuestionText>,
}

impl Given {
    pub fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.words.is_none()
    }
}
