//! Pairing: one question, one answer, each as one postcard message.

use crate::ProtocolError;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a machine asks of the one whose ticket it holds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    pub secret: [u8; 32],
    /// What the asking machine calls itself.
    pub name: String,
    /// The relay the asking machine listens on.
    pub relay_url: Option<String>,
}

/// Without the secret, so that no log holds it.
impl std::fmt::Debug for PairRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairRequest")
            .field("name", &self.name)
            .field("relay_url", &self.relay_url)
            .finish_non_exhaustive()
    }
}

impl PairRequest {
    /// The name machines agree on before they pair. It changes with the
    /// messages, so machines that speak different ones never mix.
    pub const ALPN: &[u8] = b"komrade/pair/1";

    /// No question or answer of pairing is anywhere near this long.
    pub const MESSAGE_LIMIT: usize = 16 * 1024;

    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a pairing request is always encodable")
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        postcard::from_bytes(bytes).map_err(|_| ProtocolError)
    }
}

/// Why a machine did not pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
pub enum PairRefused {
    #[error("it is not waiting to be paired; run `komrade machine pair` on it")]
    NotPairing,
    #[error("the ticket has expired; run `komrade machine pair` on it again")]
    Expired,
    #[error("the ticket is not the one it handed out last")]
    WrongSecret,
    #[error("it could not remember this machine")]
    NotKept,
}

/// What the asked machine answers: paired, or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairAnswer(pub Result<(), PairRefused>);

impl PairAnswer {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a pairing answer is always encodable")
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        postcard::from_bytes(bytes).map_err(|_| ProtocolError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_reads_back_what_was_written() {
        let request = PairRequest {
            secret: [9; 32],
            name: "laptop".to_string(),
            relay_url: Some("https://relay.example/".to_string()),
        };

        assert_eq!(PairRequest::decode(&request.encode()).unwrap(), request);
    }

    #[test]
    fn a_request_that_is_logged_leaves_its_secret_out() {
        let request = PairRequest {
            secret: [9; 32],
            name: "laptop".to_string(),
            relay_url: None,
        };

        assert_eq!(
            format!("{request:?}"),
            r#"PairRequest { name: "laptop", relay_url: None, .. }"#
        );
    }

    #[test]
    fn an_answer_reads_back_what_was_written() {
        for answer in [PairAnswer(Ok(())), PairAnswer(Err(PairRefused::Expired))] {
            assert_eq!(PairAnswer::decode(&answer.encode()).unwrap(), answer);
        }
    }

    #[test]
    fn other_bytes_are_not_a_request() {
        assert!(PairRequest::decode(&[1, 2, 3]).is_err());
    }
}
