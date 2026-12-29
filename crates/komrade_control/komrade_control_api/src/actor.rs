//! Who asks, and what proves it.

use std::fmt;

use komrade_kernel::{AskedBy, SessionAddress, SessionId};
use serde::{Deserialize, Serialize};

/// Who asks something of a feature. The control server says it, from the proof that came with the request, and never the
/// request itself.
///
/// With `serde`, it is a map with an `actor` key that names the variant:
/// `{ "actor": "session", "id": "a1b2c3d4", "address": "claude@komrade/fix-inbox" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "actor", rename_all = "kebab-case")]
pub enum Actor {
    /// The user of this machine: whoever can open the socket, and shows no token.
    Me,
    /// A session of this machine, by its token.
    Session {
        id: SessionId,
        /// Its address as it is now. A free session has none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<SessionAddress>,
    },
}

impl From<Actor> for AskedBy {
    fn from(actor: Actor) -> Self {
        match actor {
            Actor::Me => Self::Me,
            Actor::Session { id, address } => Self::Session {
                id,
                address: address.map(Box::new),
            },
        }
    }
}

/// What proves that a request comes from a session. Whoever has it is that session, so its `Debug` does not say it.
///
/// It travels in the header `Authorization`, after `Bearer`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Token(String);

/// Why a text is no [`Token`]. It does not repeat the text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("a token is not empty")]
    Empty,
    #[error("a token has only visible characters of ASCII")]
    Malformed,
}

impl Token {
    /// # Errors
    ///
    /// [`TokenError`] when `text` could not travel in a header.
    pub fn new(text: impl Into<String>) -> Result<Self, TokenError> {
        let text = text.into();
        if text.is_empty() {
            return Err(TokenError::Empty);
        }
        if !text.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(TokenError::Malformed);
        }
        Ok(Self(text))
    }

    /// The token itself, to be handed on and never to be shown.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

impl TryFrom<String> for Token {
    type Error = TokenError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl From<Token> for String {
    fn from(token: Token) -> Self {
        token.0
    }
}
