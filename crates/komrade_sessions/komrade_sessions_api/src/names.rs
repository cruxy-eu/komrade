//! The names of tmux that an operation takes. One that tmux could not have given is refused before anything is asked
//! of tmux, which would read more in it than a name.

use serde::{Deserialize, Serialize};

/// What tmux calls a session, whoever started it: `notes`, or `komrade/fix-inbox/claude`.
///
/// Any name that tmux lists is one, also `v0.13` and `n:1`. It is the whole name and no target: it never means a window,
/// an ID or a pattern.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TerminalName(String);

/// What can be wrong with a [`TerminalName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TerminalNameError {
    #[error("the name of a tmux session is not empty")]
    Empty,
    #[error("the name of a tmux session has no control character: {name:?}")]
    Invalid { name: String },
}

impl TerminalName {
    pub fn new(name: impl Into<String>) -> Result<Self, TerminalNameError> {
        let name = name.into();
        if name.is_empty() {
            return Err(TerminalNameError::Empty);
        }
        if name.contains(char::is_control) {
            return Err(TerminalNameError::Invalid { name });
        }
        Ok(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for TerminalName {
    type Error = TerminalNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(name)
    }
}

impl From<TerminalName> for String {
    fn from(name: TerminalName) -> Self {
        name.0
    }
}

/// What tmux calls a client, its `#{client_name}`: `/dev/ttys004`, or `client-4242` for one without a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ClientName(String);

/// What can be wrong with a [`ClientName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientNameError {
    #[error("the name of a tmux client is not empty")]
    Empty,
    #[error("the name of a tmux client has no `:`, no space and no control character: {name:?}")]
    Invalid { name: String },
}

impl ClientName {
    pub fn new(name: impl Into<String>) -> Result<Self, ClientNameError> {
        let name = name.into();
        if name.is_empty() {
            return Err(ClientNameError::Empty);
        }
        if name.contains(':') || name.contains(|it: char| it.is_whitespace() || it.is_control()) {
            return Err(ClientNameError::Invalid { name });
        }
        Ok(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ClientName {
    type Error = ClientNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(name)
    }
}

impl From<ClientName> for String {
    fn from(name: ClientName) -> Self {
        name.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tmux_session_is_called_anything_that_tmux_can_call_one() {
        for name in [
            "notes",
            "komrade/fix-inbox/claude",
            "My notes",
            "été",
            "-x",
            "v0.13",
            "n:1",
            "$0",
        ] {
            assert_eq!(TerminalName::new(name).unwrap().as_str(), name);
        }
        assert_eq!(TerminalName::new(""), Err(TerminalNameError::Empty));
        for name in ["notes\nkill-server", "a\tb", "\u{1b}[2J"] {
            let refused = TerminalNameError::Invalid {
                name: name.to_owned(),
            };
            assert_eq!(TerminalName::new(name), Err(refused));
        }
    }

    #[test]
    fn a_tmux_client_is_called_after_its_terminal_or_its_process() {
        for name in ["/dev/ttys004", "/dev/pts/3", "client-4242"] {
            assert_eq!(ClientName::new(name).unwrap().as_str(), name);
        }
        assert_eq!(ClientName::new(""), Err(ClientNameError::Empty));
        for name in ["/dev/ttys004:", "/dev/ttys004 -k", "/dev/ttys004\n"] {
            let refused = ClientNameError::Invalid {
                name: name.to_owned(),
            };
            assert_eq!(ClientName::new(name), Err(refused));
        }
    }
}
