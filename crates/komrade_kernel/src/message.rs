//! What names a message of the Walkie Talkie, and the safehouse it is in.

use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What tells the mail of one daemon from that of another: six characters, drawn once, when it keeps its first message.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MailMark(String);

/// Why a text is no [`MailMark`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the mark of the mail of a daemon is six characters of `a-z` and `0-9`: `{mark}`")]
pub struct MailMarkError {
    pub mark: String,
}

impl MailMark {
    pub const LENGTH: usize = 6;

    /// What a mark is made of.
    pub const CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

    pub fn new(mark: &str) -> Result<Self, MailMarkError> {
        if mark.len() == Self::LENGTH && mark.chars().all(|c| Self::CHARACTERS.contains(c)) {
            Ok(Self(mark.to_owned()))
        } else {
            Err(MailMarkError { mark: mark.into() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MailMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `<mark>-<number>`, as it stands after the kind of an ID.
fn marked(text: &str) -> Option<(MailMark, NonZeroU64)> {
    let (mark, number) = text.split_once('-')?;
    Some((MailMark::new(mark).ok()?, plain_number(number)?))
}

/// The number at the end of an ID. One number has one text, so an ID is equal to itself however it was typed.
pub(crate) fn plain_number(text: &str) -> Option<NonZeroU64> {
    let is_plain = text.bytes().all(|b| b.is_ascii_digit()) && !text.starts_with('0');
    is_plain.then(|| text.parse().ok()).flatten()
}

macro_rules! mail_id {
    ($id:ident, $error:ident, $kind:literal) => {
        impl $id {
            pub fn new(mark: MailMark, number: NonZeroU64) -> Self {
                Self { mark, number }
            }

            pub fn mark(&self) -> &MailMark {
                &self.mark
            }

            pub fn number(&self) -> NonZeroU64 {
                self.number
            }
        }

        impl fmt::Display for $id {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($kind, "-{}-{}"), self.mark, self.number)
            }
        }

        impl FromStr for $id {
            type Err = $error;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                text.strip_prefix(concat!($kind, "-"))
                    .and_then(marked)
                    .map(|(mark, number)| Self::new(mark, number))
                    .ok_or_else(|| $error { text: text.into() })
            }
        }

        impl TryFrom<String> for $id {
            type Error = $error;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                text.parse()
            }
        }

        impl From<$id> for String {
            fn from(id: $id) -> Self {
                id.to_string()
            }
        }
    };
}

/// What names a message in the fleet: `msg-7f3a9c-813`. The number goes up with each message that its daemon keeps.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MessageId {
    mark: MailMark,
    number: NonZeroU64,
}

/// Why a text is no [`MessageId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a message is written as `msg-7f3a9c-813`: `{text}`")]
pub struct MessageIdError {
    pub text: String,
}

mail_id!(MessageId, MessageIdError, "msg");

/// What names a safehouse in the fleet: `sh-7f3a9c-813`, with the number of its first message.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SafehouseId {
    mark: MailMark,
    number: NonZeroU64,
}

/// Why a text is no [`SafehouseId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a safehouse is written as `sh-7f3a9c-813`: `{text}`")]
pub struct SafehouseIdError {
    pub text: String,
}

mail_id!(SafehouseId, SafehouseIdError, "sh");

impl SafehouseId {
    /// The safehouse that `message` opens.
    pub fn opened_by(message: &MessageId) -> Self {
        Self::new(message.mark.clone(), message.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_its_kind_the_mark_of_its_daemon_and_a_number() {
        let message: MessageId = "msg-7f3a9c-813".parse().unwrap();

        assert_eq!(message.mark().as_str(), "7f3a9c");
        assert_eq!(message.number().get(), 813);
        assert_eq!(message.to_string(), "msg-7f3a9c-813");
        assert_eq!(
            SafehouseId::opened_by(&message),
            "sh-7f3a9c-813".parse().unwrap()
        );
    }

    #[test]
    fn a_text_that_is_no_id_is_refused_and_one_kind_is_not_the_other() {
        for text in [
            "",
            "813",
            "sh-7f3a9c-813",
            "msg-7f3a9c",
            "msg-7f3a9c-",
            "msg-7f3a9c-0",
            "msg-7f3a9c-0813",
            "msg-7f3a9c-+813",
            "msg-7f3a9c-8 13",
            "msg-7F3A9C-813",
            "msg-7f3a9-813",
            "msg-7f3a9c-99999999999999999999",
        ] {
            assert!(text.parse::<MessageId>().is_err(), "`{text}`");
        }
        assert!("msg-7f3a9c-813".parse::<SafehouseId>().is_err());
    }

    #[test]
    fn an_id_is_its_text_in_json() {
        let message: MessageId = "msg-7f3a9c-813".parse().unwrap();

        let json = serde_json::to_string(&message).unwrap();

        assert_eq!(json, r#""msg-7f3a9c-813""#);
        assert_eq!(serde_json::from_str::<MessageId>(&json).unwrap(), message);
        assert!(serde_json::from_str::<SafehouseId>(&json).is_err());
    }
}
