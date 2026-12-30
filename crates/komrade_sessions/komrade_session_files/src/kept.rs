//! How a session is written in its file: the form of the registry of before, which an older komrade reads too.
//!
//! A session that was handed its directory is written without `branch`. An older komrade takes every session for one
//! whose worktree was made for it, and removes that directory with it, so it may not know this one: it requires the
//! key, and leaves a file without it out, as one that it cannot read.
//!
//! An older komrade lets go of the keys it does not know, `place` and `name`, when it writes a session again. The
//! sessions then work both out: the place from the directory, and the name from `pty_name`.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, SessionName};
use komrade_session::{Owner, Place, Session, TerminalName};
use serde::{Deserialize, Serialize};

/// A session as its file has it. A key that it does not know, such as `pty_socket` of an older komrade, is let go.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    id: String,
    path: PathBuf,
    /// Not there for a session that was handed its directory: see the module.
    #[serde(default, skip_serializing_if = "String::is_empty")]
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
    /// Where it lives, as an address: `komrade/fix-inbox`, or `yuri`. A free session has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<String>,
    /// Its name in its place, when it was given one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
}

/// The place that `text` names. One that cannot be read is let go, and the session with it is not: its directory says
/// where it lives.
fn place_at(text: &str) -> Place {
    match text.parse() {
        Ok(Address::Workspace { workspace }) => Place::Workspace { workspace },
        Ok(Address::Name { name }) => Place::Home { komrade: name },
        Ok(Address::Session { .. }) | Err(_) => Place::Free,
    }
}

/// `place` as an address, or `None` for a free session, which has none.
fn address_of(place: &Place) -> Option<String> {
    let address = match place {
        Place::Workspace { workspace } => Address::Workspace {
            workspace: workspace.clone(),
        },
        Place::Home { komrade } => Address::Name {
            name: komrade.clone(),
        },
        Place::Free => return None,
    };
    Some(address.to_string())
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
        place: kept.place.as_deref().map(place_at).unwrap_or_default(),
        name: kept.name.and_then(|name| SessionName::new(&name).ok()),
        owner: kept.owner.map(Owner::from),
        conversation: None,
        first_agent_at: None,
        main_since: None,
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
        place: address_of(&session.place),
        name: session.name.as_ref().map(|name| name.as_str().to_owned()),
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

        for key in [
            "source_path",
            "source_branch",
            "pty_name",
            "place",
            "\nname",
            "owner",
        ] {
            assert!(!text.contains(key), "{key} in {text}");
        }
    }

    /// What an older komrade requires of a file, as it declared it.
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only whether it can be read counts")]
    struct KeptBefore {
        id: String,
        path: PathBuf,
        branch: String,
        prompt: String,
        created_at: DateTime<Utc>,
    }

    #[test]
    fn a_session_that_was_handed_its_directory_is_none_for_an_older_komrade() {
        let handed = Session {
            branch: String::new(),
            prompt: String::new(),
            terminal: Some(TerminalName::new("notes")),
            ..session()
        };

        let written = write(&handed).unwrap();

        assert_eq!(
            written,
            "id = \"abc123\"\n\
             path = \"/project/fix-bug\"\n\
             prompt = \"\"\n\
             created_at = \"2026-01-01T00:00:00Z\"\n\
             pty_name = \"notes\"\n"
        );
        let before = toml::from_str::<KeptBefore>(&written).unwrap_err();
        assert!(before.to_string().contains("missing field `branch`"));
        assert_eq!(read(&written).unwrap(), handed);
        toml::from_str::<KeptBefore>(&write(&session()).unwrap()).unwrap();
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
    fn a_place_is_written_as_an_address_and_a_name_as_it_is() {
        let workspace = Session {
            place: place_at("kp/0.19/main"),
            name: Some(SessionName::new("claude").unwrap()),
            ..session()
        };
        let home = Session {
            place: place_at("yuri"),
            ..session()
        };

        let written = write(&workspace).unwrap();

        assert!(written.contains("place = \"kp/0.19/main\"\nname = \"claude\"\n"));
        assert_eq!(read(&written).unwrap(), workspace);
        assert!(matches!(&home.place, Place::Home { komrade } if komrade.as_str() == "yuri"));
        assert_eq!(read(&write(&home).unwrap()).unwrap(), home);
    }

    #[test]
    fn a_place_or_a_name_that_cannot_be_read_is_let_go_and_the_session_is_not() {
        let written = write(&session()).unwrap() + "place = \"No Place\"\nname = \"No Name\"\n";

        assert_eq!(read(&written).unwrap(), session());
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
