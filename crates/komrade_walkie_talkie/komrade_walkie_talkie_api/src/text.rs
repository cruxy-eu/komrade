use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use komrade_kernel::{MessageId, SafehouseId};
use serde::{Deserialize, Serialize};

/// What somebody wrote: a subject, a body or an answer to choose from. With `serde` it is that text.
///
/// It is nobody's business but that of who wrote it and who reads it, so its `Debug` says only how long it is.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MailText(String);

impl MailText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for MailText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MailText({} bytes)", self.0.len())
    }
}

/// What names a safehouse: `sh-7f3a9c-813`, a message in it, `msg-7f3a9c-815`, or the number of a message of the daemon
/// that is asked, `815`. With `serde` it is that text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum MailReference {
    Safehouse(SafehouseId),
    Message(MessageId),
    Number(NonZeroU64),
}

/// Why a text names no safehouse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{text}` names no safehouse: one is named as `sh-7f3a9c-813`, by a message in it, as `msg-7f3a9c-815`, or by the \
     number of that message, as `815`"
)]
pub struct MailReferenceError {
    pub text: String,
}

impl FromStr for MailReference {
    type Err = MailReferenceError;

    fn from_str(text: &str) -> Result<Self, MailReferenceError> {
        let safehouse = || text.parse().ok().map(Self::Safehouse);
        let message = || text.parse().ok().map(Self::Message);
        let number = || text.parse().ok().map(Self::Number);
        safehouse()
            .or_else(message)
            .or_else(number)
            .ok_or_else(|| MailReferenceError {
                text: text.to_owned(),
            })
    }
}

impl TryFrom<String> for MailReference {
    type Error = MailReferenceError;

    fn try_from(text: String) -> Result<Self, MailReferenceError> {
        text.parse()
    }
}

impl From<MailReference> for String {
    fn from(reference: MailReference) -> Self {
        reference.to_string()
    }
}

impl fmt::Display for MailReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Safehouse(id) => id.fmt(f),
            Self::Message(id) => id.fmt(f),
            Self::Number(number) => number.fmt(f),
        }
    }
}

/// What names a message: `msg-7f3a9c-815`, or its number at the daemon that is asked, `815`. With `serde` it is that text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum MessageReference {
    Id(MessageId),
    Number(NonZeroU64),
}

/// Why a text names no message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{text}` names no message: one is named as `msg-7f3a9c-815`, or by its number, as `815`")]
pub struct MessageReferenceError {
    pub text: String,
}

impl FromStr for MessageReference {
    type Err = MessageReferenceError;

    fn from_str(text: &str) -> Result<Self, MessageReferenceError> {
        let id = text.parse().ok().map(Self::Id);
        let number = || text.parse().ok().map(Self::Number);
        id.or_else(number).ok_or_else(|| MessageReferenceError {
            text: text.to_owned(),
        })
    }
}

impl TryFrom<String> for MessageReference {
    type Error = MessageReferenceError;

    fn try_from(text: String) -> Result<Self, MessageReferenceError> {
        text.parse()
    }
}

impl From<MessageReference> for String {
    fn from(reference: MessageReference) -> Self {
        reference.to_string()
    }
}

impl fmt::Display for MessageReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => id.fmt(f),
            Self::Number(number) => number.fmt(f),
        }
    }
}
