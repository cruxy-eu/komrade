//! What somebody wrote for a worker. It is cleaned where it is made, so nothing that is kept can move a cursor or colour a
//! terminal.

use std::fmt;

use komrade_text::{is_blank, one_line, several_lines};

/// What a mission is to reach, in one line.
#[derive(Clone, PartialEq, Eq)]
pub struct Objective(String);

/// Why a text is no [`Objective`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ObjectiveError {
    #[error("a mission has an objective")]
    Empty,
    #[error("an objective is at most {most} characters, and this one has {given}")]
    TooLong { most: usize, given: usize },
}

impl Objective {
    /// As many characters as an objective has at most.
    pub const LONGEST: usize = 200;

    pub fn new(text: &str) -> Result<Self, ObjectiveError> {
        let line = one_line(text);
        match line.chars().count() {
            0 => Err(ObjectiveError::Empty),
            given if given > Self::LONGEST => Err(ObjectiveError::TooLong {
                most: Self::LONGEST,
                given,
            }),
            _ => Ok(Self(line)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Objective {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Objective({} characters)", self.0.chars().count())
    }
}

/// What a worker is to do. It stands alone: the worker gets nothing else of what its coordinator knows.
#[derive(Clone, PartialEq, Eq)]
pub struct Brief(String);

/// Why a text is no [`Brief`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BriefError {
    #[error("a task has a brief")]
    Empty,
    #[error(
        "a brief is at most {most} bytes, and this one has {given}: write the rest to a file, and name its path"
    )]
    TooLong { most: usize, given: usize },
}

impl Brief {
    /// As many bytes as a brief has at most.
    pub const LARGEST: usize = 64 * 1024;

    pub fn new(text: &str) -> Result<Self, BriefError> {
        let text = several_lines(text);
        if is_blank(&text) {
            return Err(BriefError::Empty);
        }
        if text.len() > Self::LARGEST {
            return Err(BriefError::TooLong {
                most: Self::LARGEST,
                given: text.len(),
            });
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Brief {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Brief({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_objective_is_one_line_that_says_something() {
        assert_eq!(
            Objective::new(" Search\nit ").unwrap().as_str(),
            "Search it"
        );
        assert_eq!(Objective::new(" \n"), Err(ObjectiveError::Empty));
        let (most, given) = (Objective::LONGEST, Objective::LONGEST + 1);
        let error = ObjectiveError::TooLong { most, given };
        assert_eq!(Objective::new(&"a".repeat(given)), Err(error));
    }

    #[test]
    fn a_brief_says_something_and_is_no_book() {
        assert_eq!(
            Brief::new("Do it.\nTest it.").unwrap().as_str(),
            "Do it.\nTest it."
        );
        assert_eq!(Brief::new(" \n "), Err(BriefError::Empty));
        let (most, given) = (Brief::LARGEST, Brief::LARGEST + 1);
        let error = BriefError::TooLong { most, given };
        assert_eq!(Brief::new(&"a".repeat(given)), Err(error));
    }

    #[test]
    fn no_debug_says_what_somebody_wrote() {
        let said = format!(
            "{:?} {:?}",
            Objective::new("ab").unwrap(),
            Brief::new("cde").unwrap()
        );
        assert_eq!(said, "Objective(2 characters) Brief(3 bytes)");
    }
}
