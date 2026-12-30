//! `komrade session start`: in a repository a worktree plus a tmux session, with no issue; elsewhere a tmux session in
//! the directory I am in. With `--name`, a session of that name in a workspace, and no worktree is made.

use crate::caller::name_of;
use crate::cmd::agent::{AgentArgs, not_started, start_session};
use crate::cmd::session::named::short_id;
use crate::cmd::workspace::named::{address_called, workspaces_of};
use crate::cmd::workspace::open::started_in;
use crate::cmd::workspace::workspace_meant;
use crate::error::CmdError;
use crate::global::here;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_sessions_client::{
    AgentToStart, FirstMessage, OpenTerminal, Session, SessionName, StartSession,
    StartSessionInWorktree, TerminalOf,
};
use komrade_workspaces_client::WorkspaceAddress;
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

    #[command(flatten)]
    pub agent: AgentArgs,

    /// What the agent is told first
    #[arg(long, requires = "agent", allow_hyphen_values = true)]
    pub brief: Option<FirstMessage>,

    /// Switch to the new session's tmux session once it runs
    #[arg(long)]
    pub switch: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Execute `komrade session start`.
#[tracing::instrument(skip_all)]
pub async fn session_start(args: SessionStartArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let daemon = as_proven(args.daemon).await?;
    let agent = args.agent.told(args.brief)?;
    if agent.is_some() && args.branch.is_some() {
        bail!(CmdError::failed(
            "An agent starts in a workspace or in the directory you are in, and no branch is made for it: leave out \
             `--branch`."
        ));
    }
    let session = match (args.name, agent) {
        // One with an agent is new, so its words name a workspace, also without a name for the session.
        (name, agent) if name.is_some() || agent.is_some() => {
            start_named(&daemon, &args.description, name, agent, &here()?).await?
        }
        _ => {
            // A script calls it with `--switch` and what I typed, and nobody would see it refused.
            if !args.switch {
                refuse_workspace(&daemon, &args.description).await?;
            }
            start_for(&daemon, &args.description, args.branch).await?
        }
    };
    println!("Created session at: {}", session.directory.display());
    println!("Session ID: {}", short_id(&session));
    println!("tmux session: {}", session.terminal);

    if args.switch {
        let opened = daemon
            .sessions()
            .open_terminal(OpenTerminal {
                of: TerminalOf::Session { id: session.id },
                client: name_of(seat).await,
            })
            .await
            .map_err(|error| daemon.unsent(&error))?;
        if let Err(refused) = opened {
            bail!(CmdError::failed(refused.to_string()));
        }
    }
    Ok(())
}

/// A session called `name`, or after its `agent`, in the workspace that `words` name in `here`. With no words it starts
/// in `here`, and lives in the workspace around that, or is free when there is none.
async fn start_named(
    daemon: &ControlPlane,
    words: &[String],
    name: Option<SessionName>,
    agent: Option<AgentToStart>,
    here: &Path,
) -> Result<Session, CmdError> {
    if !words.is_empty() {
        let (tree, fleet) = (daemon.tree().await?, daemon.fleet_directory().await?);
        let workspace = workspace_meant(&tree, &fleet, &words.join(" "), here)?;
        return started_in(daemon, workspace, name, agent).await;
    }
    let started = start_session(daemon, here.to_owned(), None, name, agent)
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match started {
        Ok(session) => Ok(session),
        Err(refused) => bail!(not_started(&refused)),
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
        let started = sessions.start_session_in_worktree(start).await;
        if let Ok(Ok(session)) = &started {
            eprintln!("{}", made_worktree(session));
        }
        started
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

/// Refuses `description` when it is `.` or the address of a workspace that exists: whoever types that means a session
/// there, and not a worktree that is named after it. Every other text is a description.
async fn refuse_workspace(daemon: &ControlPlane, description: &[String]) -> Result<(), CmdError> {
    let text = description.join(" ");
    let text = text.trim();
    let is_workspace = if text == "." {
        true
    } else if let Ok(address) = text.parse::<WorkspaceAddress>() {
        names_a_workspace(daemon, address).await
    } else {
        false
    };
    if is_workspace {
        bail!(CmdError::failed(format!(
            "`{text}` names a workspace, and without `--name` a session starts for a description. Name the session to \
             start it there: `komrade session start {text} --name <name>`."
        )));
    }
    Ok(())
}

/// Whether a workspace has `address`. A daemon whose workspaces do not run still makes a worktree, and what was made is
/// said.
async fn names_a_workspace(daemon: &ControlPlane, address: WorkspaceAddress) -> bool {
    let Ok(tree) = daemon.tree().await else {
        return false;
    };
    let is_there =
        |address: &WorkspaceAddress| workspaces_of(&tree).any(|it| it.address == *address);
    if is_there(&address) {
        return true;
    }
    // Only an alias needs the projects, which the daemon may not say.
    let Ok(fleet) = daemon.fleet_directory().await else {
        return false;
    };
    address_called(&tree, &fleet, address).is_some_and(|address| is_there(&address))
}

/// That a worktree was made for `session`, and on which branch.
fn made_worktree(session: &Session) -> String {
    match &session.branch {
        Some(branch) => format!("A worktree was made for it, on the branch `{branch}`."),
        None => "A worktree was made for it.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use komrade_session::MemorySeat;
    use komrade_sessions_client::Place;
    use serde_json::{Value, json};

    use super::*;
    use crate::cmd::agent::AgentCliArg;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};
    use crate::local_daemon::fake::{Answers, FakeDaemon, fleet_with, session_in};
    use crate::local_daemon::tests::{OlderDaemon, at, soon};

    #[tokio::test]
    async fn an_older_daemon_starts_no_session_where_a_worktree_was_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let older = OlderDaemon::default();
        let _server = older.listen(&socket);

        // The tests run in the repository of komrade.
        let args = SessionStartArgs {
            description: vec!["the login".to_owned()],
            branch: None,
            name: None,
            agent: AgentArgs::default(),
            brief: None,
            switch: true,
            daemon: at(&socket),
        };
        let started = soon(session_start(args, &MemorySeat::outside())).await;

        let said = started.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
        assert!(older.asked().is_empty());
    }

    #[tokio::test]
    async fn an_older_daemon_starts_no_shell_where_an_agent_was_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let older = OlderDaemon::default();
        let _server = older.listen(&socket);

        let args = SessionStartArgs {
            description: Vec::new(),
            branch: None,
            name: None,
            agent: AgentArgs {
                agent: Some(AgentCliArg::Claude),
                model: None,
            },
            brief: None,
            switch: false,
            daemon: at(&socket),
        };
        let started = soon(session_start(args, &MemorySeat::outside())).await;

        let said = started.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
        assert!(older.asked().is_empty());
    }

    #[tokio::test]
    async fn an_agent_starts_in_the_workspace_that_is_named_and_no_worktree_is_made() {
        let daemon = FakeDaemon::with(Answers {
            tree: tree_of(vec![workspace("kp/login")]),
            ..Answers::default()
        });
        let args = |branch: Option<&str>, brief: &str| SessionStartArgs {
            description: vec!["kp/login".to_owned()],
            branch: branch.map(str::to_owned),
            name: None,
            agent: AgentArgs {
                agent: Some(AgentCliArg::Claude),
                model: None,
            },
            brief: Some(brief.parse().unwrap()),
            switch: false,
            daemon: daemon.socket(),
        };

        let brief = "--bg is slow\nfind out why";
        let seat = MemorySeat::outside();
        for (branch, brief, why) in [
            (Some("login"), brief, "--branch"),
            (None, "update", "more than one word"),
        ] {
            let refused = soon(session_start(args(branch, brief), &seat)).await;
            let refused = refused.unwrap_err().to_string();
            assert!(refused.contains(why), "{refused}");
        }
        soon(session_start(args(None, brief), &seat)).await.unwrap();

        let asked = daemon.asked();
        let [start] = &asked[..] else {
            panic!("{asked:?}")
        };
        let start: Value = serde_json::from_str(start).unwrap();
        assert_eq!(start["place"]["workspace"], "kp/login");
        assert_eq!(start.get("name"), None);
        assert_eq!(
            start["agent"],
            json!({ "cli": "claude", "message": "--bg is slow\nfind out why" })
        );
    }

    #[tokio::test]
    async fn a_workspace_without_a_name_is_refused_but_with_switch_every_text_is_a_description() {
        let daemon = FakeDaemon::with(Answers {
            tree: tree_of(vec![workspace("kp/login")]),
            fleet: Some(fleet_with("kp", "platform")),
            ..Answers::default()
        });
        let words = |text: &str| -> Vec<String> { text.split(' ').map(str::to_owned).collect() };

        let args = |text: &str, switch: bool| SessionStartArgs {
            description: words(text),
            branch: None,
            name: None,
            agent: AgentArgs::default(),
            brief: None,
            switch,
            daemon: daemon.socket(),
        };

        let seat = MemorySeat::in_terminal("notes").called("/dev/ttys004");
        for text in [".", "kp/login", "platform/login"] {
            let refused = soon(session_start(args(text, false), &seat)).await;
            let said = refused.unwrap_err().to_string();
            let instead = format!("`komrade session start {text} --name <name>`");
            assert!(said.contains(&instead), "{said}");
        }
        for text in ["login", "kp/gone", "fix kp/login", "fixing api login-bug"] {
            let taken = soon(refuse_workspace(&daemon.plane, &words(text))).await;
            assert!(taken.is_ok(), "{text}: {taken:?}");
        }
        assert!(daemon.asked().is_empty());

        // The tests run in the repository of komrade.
        for text in [".", "kp/login"] {
            let started = soon(session_start(args(text, true), &seat)).await;
            assert!(started.is_ok(), "{text}: {started:?}");
        }
        assert_eq!(
            daemon.asked(),
            [
                "a worktree for `.`",
                "show the session `a1b2c3d4` at `/dev/ttys004`",
                "a worktree for `kp/login`",
                "show the session `a1b2c3d4` at `/dev/ttys004`",
            ]
        );
    }

    #[tokio::test]
    async fn a_workspace_is_known_by_its_address_where_the_projects_are_not_served() {
        let daemon = FakeDaemon::with(Answers {
            tree: tree_of(vec![workspace("kp/login")]),
            fleet: None,
            ..Answers::default()
        });
        let refuses = async |text: &str| {
            let words = [text.to_owned()];
            soon(refuse_workspace(&daemon.plane, &words)).await.is_err()
        };

        assert!(refuses("kp/login").await);
        assert!(!refuses("platform/login").await);
    }

    #[tokio::test]
    async fn an_address_is_a_description_where_the_workspaces_are_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _server = OlderDaemon::default().listen(&socket);
        let daemon = ControlPlane::at(at(&socket)).unwrap();

        let taken = soon(refuse_workspace(&daemon, &["fix/login".to_owned()])).await;

        assert!(taken.is_ok(), "{taken:?}");
    }

    #[test]
    fn a_worktree_that_was_made_is_said_with_its_branch() {
        assert_eq!(
            made_worktree(&session_in(Place::Free)),
            "A worktree was made for it, on the branch `login`."
        );
    }

    #[tokio::test]
    async fn a_session_with_a_name_starts_in_the_workspace_that_is_named_and_makes_no_worktree() {
        let mut archived = workspace("kp/old");
        archived.archived_at = Some("2026-12-23T09:15:00Z".parse().unwrap());
        let daemon = FakeDaemon::with(Answers {
            tree: tree_of(vec![workspace("kp/login"), workspace("kp/main"), archived]),
            ..Answers::default()
        });
        let start = async |words: &[&str], here: &str| {
            let words: Vec<String> = words.iter().map(ToString::to_string).collect();
            let name = Some("claude".parse().unwrap());
            let started = start_named(&daemon.plane, &words, name, None, Path::new(here));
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
