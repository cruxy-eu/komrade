use std::fmt;

use serde::{Deserialize, Serialize};

/// A machine the daemon knows, as shown in listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineSummary {
    pub name: String,
    /// The machine's public key.
    pub id: String,
    /// Whether it answered when the list was made. Only a machine the
    /// daemon added is asked.
    pub reachable: bool,
    /// The daemon added it: it lets the daemon in.
    #[serde(default)]
    pub outbound: bool,
    /// It added the daemon: it may connect to the daemon.
    #[serde(default)]
    pub inbound: bool,
}

/// A ticket another machine can pair with, once and for a while.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairResponse {
    pub ticket: String,
    /// How many seconds from now the ticket still pairs.
    pub expires_in_secs: u64,
}

/// Without the ticket, which is a secret, so that no log holds it.
impl fmt::Debug for PairResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairResponse")
            .field("expires_in_secs", &self.expires_in_secs)
            .finish_non_exhaustive()
    }
}

/// Pair with the machine that handed out `ticket` and call it `name`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddMachineRequest {
    pub name: String,
    pub ticket: String,
}

/// Without the ticket, which is a secret, so that no log holds it.
impl fmt::Debug for AddMachineRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AddMachineRequest")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_summary_roundtrip() {
        let summary = MachineSummary {
            name: "devbox".to_string(),
            id: "ab12".to_string(),
            reachable: true,
            outbound: true,
            inbound: false,
        };
        let json = serde_json::to_string(&summary).unwrap();
        assert_eq!(
            json,
            r#"{"name":"devbox","id":"ab12","reachable":true,"outbound":true,"inbound":false}"#
        );
        assert_eq!(
            serde_json::from_str::<MachineSummary>(&json).unwrap(),
            summary
        );
    }

    #[test]
    fn add_machine_request_roundtrip() {
        let request = AddMachineRequest {
            name: "devbox".to_string(),
            ticket: "komradeabc".to_string(),
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"name":"devbox","ticket":"komradeabc"}"#);
        assert_eq!(
            serde_json::from_str::<AddMachineRequest>(&json).unwrap(),
            request
        );
    }

    #[test]
    fn pair_response_roundtrip() {
        let response = PairResponse {
            ticket: "komradeabc".to_string(),
            expires_in_secs: 600,
        };
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(json, r#"{"ticket":"komradeabc","expires_in_secs":600}"#);
        assert_eq!(
            serde_json::from_str::<PairResponse>(&json).unwrap(),
            response
        );
    }

    #[test]
    fn neither_a_request_nor_an_answer_that_is_logged_has_the_text_of_a_ticket() {
        let ticket = "komradeabc".to_string();
        let request = AddMachineRequest {
            name: "devbox".to_string(),
            ticket: ticket.clone(),
        };
        let response = PairResponse {
            ticket,
            expires_in_secs: 600,
        };

        for logged in [format!("{request:?}"), format!("{response:?}")] {
            assert!(!logged.contains("komradeabc"), "{logged}");
        }
    }
}
