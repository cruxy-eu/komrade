//! What a sender calls a request.

use std::fmt;
use std::str::FromStr;

/// What a sender calls one request, so that sending it again sends nothing twice.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(String);

/// Why a text is no [`RequestId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a request is 8 to 64 characters of `a-z`, `0-9` and `-`")]
pub struct RequestIdError;

impl RequestId {
    pub fn new(id: &str) -> Result<Self, RequestIdError> {
        let is_known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if (8..=64).contains(&id.len()) && id.bytes().all(is_known) {
            Ok(Self(id.to_owned()))
        } else {
            Err(RequestIdError)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for RequestId {
    type Err = RequestIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_id_is_short_and_plain() {
        assert_eq!(RequestId::new("r-8f2k1q9z").unwrap().as_str(), "r-8f2k1q9z");
        for id in [
            "r-8f2k1",
            "R-8F2K1Q9Z",
            "r 8f2k1q9z",
            "r-8f2k1q9é",
            &"r".repeat(65),
        ] {
            assert_eq!(RequestId::new(id), Err(RequestIdError), "`{id}`");
        }
    }
}
