//! The check that `AGENTS.md` at the root stays short.
//!
//! Every coding agent reads it whole before it does anything, so each line of it costs every agent.
//! It may hold [`LIMIT`] bytes. What a crate holds stands in the row of that crate, in the file of its group.
//!
//! What the check does not catch:
//!
//! - Text that does not belong in it, while there is room for it.
//! - An `AGENTS.md` in another directory, or a `CLAUDE.md` that says more than the name of this one.

use std::fmt;
use std::io::ErrorKind;
use std::path::Path;

/// The file, relative to the workspace root.
const AGENTS_MD: &str = "AGENTS.md";

/// How large it may be, in bytes: 12 KB.
const LIMIT: usize = 12 * 1024;

/// The directory of the files of the groups, which have a row for each crate.
const ROWS: &str = "docs/specs/architecture/crates/";

/// What is wrong with the `AGENTS.md` below `root`.
pub fn violations(root: &Path) -> Result<Vec<AgentsMdViolation>, AgentsMdError> {
    let size = match std::fs::read(root.join(AGENTS_MD)) {
        Ok(text) => Some(text.len()),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => {
            return Err(AgentsMdError::Unreadable {
                reason: error.to_string(),
            });
        }
    };
    Ok(of_size(size).into_iter().collect())
}

/// What is wrong with an `AGENTS.md` of `size` bytes, or with none.
fn of_size(size: Option<usize>) -> Option<AgentsMdViolation> {
    match size {
        None => Some(AgentsMdViolation::Missing),
        Some(size) if size > LIMIT => Some(AgentsMdViolation::TooLarge { size }),
        Some(_) => None,
    }
}

/// What is wrong with `AGENTS.md`.
#[derive(Debug, PartialEq)]
pub enum AgentsMdViolation {
    /// It is larger than [`LIMIT`].
    TooLarge { size: usize },
    /// It is not there.
    Missing,
}

impl fmt::Display for AgentsMdViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { size } => write!(
                f,
                "{AGENTS_MD} is {size} bytes, and may be {LIMIT}; \
                 what a crate holds belongs in its row, in {ROWS}"
            ),
            Self::Missing => write!(
                f,
                "{AGENTS_MD} is not there, and every agent begins with it"
            ),
        }
    }
}

/// Why `AGENTS.md` could not be measured.
#[derive(Debug, thiserror::Error)]
pub enum AgentsMdError {
    #[error("{AGENTS_MD} cannot be read: {reason}")]
    Unreadable { reason: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_exactly_the_limit_passes() {
        assert_eq!(of_size(Some(12_288)), None);
    }

    #[test]
    fn one_byte_more_fails_and_says_where_the_text_belongs() {
        let violation = of_size(Some(12_289));

        assert_eq!(
            violation,
            Some(AgentsMdViolation::TooLarge { size: 12_289 })
        );
        assert_eq!(
            violation.map(|violation| violation.to_string()).as_deref(),
            Some(
                "AGENTS.md is 12289 bytes, and may be 12288; what a crate holds belongs in its row, \
                 in docs/specs/architecture/crates/"
            )
        );
    }

    #[test]
    fn a_file_that_is_not_there_fails() {
        let violation = of_size(None);

        assert_eq!(violation, Some(AgentsMdViolation::Missing));
        assert_eq!(
            violation.map(|violation| violation.to_string()).as_deref(),
            Some("AGENTS.md is not there, and every agent begins with it")
        );
    }
}
