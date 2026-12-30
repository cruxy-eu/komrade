//! `komrade workspace open`: my terminal goes to the last session of a workspace.

use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_sessions_client::{AgentToStart, Place, Session, SessionName, TerminalState};
use komrade_workspaces_client::{Workspace, WorkspaceAddress};

use crate::cmd::agent::{not_started, start_session};
use crate::cmd::session::open::show;
use crate::cmd::workspace::{WorkspaceArg, named_in};
use crate::error::CmdError;
use crate::local_daemon::ControlPlane;
use crate::local_daemon::asking::as_proven;

/// Arguments for `komrade workspace open`.
#[derive(Args)]
pub struct WorkspaceOpenArgs {
    #[command(flatten)]
    pub workspace: WorkspaceArg,
}

/// Open the last session of a workspace, or a new terminal in it when it has none.
pub async fn workspace_open(args: WorkspaceOpenArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let daemon = as_proven(args.workspace.daemon.clone()).await?;
    let (tree, fleet) = (daemon.tree().await?, daemon.fleet_directory().await?);
    let workspace = named_in(&tree, &fleet, &args.workspace)?;
    let sessions = daemon.session_list().await?.sessions;
    let session = match last_of(&workspace.address, &sessions) {
        Some(session) => session.clone(),
        None => started_in(&daemon, workspace, None, None).await?,
    };
    show(&daemon, seat, &session).await
}

/// The session of `workspace` that was started last, one that runs before one that does not. Nothing says which one I
/// used last.
fn last_of<'a>(workspace: &WorkspaceAddress, sessions: &'a [Session]) -> Option<&'a Session> {
    sessions
        .iter()
        .filter(|it| matches!(&it.place, Place::Workspace { workspace: of } if of == workspace))
        .max_by_key(|it| (it.state == TerminalState::Live, it.started_at))
}

/// A new terminal in `workspace`, called `name`, or `terminal` when there is none.
pub async fn started_in(
    daemon: &ControlPlane,
    workspace: Workspace,
    name: Option<SessionName>,
    agent: Option<AgentToStart>,
) -> Result<Session, CmdError> {
    let address = workspace.address;
    if workspace.archived_at.is_some() {
        bail!(CmdError::failed(format!(
            "The workspace `{address}` is archived, so there is no directory to open."
        )));
    }
    let directory = workspace.directory.ok_or_raise(|| {
        CmdError::failed(format!(
            "The workspace `{address}` has no directory on this machine"
        ))
    })?;
    let place = Place::Workspace { workspace: address };
    let started = start_session(daemon, directory, Some(place), name, agent)
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match started {
        Ok(session) => Ok(session),
        Err(refused) => bail!(not_started(&refused)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::cmd::workspace::list::tests::workspace;
    use crate::local_daemon::fake::{FakeDaemon, session_in};
    use crate::local_daemon::tests::soon;

    fn session(id: &str, workspace: &str, state: TerminalState, minute: u32) -> Session {
        let workspace = workspace.parse().unwrap();
        Session {
            id: id.into(),
            state,
            started_at: format!("2026-12-28T09:{minute:02}:00Z").parse().unwrap(),
            ..session_in(Place::Workspace { workspace })
        }
    }

    #[test]
    fn the_last_session_that_runs_is_opened_and_one_that_is_down_when_none_does() {
        let mut sessions = vec![
            session("a", "kp/login", TerminalState::Live, 1),
            session("b", "kp/login", TerminalState::Live, 2),
            session("c", "kp/login", TerminalState::Down, 3),
            session("d", "kp/other", TerminalState::Live, 4),
        ];
        let login = "kp/login".parse().unwrap();
        let last = |sessions: &[Session]| last_of(&login, sessions).map(|it| it.id.to_string());

        assert_eq!(last(&sessions).as_deref(), Some("b"));
        sessions.retain(|it| it.state == TerminalState::Down);
        assert_eq!(last(&sessions).as_deref(), Some("c"));
        assert_eq!(last(&[]), None);
    }

    #[tokio::test]
    async fn a_terminal_is_started_in_a_workspace_and_none_in_an_archived_one() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let mut archived = workspace("kp/old");
        archived.archived_at = Some("2026-12-23T09:15:00Z".parse().unwrap());

        let refused = soon(started_in(&daemon.plane, archived, None, None)).await;
        let started = soon(started_in(&daemon.plane, workspace("kp/login"), None, None)).await;

        assert!(refused.unwrap_err().to_string().contains("is archived"));
        assert!(started.is_ok(), "{started:?}");
        let asked = daemon.asked();
        let asked = asked
            .iter()
            .map(|it| serde_json::from_str::<Value>(it).unwrap());
        assert_eq!(
            asked.collect::<Vec<_>>(),
            [json!({
                "directory": "/git/kp/login",
                "place": { "kind": "workspace", "workspace": "kp/login" },
            })]
        );
    }
}
