//! How a session is written in its file: the form of the registry of before, which an older komrade reads too.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use komrade_session::{Owner, Session, TerminalName};
use serde::{Deserialize, Serialize};

/// A session as its file has it. A key that it does not know, such as `pty_socket` of an older komrade, is let go.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    id: String,
    path: PathBuf,
    branch: String,
    prompt: String,
    created_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_branch: Option<String>,
    /// The name of its terminal, under the key the registry wrote it with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pty_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
}

/// Why a file holds no session.
#[derive(Debug, thiserror::Error)]
pub enum KeptError {
    #[error("the file is no session: {reason}")]
    NotASession { reason: String },
    #[error("the session cannot be written: {reason}")]
    NotWritten { reason: String },
}

/// The session that `text`, the content of a file, holds.
pub fn read(text: &str) -> Result<Session, KeptError> {
    let kept: Kept = toml::from_str(text).map_err(|error| KeptError::NotASession {
        reason: error.to_string(),
    })?;
    Ok(Session {
        id: kept.id.into(),
        path: kept.path,
        branch: kept.branch,
        prompt: kept.prompt,
        created_at: kept.created_at,
        source_path: kept.source_path,
        source_branch: kept.source_branch,
        terminal: kept.pty_name.map(TerminalName::new),
        owner: kept.owner.map(Owner::from),
    })
}

/// The content of the file of `session`.
pub fn write(session: &Session) -> Result<String, KeptError> {
    let kept = Kept {
        id: session.id.as_str().to_owned(),
        path: session.path.clone(),
        branch: session.branch.clone(),
        prompt: session.prompt.clone(),
        created_at: session.created_at,
        source_path: session.source_path.clone(),
        source_branch: session.source_branch.clone(),
        pty_name: session
            .terminal
            .as_ref()
            .map(|name| name.as_str().to_owned()),
        owner: session.owner.clone().map(String::from),
    };
    toml::to_string_pretty(&kept).map_err(|error| KeptError::NotWritten {
        reason: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::builder()
            .id("abc123")
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .created_at(
                DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
                    .unwrap()
                    .to_utc(),
            )
            .build()
    }

    #[test]
    fn a_session_is_written_as_the_registry_wrote_it() {
        let session = Session {
            terminal: Some(TerminalName::new("fix-bug-2")),
            ..session()
        };

        assert_eq!(
            write(&session).unwrap(),
            "id = \"abc123\"\n\
             path = \"/project/fix-bug\"\n\
             branch = \"fix/api-bug\"\n\
             prompt = \"fix the api bug\"\n\
             created_at = \"2026-01-01T00:00:00Z\"\n\
             pty_name = \"fix-bug-2\"\n"
        );
    }

    #[test]
    fn what_is_not_there_is_not_written() {
        let text = write(&session()).unwrap();

        for key in ["source_path", "source_branch", "pty_name", "owner"] {
            assert!(!text.contains(key), "{key} in {text}");
        }
    }

    #[test]
    fn a_session_is_read_back_whole() {
        let session = Session {
            source_path: Some(PathBuf::from("/project/main")),
            source_branch: Some("main".to_owned()),
            terminal: Some(TerminalName::new("fix-bug-2")),
            owner: Some("issue/42".into()),
            ..session()
        };

        assert_eq!(read(&write(&session).unwrap()).unwrap(), session);
    }

    #[test]
    fn a_file_without_a_terminal_name_names_it_after_its_directory() {
        let read = read(&write(&session()).unwrap()).unwrap();

        assert_eq!(read.terminal, None);
        assert_eq!(read.terminal(), TerminalName::new("fix-bug"));
    }

    #[test]
    fn a_file_that_is_no_session_says_so() {
        assert!(matches!(read("id = 3"), Err(KeptError::NotASession { .. })));
    }
}
