//! What the session commands share: which session a query means, and how it is named.

use std::path::Path;

use komrade_machine::prelude::*;
use komrade_sessions_client::{Place, Session};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::workspace_list;

/// How many sessions a refusal lists.
const LISTED: usize = 5;

/// The first characters of the ID of `session`, which name it in a query.
pub fn short_id(session: &Session) -> &str {
    let id = session.id.as_str();
    id.get(..8).unwrap_or(id)
}

/// The name of the directory of `session`.
pub fn dir_name(session: &Session) -> &str {
    let name = session.directory.file_name();
    name.and_then(|name| name.to_str()).unwrap_or("-")
}

/// What names `session` best: its address, `claude@komrade/fix-inbox`, or the name of a free one.
pub fn address(session: &Session) -> String {
    match &session.place {
        Place::Workspace { workspace } => format!("{}@{workspace}", session.name),
        Place::Home { komrade } => format!("{}@{komrade}", session.name),
        Place::Free => session.name.clone(),
    }
}

/// A session that a command names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    /// By its address, its ID, or the name of a free one.
    Exactly(Session),
    /// By its directory, its branch or its prompt, which only it has.
    Loosely(Session),
}

impl Named {
    /// The session, however it was named.
    pub fn session(self) -> Session {
        match self {
            Self::Exactly(session) | Self::Loosely(session) => session,
        }
    }
}

/// The session of `daemon` that `query` means. In `terminal@.`, the `.` is the workspace of the directory I am in.
pub async fn named(daemon: &ControlPlane, query: &str) -> Result<Named, CmdError> {
    let sessions = daemon.session_list().await?.sessions;
    let query = match query.split_once('@') {
        Some((name, ".")) => {
            let here = std::env::current_dir()
                .and_then(|here| here.canonicalize())
                .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
            in_workspace_around(daemon, name, &here).await?
        }
        _ => query.to_owned(),
    };
    let session = find(&sessions, &query)?.clone();
    Ok(if is_exact(&session, &query) {
        Named::Exactly(session)
    } else {
        Named::Loosely(session)
    })
}

/// The address of the session `name` in the workspace that `here` is in.
async fn in_workspace_around(
    daemon: &ControlPlane,
    name: &str,
    here: &Path,
) -> Result<String, CmdError> {
    let (workspace_list::Named::Exactly(workspace) | workspace_list::Named::Loosely(workspace)) =
        workspace_list::named(&daemon.tree().await?, ".", here)?;
    Ok(format!("{name}@{workspace}"))
}

/// Whether `query` is the address, the short address, or part of the ID of `session`, or the name of a free one.
fn is_exact(session: &Session, query: &str) -> bool {
    query == address(session)
        || is_short_address(session, query)
        || session.id.as_str().starts_with(query)
}

/// Whether `query` is the address of `session` without the project and the folders: `claude@fix-inbox`.
fn is_short_address(session: &Session, query: &str) -> bool {
    matches!(&session.place, Place::Workspace { workspace }
        if query == format!("{}@{}", session.name, workspace.name))
}

/// The one of `sessions` that `query` means: its address, `claude@komrade/fix-inbox`, or `claude@fix-inbox` when one
/// project alone has that workspace, or as [`SessionMatch`] says, or the name of a free one.
pub fn find<'a>(sessions: &'a [Session], query: &str) -> Result<&'a Session, CmdError> {
    if query.contains('@') {
        if let Some(session) = sessions.iter().find(|session| query == address(session)) {
            return Ok(session);
        }
        let short: Vec<&Session> = sessions
            .iter()
            .filter(|session| is_short_address(session, query))
            .collect();
        match short[..] {
            [] => {}
            [session] => return Ok(session),
            _ => {
                let addresses = short.iter().map(|it| format!("\n  {}", address(it)));
                bail!(CmdError::failed(format!(
                    "Several workspaces have `{query}`. Name one of:{}",
                    addresses.collect::<String>()
                )))
            }
        }
    }
    let records: Vec<komrade_session::Session> = sessions.iter().map(record).collect();
    let matches: Vec<&Session> = records
        .find_matches(query)
        .into_iter()
        .filter_map(|record| sessions.iter().find(|session| session.id == record.id))
        .collect();
    match matches[..] {
        [] => sessions
            .iter()
            .find(|session| session.place == Place::Free && session.name == query)
            .ok_or_raise(|| CmdError::failed(format!("No session found matching '{query}'"))),
        [session] => Ok(session),
        _ if matches.len() > LISTED => bail!(CmdError::failed(format!(
            "Too many sessions match '{query}'. Be more specific."
        ))),
        _ => {
            let lines = matches.into_iter().map(|session| {
                let branch = session.branch.as_deref().unwrap_or("-");
                format!("  {} {} ({branch})\n", short_id(session), dir_name(session))
            });
            bail!(CmdError::failed(format!(
                "Multiple sessions match '{query}'. Be more specific:\n{}",
                lines.collect::<String>()
            )))
        }
    }
}

/// `session` with what a query is matched against.
fn record(session: &Session) -> komrade_session::Session {
    komrade_session::Session::builder()
        .id(session.id.as_str())
        .path(&session.directory)
        .branch(session.branch.as_deref().unwrap_or_default())
        .prompt(session.prompt.as_deref().unwrap_or_default())
        .created_at(session.started_at)
        .build()
}

#[cfg(test)]
mod tests {
    use komrade_sessions_client::TerminalState;

    use super::*;

    fn session(id: &str, directory: &str, prompt: &str, workspace: &str) -> Session {
        Session {
            id: id.into(),
            place: Place::Workspace {
                workspace: workspace.parse().unwrap(),
            },
            name: "claude".into(),
            terminal: format!("{workspace}/claude"),
            state: TerminalState::Live,
            directory: directory.into(),
            branch: None,
            prompt: (!prompt.is_empty()).then(|| prompt.into()),
            started_at: "2026-12-23T09:15:00Z".parse().unwrap(),
        }
    }

    #[test]
    fn a_session_is_found_without_its_project_when_one_alone_has_that_workspace() {
        let mut free = session("c1b2c3d4e5", "/home/me/diary", "", "kp/none");
        free.place = Place::Free;
        free.name = "notes".into();
        let sessions = [
            session("a1b2c3d4e5", "/git/kp/authz", "", "kp/authz"),
            session("b1b2c3d4e5", "/git/kp/0.19/main", "", "kp/0.19/main"),
            session("d1b2c3d4e5", "/git/web/main", "", "web/main"),
            free,
        ];
        let found = |query: &str| {
            find(&sessions, query)
                .map(short_id)
                .map_err(|error| error.to_string())
        };

        assert_eq!(found("claude@authz"), Ok("a1b2c3d4"));
        assert_eq!(found("notes"), Ok("c1b2c3d4"));
        assert_eq!(
            found("claude@main").unwrap_err(),
            "Several workspaces have `claude@main`. Name one of:\n  claude@kp/0.19/main\n  claude@web/main"
        );
        assert!(is_exact(&sessions[0], "claude@authz"));
        assert!(is_exact(&sessions[0], "a1b2"));
        assert!(is_exact(&sessions[3], "notes"));
        assert!(!is_exact(&sessions[3], "diary"));
    }

    #[test]
    fn a_session_is_found_by_its_address_its_id_or_its_words() {
        let sessions = [
            session("a1b2c3d4e5", "/git/kp/authz", "add roles", "kp/authz"),
            session("b1b2c3d4e5", "/git/kp/fix-authz", "", "kp/fix-authz"),
        ];
        let found = |query: &str| {
            find(&sessions, query)
                .map(|session| short_id(session).to_owned())
                .map_err(|error| error.to_string())
        };

        assert_eq!(found("claude@kp/authz").as_deref(), Ok("a1b2c3d4"));
        assert_eq!(found("b1").as_deref(), Ok("b1b2c3d4"));
        assert_eq!(found("roles").as_deref(), Ok("a1b2c3d4"));
        assert_eq!(
            found("nothing").as_deref(),
            Err(&"No session found matching 'nothing'".to_owned())
        );
        assert_eq!(
            found("authz"),
            Err(
                "Multiple sessions match 'authz'. Be more specific:\n  a1b2c3d4 authz (-)\n  b1b2c3d4 fix-authz (-)\n"
                    .to_owned()
            )
        );
    }
}
