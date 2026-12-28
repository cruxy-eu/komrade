//! `komrade session start`: in a repository a worktree plus a tmux session, with no issue; elsewhere a tmux session in
//! the directory I am in. With `--name`, a session of that name in a workspace, and no worktree is made.

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::{here, short_id};
use crate::cmd::tmux;
use crate::cmd::workspace::workspace_meant;
use crate::cmd::workspace_open::started_in;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{
    OpenTerminal, Session, SessionName, StartSession, StartSessionInWorktree, TerminalOf,
};
use std::path::Path;

/// Arguments for `komrade session start`.
#[derive(Args)]
pub struct SessionStartArgs {
    /// Description for the branch (e.g., "fixing api login-bug"). Not needed outside a repository. With --name, the
    /// workspace that the session starts in: its address, as `kp/0.19/authz`, `.`, or words that only it has
    #[arg(num_args = 1..)]
    pub description: Vec<String>,

    /// Override the branch name entirely
    #[arg(short, long)]
    pub branch: Option<String>,

    /// What to call the session. It starts in the workspace that is named, or in the directory I am in, and no
    /// worktree is made for it. A name that is taken there gets a number
    #[arg(long, conflicts_with = "branch")]
    pub name: Option<SessionName>,

    /// Switch to the new session's tmux session once it runs
    #[arg(long)]
    pub switch: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Execute `komrade session start`.
#[tracing::instrument(skip_all)]
pub async fn session_start(args: SessionStartArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let session = match args.name {
        Some(name) => start_named(&daemon, &args.description, name, &here()?).await?,
        None => start_for(&daemon, &args.description, args.branch).await?,
    };
    println!("Created session at: {}", session.directory.display());
    println!("Session ID: {}", short_id(&session));
    println!("tmux session: {}", session.terminal);

    if args.switch {
        let opened = daemon
            .sessions()
            .open_terminal(OpenTerminal {
                of: TerminalOf::Session { id: session.id },
                client: tmux::client(),
            })
            .await
            .map_err(|error| daemon.unsent(&error))?;
        if let Err(refused) = opened {
            bail!(CmdError::failed(refused.to_string()));
        }
    }
    Ok(())
}

/// A session called `name` in the workspace that `words` name in `here`. With no words it starts in `here`, and lives
/// in the workspace around that, or is free when there is none.
async fn start_named(
    daemon: &ControlPlane,
    words: &[String],
    name: SessionName,
    here: &Path,
) -> Result<Session, CmdError> {
    if !words.is_empty() {
        let workspace = workspace_meant(&daemon.tree().await?, &words.join(" "), here)?;
        return started_in(daemon, workspace, Some(name)).await;
    }
    let started = daemon
        .sessions()
        .start_session(StartSession {
            directory: here.to_owned(),
            place: None,
            name: Some(name),
            prompt: None,
            command: None,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match started {
        Ok(session) => Ok(session),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
}

/// A session for what `description` says: in a repository with a worktree of its own, elsewhere in the directory I am
/// in.
async fn start_for(
    daemon: &ControlPlane,
    description: &[String],
    branch: Option<String>,
) -> Result<Session, CmdError> {
    let directory = std::env::current_dir()
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
    let prompt = (!description.is_empty()).then(|| description.join(" "));
    // Making a worktree may take long, so whether the daemon answers at all is asked first.
    daemon.session_list().await?;
    let sessions = daemon.patient_sessions();
    let started = if komrade_git::repository_around(&directory).is_some() {
        if prompt.is_none() {
            bail!(CmdError::failed(
                "Say what the session is for: its branch is named after it."
            ));
        }
        let start = StartSessionInWorktree {
            directory,
            prompt,
            branch,
        };
        sessions.start_session_in_worktree(start).await
    } else if branch.is_some() {
        bail!(CmdError::failed(format!(
            "`{}` is in no repository, so there is no branch to make.",
            directory.display()
        )));
    } else {
        let start = StartSession {
            directory,
            place: None,
            name: None,
            prompt,
            command: None,
        };
        sessions.start_session(start).await
    };
    let started = started.map_err(|error| daemon.unsent(&error))?;
    match started {
        Ok(session) => Ok(session),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, at, soon};
    use crate::cmd::scripted_daemon::{Scripted, ScriptedDaemon};
    use crate::cmd::workspace_list::tests::{tree_of, workspace};

    #[tokio::test]
    async fn an_older_daemon_starts_no_session_where_a_worktree_was_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let older = OlderDaemon::default();
        let _server = older.listen(&socket);

        // The tests run in the repository of komrade.
        let started = soon(session_start(SessionStartArgs {
            description: vec!["the login".to_owned()],
            branch: None,
            name: None,
            switch: true,
            daemon: at(&socket),
        }))
        .await;

        let said = started.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
        assert!(older.asked().is_empty());
    }

    #[tokio::test]
    async fn a_session_with_a_name_starts_in_the_workspace_that_is_named_and_makes_no_worktree() {
        let mut archived = workspace("kp/old");
        archived.archived_at = Some("2026-12-23T09:15:00Z".parse().unwrap());
        let daemon = ScriptedDaemon::with(Scripted {
            tree: tree_of(vec![workspace("kp/login"), workspace("kp/main"), archived]),
            ..Scripted::default()
        });
        let start = async |words: &[&str], here: &str| {
            let words: Vec<String> = words.iter().map(ToString::to_string).collect();
            let name = "claude".parse().unwrap();
            let started = start_named(&daemon.plane, &words, name, Path::new(here));
            soon(started).await.map_err(|error| error.to_string())
        };

        for (words, here) in [
            (&["kp/login"][..], "/"),
            (&["feat", "login"], "/"),
            (&["."], "/git/kp/login/src"),
            (&[], "/git/kp/login/src"),
        ] {
            let started = start(words, here).await;
            assert!(started.is_ok(), "{words:?}: {started:?}");
        }
        let gone = start(&["kp/gone"], "/").await.unwrap_err();
        let several = start(&["feat"], "/").await.unwrap_err();
        let old = start(&["kp/old"], "/").await.unwrap_err();

        assert_eq!(gone, "There is no workspace `kp/gone`");
        assert!(several.starts_with("Several workspaces match"), "{several}");
        assert!(old.contains("is archived"), "{old}");
        let in_login = json!({
            "directory": "/git/kp/login",
            "place": { "kind": "workspace", "workspace": "kp/login" },
            "name": "claude",
        });
        // The daemon knows whose directory that is.
        let where_i_am = json!({ "directory": "/git/kp/login/src", "name": "claude" });
        let asked = daemon.asked();
        let asked = asked
            .iter()
            .map(|it| serde_json::from_str::<Value>(it).unwrap());
        assert_eq!(
            asked.collect::<Vec<_>>(),
            [in_login.clone(), in_login.clone(), in_login, where_i_am]
        );
    }
}
