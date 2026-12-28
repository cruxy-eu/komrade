//! What an agent CLI calls a conversation.

use std::fmt;

/// What an agent CLI calls one of its conversations. The agent CLI chooses it, and komrade hands it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationId(String);

/// `id` names no conversation. It would be read as an option, a path or some words when it is handed to a program.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{id}` is no ID of a conversation")]
pub struct ConversationIdError {
    pub id: String,
}

impl ConversationId {
    /// How long one is at most. Those of Claude Code are UUIDs.
    const LONGEST: usize = 128;

    /// # Errors
    ///
    /// [`ConversationIdError`] when it is empty, longer than any is, begins with a dash, or holds anything but ASCII
    /// letters, digits, `-` and `_`.
    pub fn new(id: &str) -> Result<Self, ConversationIdError> {
        let is_plain = |it: char| it.is_ascii_alphanumeric() || it == '-' || it == '_';
        let is_one = !id.is_empty()
            && id.len() <= Self::LONGEST
            && !id.starts_with('-')
            && id.chars().all(is_plain);
        if is_one {
            Ok(Self(id.to_owned()))
        } else {
            Err(ConversationIdError { id: id.to_owned() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_one_plain_word() {
        let id = "7c41e0b2-91d4-4c55-8a0e-2f6b1c0d9e3a";
        assert_eq!(ConversationId::new(id).unwrap().as_str(), id);
        let long = "a".repeat(129);
        for id in ["", "-c", "a b", "/a.jsonl", "a\nb", &long] {
            assert!(ConversationId::new(id).is_err(), "{id:?}");
        }
    }
}
