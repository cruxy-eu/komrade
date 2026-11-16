use serde::{Deserialize, Serialize};

/// A machine the daemon trusts, as shown in listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineSummary {
    pub name: String,
    /// The machine's public key.
    pub id: String,
    /// Whether it answered when the list was made.
    pub reachable: bool,
}

/// A ticket another machine can pair with, once and for a while.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairResponse {
    pub ticket: String,
    /// How many seconds from now the ticket still pairs.
    pub expires_in_secs: u64,
}

/// Pair with the machine that handed out `ticket` and call it `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddMachineRequest {
    pub name: String,
    pub ticket: String,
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
        };
        let json = serde_json::to_string(&summary).unwrap();
        assert_eq!(json, r#"{"name":"devbox","id":"ab12","reachable":true}"#);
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
}
