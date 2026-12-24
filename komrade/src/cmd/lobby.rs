//! The lobby: the tmux session that my client goes to when komrade ends the one it shows. It runs the session picker,
//! and says above it which workspaces did not go whole: `komrade stop` ends with its tmux session, before it could.

use std::convert::Infallible;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_control_client::StreamError;
use komrade_machine::prelude::*;
use komrade_workspaces_client::{StreamMessage, Tree, WorkspacesClient};

use crate::cmd::CmdError;
use crate::cmd::PickArgs;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::pick::pick_in_lobby;
use crate::cmd::tmux;
use crate::cmd::workspace_list::{unfinished, workspaces_of};

/// The longest that the lobby waits before it tries the daemon again.
const RETRY_AT_MOST: Duration = Duration::from_secs(10);

/// Runs the picker, with the unfinished workspaces above it.
pub async fn lobby(args: PickArgs) -> Result<(), CmdError> {
    let socket = args.daemon.clone();
    let telling = tmux::pane().map(|pane| tokio::spawn(tell_unfinished(pane, socket)));
    let picked = pick_in_lobby(args).await;
    if let Some(telling) = telling {
        telling.abort();
    }
    picked
}

/// Keeps the line above `pane` as the live state is, for as long as it runs.
async fn tell_unfinished(pane: String, socket: SocketArgs) {
    let Ok(daemon) = ControlPlane::at(socket) else {
        return;
    };
    let workspaces = daemon.workspaces();
    let mut shown = None;
    let mut show = |tree: &Tree| {
        let line = line_of(tree);
        if line != shown {
            if let Err(error) = tmux::server().show_above(&pane, line.as_deref()) {
                tracing::debug!(%error, "could not say in the lobby which workspaces are unfinished");
            }
            shown = line;
        }
    };
    let backoff = ExponentialBuilder::default()
        .with_max_delay(RETRY_AT_MOST)
        .without_max_times();
    let lock = tokio::sync::Mutex::new(&mut show);
    let _: std::result::Result<Infallible, StreamError> =
        (|| async { follow(&workspaces, &mut *lock.lock().await).await })
            .retry(backoff)
            .await;
}

/// Hands each tree to `show`, until the live state ends.
async fn follow(
    workspaces: &WorkspacesClient,
    show: &mut impl FnMut(&Tree),
) -> std::result::Result<Infallible, StreamError> {
    let mut stream = workspaces.follow().await?;
    let mut tree = Tree::default();
    loop {
        match stream.next().await.map_err(|error| (*error).clone())? {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                tree = snapshot.state;
            }
            StreamMessage::Change(change) => tree.apply(change.change),
        }
        show(&tree);
    }
}

/// What the lobby says of `tree`: each workspace that could not be finished, and then each that is being worked on.
fn line_of(tree: &Tree) -> Option<String> {
    let mut lines: Vec<(bool, String)> = workspaces_of(tree)
        .filter_map(|workspace| {
            let failed = workspace.unfinished.as_ref()?.reason.is_some();
            let says = unfinished(workspace)?;
            Some((!failed, format!("`{}` {says}", workspace.address)))
        })
        .collect();
    lines.sort_by_key(|(goes_on, _)| *goes_on);
    let lines: Vec<String> = lines.into_iter().map(|(_, line)| line).collect();
    (!lines.is_empty()).then(|| lines.join("  │  "))
}

#[cfg(test)]
mod tests {
    use komrade_workspaces_client::{Unfinished, UnfinishedWork};

    use super::*;
    use crate::cmd::workspace_list::tests::{tree_of, workspace};

    #[test]
    fn the_lobby_says_what_did_not_go_before_what_is_going() {
        let ending = |address: &str, reason: Option<&str>| {
            let mut workspace = workspace(address);
            workspace.unfinished = Some(Unfinished {
                work: UnfinishedWork::Removing,
                reason: reason.map(Into::into),
            });
            workspace
        };
        let going = ending("kp/authz", None);
        let stays = ending("kp/login", Some("somebody\nlocked it"));

        assert_eq!(
            line_of(&tree_of(vec![going, workspace("kp/fine"), stays])).as_deref(),
            Some("`kp/login` was not removed: somebody locked it  │  `kp/authz` is being removed")
        );
        assert_eq!(line_of(&tree_of(vec![workspace("kp/fine")])), None);
    }
}
