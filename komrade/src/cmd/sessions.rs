//! What the session commands share: which session a query means, and how it is named.

use komrade_machine::prelude::*;
use komrade_sessions_client::{Place, Session};

use crate::cmd::CmdError;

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

/// The one of `sessions` that `query` means: its address, `claude@komrade/fix-inbox`, or as [`SessionMatch`] says.
pub fn find<'a>(sessions: &'a [Session], query: &str) -> Result<&'a Session, CmdError> {
    let addressed = sessions.iter().find(|session| {
        matches!(&session.place, Place::Workspace { workspace }
            if query == format!("{}@{workspace}", session.name))
    });
    if let Some(session) = addressed {
        return Ok(session);
    }
    let records: Vec<komrade_session::Session> = sessions.iter().map(record).collect();
    let matches: Vec<&Session> = records
        .find_matches(query)
        .into_iter()
        .filter_map(|record| sessions.iter().find(|session| session.id == record.id))
        .collect();
    match matches[..] {
        [] => bail!(CmdError::failed(format!(
            "No session found matching '{query}'"
        ))),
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
