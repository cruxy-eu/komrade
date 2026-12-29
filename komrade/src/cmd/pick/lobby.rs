//! The lobby: the tmux session that my client goes to when komrade ends the one it shows. It runs the session picker,
//! and says above it which workspaces did not go whole: `komrade stop` ends with its tmux session, before it could.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_control_client::StreamError;
use komrade_machine::prelude::*;
use komrade_session::{Seat, Sits};
use komrade_workspaces_client::{StreamMessage, Tree, WorkspacesClient};

use crate::cmd::PickArgs;
use crate::cmd::pick::pick_in_lobby;
use crate::cmd::workspace::list::unfinished;
use crate::cmd::workspace::named::workspaces_of;
use crate::error::CmdError;
use crate::local_daemon::{ControlPlane, SocketArgs};

/// The longest that the lobby waits before it tries the daemon again.
const RETRY_AT_MOST: Duration = Duration::from_secs(10);

/// Runs the picker at `seat`, with the unfinished workspaces above it.
pub async fn lobby(args: PickArgs, seat: Arc<impl Seat + 'static>) -> Result<(), CmdError> {
    let telling = match seat.sits() {
        Sits::InTerminal => {
            let telling = tell_unfinished(Arc::clone(&seat), args.daemon.clone());
            Some(tokio::spawn(telling))
        }
        Sits::Outside => None,
    };
    let picked = pick_in_lobby(args, &*seat).await;
    if let Some(telling) = telling {
        telling.abort();
    }
    picked
}

/// The line above the picker, and what it says now.
struct LineAbove<S> {
    seat: Arc<S>,
    says: Option<String>,
}

impl<S: Seat> LineAbove<S> {
    /// Says of `tree` what the lobby does, when that is something else than before.
    async fn show(&mut self, tree: &Tree) {
        let line = line_of(tree);
        if line == self.says {
            return;
        }
        if let Err(error) = self.seat.say_above(line.as_deref()).await {
            tracing::debug!(%error, "could not say in the lobby which workspaces are unfinished");
        }
        self.says = line;
    }
}

/// Keeps the line above what `seat` shows as the live state is, for as long as it runs.
async fn tell_unfinished(seat: Arc<impl Seat>, socket: SocketArgs) {
    let Ok(daemon) = ControlPlane::at(socket) else {
        return;
    };
    let workspaces = daemon.workspaces();
    let line = tokio::sync::Mutex::new(LineAbove { seat, says: None });
    let backoff = ExponentialBuilder::default()
        .with_max_delay(RETRY_AT_MOST)
        .without_max_times();
    let _: std::result::Result<Infallible, StreamError> =
        (|| async { follow(&workspaces, &mut *line.lock().await).await })
            .retry(backoff)
            .await;
}

/// Has `line` say each tree, until the live state ends.
async fn follow(
    workspaces: &WorkspacesClient,
    line: &mut LineAbove<impl Seat>,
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
        line.show(&tree).await;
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
    use komrade_session::{MemorySeat, SeatCall};
    use komrade_workspaces_client::{Unfinished, UnfinishedWork, Workspace};

    use super::*;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};

    fn ending(address: &str, reason: Option<&str>) -> Workspace {
        let mut workspace = workspace(address);
        workspace.unfinished = Some(Unfinished {
            work: UnfinishedWork::Removing,
            reason: reason.map(Into::into),
        });
        workspace
    }

    #[tokio::test]
    async fn the_line_above_the_picker_changes_with_the_tree_and_goes_with_the_last_of_them() {
        let seat = MemorySeat::in_terminal("komrade-lobby");
        let mut line = LineAbove {
            seat: Arc::new(seat.clone()),
            says: None,
        };
        let fine = tree_of(vec![workspace("kp/fine")]);
        let going = tree_of(vec![ending("kp/authz", None)]);

        for tree in [&fine, &going, &going, &fine] {
            line.show(tree).await;
        }

        let said = "`kp/authz` is being removed".to_owned();
        assert_eq!(
            seat.calls(),
            [SeatCall::SayAbove(Some(said)), SeatCall::SayAbove(None)]
        );
    }

    #[test]
    fn the_lobby_says_what_did_not_go_before_what_is_going() {
        let going = ending("kp/authz", None);
        let stays = ending("kp/login", Some("somebody\nlocked it"));

        assert_eq!(
            line_of(&tree_of(vec![going, workspace("kp/fine"), stays])).as_deref(),
            Some("`kp/login` was not removed: somebody locked it  │  `kp/authz` is being removed")
        );
        assert_eq!(line_of(&tree_of(vec![workspace("kp/fine")])), None);
    }
}
