use crate::session::Session;
use crate::status::types::{CheckResult, CheckStatus, StatusValue};
use std::collections::HashMap;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum StatusCheckError {
    #[error("Check failed: {0}")]
    Failed(String),
}

/// A status check that can be run against a session.
pub trait StatusCheck {
    /// Unique identifier for this check.
    fn id(&self) -> &str;

    /// Human-readable name.
    fn name(&self) -> &str;

    /// Run the check against a session.
    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError>;
}

/// Registry of status checks.
pub struct CheckRegistry<'a> {
    checks: Vec<Box<dyn StatusCheck + 'a>>,
}

impl<'a> Default for CheckRegistry<'a> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> CheckRegistry<'a> {
    pub fn new() -> Self {
        Self { checks: Vec::new() }
    }

    pub fn register(&mut self, check: impl StatusCheck + 'a) {
        self.checks.push(Box::new(check));
    }

    /// Run all registered checks against a session.
    ///
    /// Checks that fail are included as error results rather than propagated.
    pub fn run_all(&self, session: &Session) -> Vec<CheckResult> {
        self.checks
            .iter()
            .map(|check| {
                check.check(session).unwrap_or_else(|e| CheckResult {
                    check_id: check.id().to_string(),
                    status: CheckStatus::Error,
                    data: {
                        let mut data = HashMap::new();
                        data.insert("error".to_string(), StatusValue::Text(e.to_string()));
                        data
                    },
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use std::collections::HashMap;

    struct FakeCheck {
        id: &'static str,
        name: &'static str,
    }

    impl StatusCheck for FakeCheck {
        fn id(&self) -> &str {
            self.id
        }

        fn name(&self) -> &str {
            self.name
        }

        fn check(&self, _session: &Session) -> Result<CheckResult, StatusCheckError> {
            Ok(CheckResult {
                check_id: self.id.to_string(),
                status: CheckStatus::Ok,
                data: HashMap::new(),
            })
        }
    }

    #[test]
    fn empty_registry_returns_no_results() {
        let registry = CheckRegistry::new();
        let session = Session::builder()
            .path("/tmp/test")
            .branch("main")
            .build();
        let results = registry.run_all(&session);
        assert!(results.is_empty());
    }

    #[test]
    fn registry_runs_all_registered_checks() {
        let mut registry = CheckRegistry::new();
        registry.register(FakeCheck {
            id: "check-a",
            name: "Check A",
        });
        registry.register(FakeCheck {
            id: "check-b",
            name: "Check B",
        });

        let session = Session::builder()
            .path("/tmp/test")
            .branch("main")
            .build();
        let results = registry.run_all(&session);

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].check_id, "check-a");
        assert_eq!(results[1].check_id, "check-b");
    }
}
