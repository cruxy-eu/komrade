//! What the database keeps of a diff that a review names, as a document of its own, and how it is read back.
//!
//! The state that names the diff stands in a column next to the document, and nowhere in it. No reason here says what the
//! code says.

use komrade_review::{DiffState, KeptDiff};
use serde::{Deserialize, Serialize};

use crate::document::place_of;

/// What is kept is not the diff it is kept as, or it could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptDiffDocumentError {
    #[error("it is no diff that this build reads: {reason}")]
    NotADiff { reason: String },
    #[error("it cannot be written: {reason}")]
    NotWritten { reason: String },
}

#[derive(Serialize, Deserialize)]
struct Document {
    patches: Vec<String>,
}

/// The same document, over patches that somebody else has: they can be megabytes.
#[derive(Serialize)]
struct Written<'a> {
    patches: &'a [String],
}

pub(crate) fn write(diff: &KeptDiff) -> Result<String, KeptDiffDocumentError> {
    let document = Written {
        patches: diff.patches(),
    };
    serde_json::to_string(&document).map_err(|error| KeptDiffDocumentError::NotWritten {
        reason: place_of(&error),
    })
}

pub(crate) fn read(state: &DiffState, document: &str) -> Result<KeptDiff, KeptDiffDocumentError> {
    let Document { patches } =
        serde_json::from_str(document).map_err(|error| KeptDiffDocumentError::NotADiff {
            reason: place_of(&error),
        })?;
    KeptDiff::from_parts(state.clone(), patches).map_err(|error| KeptDiffDocumentError::NotADiff {
        reason: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_reads_back_as_the_diff_it_was_written_from() {
        let diff = KeptDiff::new(vec!["+\"one\"\n".to_owned(), "-two\n".to_owned()]);
        let document = r#"{"patches":["+\"one\"\n","-two\n"]}"#;
        assert_eq!(write(&diff).as_deref(), Ok(document));
        assert_eq!(read(diff.state(), document), Ok(diff));
    }

    #[test]
    fn what_is_no_diff_or_another_one_says_so_without_the_code() {
        let state = KeptDiff::new(vec!["+secret\n".to_owned()]).state().clone();
        for document in [
            r#"{"patches":["+Secret\n"]}"#,
            r#"{"patches":"secret"}"#,
            "secret",
        ] {
            let error = read(&state, document).expect_err(document).to_string();
            assert!(!error.to_lowercase().contains("secret"), "{error}");
        }
    }
}
