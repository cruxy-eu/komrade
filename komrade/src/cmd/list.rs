use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::here;
use crate::cmd::workspace::workspace_meant;
use crate::fmt::output::OutputFormat;
use crate::fmt::session::{Checks, Listed};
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
    let daemon = ControlPlane::at(args.daemon)?;
    let sessions = match args.workspace.as_slice() {
        [] => daemon.session_list().await?.sessions,
        words => sessions_of(&daemon, &words.join(" "), &here()?).await?,
    };
    let checks = if args.skip_checks {
        Checks::Skipped
    } else {
        Checks::Shown
    };
    args.output
        .print(&Listed { sessions, checks })
        .or_raise(|| CmdError::failed("Failed to print sessions"))
}

/// The sessions of the workspace that `words` name in `here`.
async fn sessions_of(
    daemon: &ControlPlane,
    words: &str,
    here: &Path,
) -> Result<Vec<Session>, CmdError> {
    let workspace = workspace_meant(&daemon.tree().await?, words, here)?.address;
    let mut sessions = daemon.session_list().await?.sessions;
    sessions
        .retain(|it| matches!(&it.place, Place::Workspace { workspace: of } if *of == workspace));
    Ok(sessions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::local_daemon::tests::soon;
    use crate::cmd::scripted_daemon::{Scripted, ScriptedDaemon, session_in};
    use crate::cmd::workspace_list::tests::{tree_of, workspace};

    #[tokio::test]
    async fn the_sessions_of_a_workspace_are_those_that_live_in_it() {
        let session = |id: &str, place: Place| Session {
            id: id.into(),
            ..session_in(place)
        };
        let of = |workspace: &str| Place::Workspace {
            workspace: workspace.parse().unwrap(),
        };
        let daemon = ScriptedDaemon::with(Scripted {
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
            ..Scripted::default()
        });
        let listed = async |words: &str, here: &str| {
            let sessions = soon(sessions_of(&daemon.plane, words, Path::new(here))).await;
            let ids = |it: Vec<Session>| -> Vec<String> {
                it.iter().map(|session| session.id.to_string()).collect()
            };
            sessions.map(ids).map_err(|error| error.to_string())
        };
        let of_login = Ok(vec!["a1b2c3d4".to_owned(), "d1b2c3d4".to_owned()]);

        assert_eq!(listed("kp/login", "/").await, of_login);
        assert_eq!(listed("login", "/").await, of_login);
        assert_eq!(listed(".", "/git/kp/login/src").await, of_login);
        assert_eq!(listed("kp/empty", "/").await, Ok(vec![]));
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
