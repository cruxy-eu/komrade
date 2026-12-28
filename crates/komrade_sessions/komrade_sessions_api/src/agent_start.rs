//! The agent that a session starts with, and how the command that becomes it gets what it is told first.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use komrade_control_api::Operation;
use komrade_kernel::SessionId;
use serde::{Deserialize, Serialize};

use crate::agent::AgentCli;
use crate::list::{Place, Session};
use crate::operation::StartSessionError;
use crate::{SessionName, Sessions};

/// `start-session-with-agent`: start a session in a directory that is there, with my shell in it, which runs `agent`
/// first. Answered with the session once the agent starts.
///
/// `{ "operation": "start-session-with-agent", "directory": "/git/komrade/main", "agent": { "cli": "claude" } }`
///
/// It is an operation of its own, because an older daemon leaves out a field without a word, and would start the shell
/// alone. The agent is not kept, and neither is what it is told: a session that is down starts again with my shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSessionWithAgent {
    /// An absolute path on the machine of the daemon.
    pub directory: PathBuf,
    /// Where it lives, as [`StartSession`](crate::StartSession::place) says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// What to call it. When it is not there, it is called after its agent: `claude`. It gets a number when it is taken in
    /// its place: `claude-2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<SessionName>,
    pub agent: AgentToStart,
}

impl Operation for StartSessionWithAgent {
    type Feature = Sessions;
    const NAME: &'static str = "start-session-with-agent";
    type Answer = Session;
    type Error = StartSessionError;
}

/// An agent to start in a new session, in my shell, which stays when the agent exits.
///
/// `{ "cli": "claude", "model": "opus", "message": "fix the inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentToStart {
    pub cli: AgentCli,
    /// The one that the agent CLI takes by itself when it is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelName>,
    /// What it is told first. Without it the agent waits for my prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<FirstMessage>,
}

/// A model, as an agent CLI names it: `opus`. With `serde` it is that text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModelName(String);

/// What can be wrong with a [`ModelName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelNameError {
    #[error("a model has a name")]
    Empty,
    /// The agent CLI would read it as an option.
    #[error("the name of a model begins with no dash: `{name}`")]
    BeginsWithDash { name: String },
    #[error("the name of a model has no space and no control character: {name:?}")]
    HasSpace { name: String },
}

impl ModelName {
    pub fn new(name: &str) -> Result<Self, ModelNameError> {
        if name.is_empty() {
            return Err(ModelNameError::Empty);
        }
        if name.starts_with('-') {
            return Err(ModelNameError::BeginsWithDash { name: name.into() });
        }
        if name.contains(|it: char| it.is_whitespace() || it.is_control()) {
            return Err(ModelNameError::HasSpace { name: name.into() });
        }
        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ModelName {
    type Err = ModelNameError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::new(name)
    }
}

impl TryFrom<String> for ModelName {
    type Error = ModelNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(&name)
    }
}

impl From<ModelName> for String {
    fn from(name: ModelName) -> Self {
        name.0
    }
}

/// What an agent is told first, as I wrote it: any text, also of several lines. With `serde` it is that text.
///
/// It may hold what is nobody's business, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FirstMessage(String);

/// What can be wrong with a [`FirstMessage`]. It does not repeat the message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FirstMessageError {
    #[error("a first message is not empty")]
    Empty,
    /// It is handed to a program as an argument, which such a character ends.
    #[error("a first message has no NUL character")]
    HasNul,
    #[error(
        "a first message has {} bytes at most, and this one has {length}: put it in a file and name that",
        FirstMessage::LONGEST
    )]
    TooLong { length: usize },
}

impl FirstMessage {
    /// How many bytes it has at most. Linux takes 128 KiB in one argument of a program.
    pub const LONGEST: usize = 100_000;

    pub fn new(message: impl Into<String>) -> Result<Self, FirstMessageError> {
        let message = message.into();
        if message.trim().is_empty() {
            return Err(FirstMessageError::Empty);
        }
        if message.contains('\0') {
            return Err(FirstMessageError::HasNul);
        }
        if message.len() > Self::LONGEST {
            return Err(FirstMessageError::TooLong {
                length: message.len(),
            });
        }
        Ok(Self(message))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for FirstMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FirstMessage({} bytes)", self.0.len())
    }
}

impl FromStr for FirstMessage {
    type Err = FirstMessageError;

    fn from_str(message: &str) -> Result<Self, Self::Err> {
        Self::new(message)
    }
}

impl TryFrom<String> for FirstMessage {
    type Error = FirstMessageError;

    fn try_from(message: String) -> Result<Self, Self::Error> {
        Self::new(message)
    }
}

impl From<FirstMessage> for String {
    fn from(message: FirstMessage) -> Self {
        message.0
    }
}

/// What the daemon types behind the command that becomes an agent, and nobody else is told. Whoever says it read the
/// terminal of the new session. It is good for one start, so it is no secret once that is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StartTicket(String);

impl StartTicket {
    pub fn new(ticket: impl Into<String>) -> Self {
        Self(ticket.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `take-agent-start`: the command that becomes the agent of the new session `session` is ready, or cannot start it.
/// Answered with what the agent is started with. The daemon forgets that with the answer, so it is taken once.
///
/// `{ "operation": "take-agent-start", "session": "a1b2c3d4", "ticket": "5f0c", "cli": "claude" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeAgentStart {
    pub session: SessionId,
    pub ticket: StartTicket,
    pub cli: AgentCli,
    /// Why it cannot start the agent, for whoever started the session. The answer then holds no agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// What came of [`TakeAgentStart`]: `{ "agent": { "cli": "claude" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStartTaken {
    /// `null` when it was refused.
    pub agent: Option<AgentToStart>,
}

/// Why no agent is to be started. With `serde`: `{ "error": "nothing-asked" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum TakeAgentStartError {
    /// No such agent waits to be started in that session: it was taken before, this came too late, or the ticket is
    /// another one.
    #[error("no agent waits to be started in this session")]
    NothingAsked,
}

impl Operation for TakeAgentStart {
    type Feature = Sessions;
    const NAME: &'static str = "take-agent-start";
    type Answer = AgentStartTaken;
    type Error = TakeAgentStartError;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_message_is_any_text_and_is_kept_as_it_is() {
        for text in ["fix it", "update", "--bg", " \"a\"\n\t'b' $(c) `d`; \n"] {
            assert_eq!(FirstMessage::new(text).unwrap().as_str(), text);
        }
        assert_eq!(FirstMessage::new(" \n"), Err(FirstMessageError::Empty));
        assert_eq!(FirstMessage::new("a\0b"), Err(FirstMessageError::HasNul));
        let length = FirstMessage::LONGEST + 1;
        assert_eq!(
            FirstMessage::new("x".repeat(length)),
            Err(FirstMessageError::TooLong { length })
        );
    }

    #[test]
    fn what_is_written_for_a_programmer_does_not_say_the_message() {
        let agent = AgentToStart {
            cli: AgentCli::Claude,
            model: None,
            message: Some(FirstMessage::new("SECRET").unwrap()),
        };
        let said = format!("{agent:?}");
        assert!(!said.contains("SECRET"), "{said}");
    }

    #[test]
    fn a_model_is_one_word_that_is_no_option() {
        assert_eq!(
            ModelName::new("claude-opus-5-6").unwrap().as_str(),
            "claude-opus-5-6"
        );
        for name in ["", "-c", "two words", "a\nb"] {
            assert!(ModelName::new(name).is_err(), "{name:?}");
        }
    }
}
