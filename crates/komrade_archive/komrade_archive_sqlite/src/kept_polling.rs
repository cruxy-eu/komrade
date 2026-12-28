//! What the database keeps of what the daemon was told to poll, as a document of its own, and how it is read back.

use komrade_fleet::PollingChoice;
use serde::{Deserialize, Serialize};

/// What is kept is no choice that this build reads, or the choice could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the polling is not what this build keeps of it: {reason}")]
pub(crate) struct KeptPollingError {
    reason: String,
}

#[derive(Serialize, Deserialize)]
struct KeptPolling {
    stopped: bool,
    github: bool,
}

/// The document of `choice`.
pub(crate) fn write(choice: PollingChoice) -> Result<String, KeptPollingError> {
    let PollingChoice { stopped, github } = choice;
    serde_json::to_string(&KeptPolling { stopped, github }).map_err(failed)
}

/// The choice of which `document` is the document.
pub(crate) fn read(document: &str) -> Result<PollingChoice, KeptPollingError> {
    let KeptPolling { stopped, github } = serde_json::from_str(document).map_err(failed)?;
    Ok(PollingChoice { stopped, github })
}

fn failed(error: serde_json::Error) -> KeptPollingError {
    KeptPollingError {
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_as_this_document() {
        let choice = PollingChoice {
            stopped: true,
            github: false,
        };
        let document = r#"{"stopped":true,"github":false}"#;

        assert_eq!(write(choice).as_deref(), Ok(document));
        assert_eq!(read(document), Ok(choice));
    }

    #[test]
    fn a_document_that_lacks_a_part_is_no_choice() {
        for document in ["{}", r#"{"stopped":true}"#, "not a document"] {
            assert!(read(document).is_err(), "{document}");
        }
    }
}
