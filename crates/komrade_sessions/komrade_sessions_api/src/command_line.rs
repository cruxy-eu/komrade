//! What my shell runs first in a session that starts.

use std::fmt;

use serde::{Deserialize, Serialize};

/// One line for my shell, as `npm run dev`, with no space around it. With `serde` it is that text.
///
/// It is typed in a terminal, where a line break or another control character would be a key that I press, and where a
/// line longer than [`LONGEST`](Self::LONGEST) may be cut before the shell reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommandLine(String);

/// What can be wrong with a [`CommandLine`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandLineError {
    #[error("a command is not empty")]
    Empty,
    #[error("a command is one line, with no control character: {line:?}")]
    HasControlCharacter { line: String },
    #[error(
        "a command has {} bytes at most, and this one has {length}: put it in a script",
        CommandLine::LONGEST
    )]
    TooLong { length: usize },
}

impl CommandLine {
    /// How many bytes it has at most. A terminal holds 1,024 of a line that nobody reads yet, on macOS, and takes no
    /// more: a longer command would never run.
    pub const LONGEST: usize = 1_000;

    pub fn new(line: &str) -> Result<Self, CommandLineError> {
        let line = line.trim();
        if line.is_empty() {
            return Err(CommandLineError::Empty);
        }
        if line.contains(char::is_control) {
            return Err(CommandLineError::HasControlCharacter { line: line.into() });
        }
        if line.len() > Self::LONGEST {
            return Err(CommandLineError::TooLong { length: line.len() });
        }
        Ok(Self(line.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CommandLine {
    type Error = CommandLineError;

    fn try_from(line: String) -> Result<Self, Self::Error> {
        Self::new(&line)
    }
}

impl From<CommandLine> for String {
    fn from(line: CommandLine) -> Self {
        line.0
    }
}

impl fmt::Display for CommandLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_one_line_of_text_with_nothing_around_it() {
        for line in ["npm run dev", "echo 'Enter' ; C-c", "echo \u{e9}"] {
            assert_eq!(CommandLine::new(line).unwrap().as_str(), line);
        }
        assert_eq!(CommandLine::new(" ls \n").unwrap().as_str(), "ls");
    }

    #[test]
    fn a_command_that_a_terminal_would_cut_is_refused_by_its_bytes() {
        let longest = "x".repeat(CommandLine::LONGEST);
        assert_eq!(CommandLine::new(&longest).unwrap().as_str(), longest);
        for line in [format!("{longest}x"), "\u{e9}".repeat(501)] {
            let length = line.len();
            assert_eq!(
                CommandLine::new(&line),
                Err(CommandLineError::TooLong { length })
            );
        }
    }

    #[test]
    fn a_line_break_and_a_control_character_are_refused_and_so_is_nothing() {
        for line in [
            "ls\nrm x",
            "ls\rrm x",
            "ls\tx",
            "ls \u{1b}[A",
            "ls \u{3} x",
            "a\u{7f}b",
        ] {
            let refused = CommandLine::new(line).unwrap_err();
            let line = line.to_owned();
            assert_eq!(refused, CommandLineError::HasControlCharacter { line });
        }
        assert_eq!(CommandLine::new(" \n"), Err(CommandLineError::Empty));
    }
}
