use crate::cmd::workspace::named::{Named, named};
use crate::cmd::workspace::workspace_at;
use crate::error::CmdError;
use crate::fmt::output::OutputFormat;
use crate::fmt::session::{Checks, Listed, Names};
use crate::global::here;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{Place, Session};
use std::path::Path;

/// Arguments for the list command.
#[derive(Args)]
pub struct ListArgs {
    /// Only the sessions of this workspace: its address, as `kp/0.19/authz`, `.` for the one I am in, or words of its
    /// name, its branch or its prompt [default: every session of this machine]
    pub workspace: Vec<String>,

    /// Leave out whether each tmux session runs
    #[arg(long)]
    pub skip_checks: bool,

    /// Output format
    #[arg(short, long, value_enum, default_value = "table")]
    pub output: OutputFormat,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

pub async fn list(args: ListArgs) -> Result<(), CmdError> {
    let daemon = as_proven(args.daemon).await?;
    let (sessions, names) = match args.workspace.as_slice() {
        [] => (daemon.session_list().await?.sessions, Names::LeftOut),
        words => {
            let words = words.join(" ");
            let of = sessions_of(&daemon, &words, &here()?).await?;
            if let Named::Loosely(workspace) = &of.workspace {
                eprintln!("`{words}` is the workspace `{workspace}`.");
            }
            (of.sessions, Names::Shown)
        }
    };
    let checks = if args.skip_checks {
        Checks::Skipped
    } else {
        Checks::Shown
    };
    args.output
        .print(&Listed {
            sessions,
            checks,
            names,
        })
        .or_raise(|| CmdError::failed("Failed to print sessions"))
}

/// The sessions of a workspace, and how that was named.
struct SessionsOf {
    workspace: Named,
    sessions: Vec<Session>,
}

/// The sessions of the workspace that `words` name in `here`.
async fn sessions_of(
    daemon: &ControlPlane,
    words: &str,
    here: &Path,
) -> Result<SessionsOf, CmdError> {
    let (tree, fleet) = (daemon.tree().await?, daemon.fleet_directory().await?);
    let workspace = named(&tree, &fleet, words, here)?;
    let (Named::Exactly(address) | Named::Loosely(address)) = &workspace;
    workspace_at(&tree, address)?;
    let mut sessions = daemon.session_list().await?.sessions;
    sessions.retain(|it| matches!(&it.place, Place::Workspace { workspace: of } if of == address));
    Ok(SessionsOf {
        workspace,
        sessions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};
    use crate::local_daemon::fake::{Answers, FakeDaemon, session_in};
    use crate::local_daemon::tests::soon;

    #[tokio::test]
    async fn the_sessions_of_a_workspace_are_those_that_live_in_it() {
        let session = |id: &str, place: Place| Session {
            id: id.into(),
            ..session_in(place)
        };
        let of = |workspace: &str| Place::Workspace {
            workspace: workspace.parse().unwrap(),
        };
        let daemon = FakeDaemon::with(Answers {
            session: session("a1b2c3d4", of("kp/login")),
            others: vec![
                session("b1b2c3d4", of("kp/main")),
                session("c1b2c3d4", Place::Free),
                session("d1b2c3d4", of("kp/login")),
            ],
            tree: tree_of(vec![
                workspace("kp/login"),
                workspace("kp/main"),
                workspace("kp/empty"),
            ]),
            ..Answers::default()
        });
        let listed = async |words: &str, here: &str| {
            let sessions = soon(sessions_of(&daemon.plane, words, Path::new(here))).await;
            let ids = |it: SessionsOf| {
                let ids = it.sessions.iter().map(|session| session.id.to_string());
                (it.workspace, ids.collect::<Vec<_>>())
            };
            sessions.map(ids).map_err(|error| error.to_string())
        };
        let login = "kp/login".parse().unwrap();
        let ids = vec!["a1b2c3d4".to_owned(), "d1b2c3d4".to_owned()];
        let exactly = Ok((Named::Exactly(login), ids.clone()));
        let loosely = Ok((Named::Loosely("kp/login".parse().unwrap()), ids));

        assert_eq!(listed("kp/login", "/").await, exactly);
        assert_eq!(listed("login", "/").await, loosely);
        assert_eq!(listed(".", "/git/kp/login/src").await, exactly);
        assert_eq!(
            listed("kp/empty", "/").await,
            Ok((Named::Exactly("kp/empty".parse().unwrap()), vec![]))
        );
        assert_eq!(
            listed("kp/gone", "/").await,
            Err("There is no workspace `kp/gone`".to_owned())
        );
        assert_eq!(
            listed("nothing", "/").await,
            Err("No workspace matches `nothing`".to_owned())
        );
    }
}
