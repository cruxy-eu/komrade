//! What the database keeps of a session, as a document of its own, and how it is read back.
//!
//! The record of a session is kept whole, as one JSON document under its ID, so saving it is one statement.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use komrade_agents::{AgentCli, ConversationId};
use komrade_kernel::{Address, SessionName};
use komrade_session::{Conversation, Owner, Place, Session, SessionId, TerminalName};
use serde::{Deserialize, Serialize};

/// What is kept under an ID is no session that this build reads, or a session could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptSessionError {
    #[error("it is no record of a session: {reason}")]
    NotASession { reason: String },
    #[error("the session `{id}` cannot be written: {reason}")]
    NotWritten { id: SessionId, reason: String },
}

/// Everything of a session but the ID that names it. What it has not is null.
#[derive(Serialize, Deserialize)]
struct KeptSession {
    path: PathBuf,
    /// The branch of the worktree that was made for it, and empty when it was handed its directory.
    branch: String,
    prompt: String,
    created_at: DateTime<Utc>,
    source_path: Option<PathBuf>,
    source_branch: Option<String>,
    terminal: Option<String>,
    /// Where it lives, as an address: `komrade/fix-inbox`, or `yuri`. A free session has none.
    place: Option<Address>,
    name: Option<SessionName>,
    owner: Option<String>,
    /// The last conversation of its agent. A document from before there was one does not name it.
    conversation: Option<KeptConversation>,
    /// When the first agent ran in it. A document from before version 18 names neither of these two.
    first_agent_at: Option<DateTime<Utc>>,
    /// When I named it the main session of its workspace.
    main_since: Option<DateTime<Utc>>,
}

/// Which conversation it was, and nothing that was said in it.
#[derive(Serialize, Deserialize)]
struct KeptConversation {
    cli: KeptCli,
    id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptCli {
    Claude,
    /// One that a newer build started.
    #[serde(other)]
    Unknown,
}

impl From<&Conversation> for KeptConversation {
    fn from(conversation: &Conversation) -> Self {
        Self {
            cli: match conversation.cli {
                AgentCli::Claude => KeptCli::Claude,
            },
            id: conversation.id.as_str().to_owned(),
        }
    }
}

impl KeptConversation {
    /// `None` when this build cannot go on with it: the session is worth more than its conversation.
    fn read(self) -> Option<Conversation> {
        Some(Conversation {
            cli: match self.cli {
                KeptCli::Claude => AgentCli::Claude,
                KeptCli::Unknown => return None,
            },
            id: ConversationId::new(&self.id).ok()?,
        })
    }
}

/// The document of `session`.
pub(crate) fn write(session: &Session) -> Result<String, KeptSessionError> {
    let document = KeptSession {
        path: session.path.clone(),
        branch: session.branch.clone(),
        prompt: session.prompt.clone(),
        created_at: session.created_at,
        source_path: session.source_path.clone(),
        source_branch: session.source_branch.clone(),
        terminal: session
            .terminal
            .as_ref()
            .map(|terminal| terminal.as_str().to_owned()),
        place: address_of(&session.place),
        name: session.name.clone(),
        owner: session.owner.clone().map(String::from),
        conversation: session.conversation.as_ref().map(KeptConversation::from),
        first_agent_at: session.first_agent_at,
        main_since: session.main_since,
    };
    serde_json::to_string(&document).map_err(|error| KeptSessionError::NotWritten {
        id: session.id.clone(),
        reason: error.to_string(),
    })
}

/// The session `id` that `document` is.
pub(crate) fn read(id: &str, document: &str) -> Result<Session, KeptSessionError> {
    let not_a_session = |reason: String| KeptSessionError::NotASession { reason };
    let document: KeptSession =
        serde_json::from_str(document).map_err(|error| not_a_session(error.to_string()))?;
    let place = match document.place {
        None => Place::Free,
        Some(Address::Workspace { workspace }) => Place::Workspace { workspace },
        Some(Address::Name { name }) => Place::Home { komrade: name },
        Some(address @ Address::Session { .. }) => {
            return Err(not_a_session(format!("`{address}` is no place")));
        }
    };
    Ok(Session {
        id: id.into(),
        path: document.path,
        branch: document.branch,
        prompt: document.prompt,
        created_at: document.created_at,
        source_path: document.source_path,
        source_branch: document.source_branch,
        terminal: document.terminal.map(TerminalName::new),
        place,
        name: document.name,
        owner: document.owner.map(Owner::from),
        conversation: document.conversation.and_then(KeptConversation::read),
        first_agent_at: document.first_agent_at,
        main_since: document.main_since,
    })
}

fn address_of(place: &Place) -> Option<Address> {
    match place {
        Place::Workspace { workspace } => Some(Address::Workspace {
            workspace: workspace.clone(),
        }),
        Place::Home { komrade } => Some(Address::Name {
            name: komrade.clone(),
        }),
        Place::Free => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn session(place: Place) -> Session {
        Session {
            source_path: Some("/widgets/main".into()),
            source_branch: Some("main".to_owned()),
            terminal: Some(TerminalName::new("login-2")),
            place,
            name: Some("claude".parse().expect("a name")),
            owner: Some("issue/42".into()),
            conversation: Some(Conversation {
                cli: AgentCli::Claude,
                id: ConversationId::new("7c41e0b2").expect("an ID"),
            }),
            ..handed()
        }
    }

    /// A session that was handed its directory, with nothing that it can do without.
    fn handed() -> Session {
        Session::builder()
            .id("a1b2c3d4")
            .path("/widgets/login")
            .branch("")
            .created_at(DateTime::UNIX_EPOCH)
            .build()
    }

    fn written(session: &Session) -> Value {
        let document = write(session).expect("the session is written");
        serde_json::from_str(&document).expect("a document is JSON")
    }

    #[test]
    fn a_session_is_one_document_and_is_read_back_whole() {
        let in_workspace = session(Place::Workspace {
            workspace: "acme/login".parse().expect("an address"),
        });
        let at_home = session(Place::Home {
            komrade: "yuri".parse().expect("a name"),
        });

        assert_eq!(
            written(&in_workspace),
            json!({
                "path": "/widgets/login",
                "branch": "",
                "prompt": "",
                "created_at": "1970-01-01T00:00:00Z",
                "source_path": "/widgets/main",
                "source_branch": "main",
                "terminal": "login-2",
                "place": "acme/login",
                "name": "claude",
                "owner": "issue/42",
                "conversation": { "cli": "claude", "id": "7c41e0b2" },
                "first_agent_at": null,
                "main_since": null,
            })
        );
        assert_eq!(written(&at_home)["place"], json!("yuri"));
        assert_eq!(written(&handed())["place"], Value::Null);
        for session in [in_workspace, at_home, handed()] {
            let document = written(&session).to_string();
            assert_eq!(read("a1b2c3d4", &document), Ok(session));
        }
    }

    #[test]
    fn a_document_of_a_newer_build_is_read_without_what_this_one_does_not_know() {
        let mut document = written(&handed());
        document["conversation"] = json!({ "cli": "another", "id": "7c41e0b2" });
        document["something_newer"] = json!({ "id": "7c41e0b2" });
        let session = Session {
            conversation: None,
            ..handed()
        };

        assert_eq!(read("a1b2c3d4", &document.to_string()), Ok(session));
    }

    #[test]
    fn when_a_session_had_its_first_agent_and_when_i_named_it_are_kept() {
        let moment = |seconds| DateTime::from_timestamp(seconds, 5_000);
        let session = Session {
            first_agent_at: moment(60),
            main_since: moment(90),
            ..handed()
        };

        let mut document = written(&session);
        assert_eq!(document["first_agent_at"], "1970-01-01T00:01:00.000005Z");
        assert_eq!(document["main_since"], "1970-01-01T00:01:30.000005Z");
        assert_eq!(read("a1b2c3d4", &document.to_string()), Ok(session));

        let before = document.as_object_mut().expect("an object");
        before.remove("first_agent_at");
        before.remove("main_since");
        assert_eq!(read("a1b2c3d4", &document.to_string()), Ok(handed()));
    }

    #[test]
    fn a_document_from_before_there_were_conversations_is_read() {
        let mut document = written(&handed());
        document
            .as_object_mut()
            .expect("an object")
            .remove("conversation");

        assert_eq!(read("a1b2c3d4", &document.to_string()), Ok(handed()));
    }

    #[test]
    fn a_document_with_no_place_that_a_session_can_have_is_not_read() {
        for place in ["claude@acme/login", "No Place"] {
            let mut document = written(&handed());
            document["place"] = json!(place);

            assert!(read("a1b2c3d4", &document.to_string()).is_err(), "{place}");
        }
        assert!(read("a1b2c3d4", "[]").is_err());
    }
}
