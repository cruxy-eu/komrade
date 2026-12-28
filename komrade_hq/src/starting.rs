//! What the dialog that starts work asks of the daemon: which projects and branches there are, what would be made of
//! my words, and making it.
//!
//! A workspace, its first session and showing that one are three operations, one after the other, so that a failure in
//! one says what the ones before it left there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_control_client::{SendError, StreamError};
use komrade_fleet_client::FleetClient;
use komrade_hq_start::{NoAnswer, Outcome, Places, SessionRuns};
use komrade_sessions_client::{
    OpenTerminal, Place, SessionsClient, StartSession, StartSessionError, TerminalOf,
};
use komrade_workspaces_client::{
    BranchesToStartFrom, ListBranches, Proposal, ProposeWorkspace, StartWorkspace,
    StartWorkspaceError, WorkspaceAddress, WorkspacesClient,
};

use crate::follow::not_answered;

/// How often a question is asked again while the daemon reads the workspaces of a project, as it does when it starts.
const READING_TRIES: usize = 10;
const READING_FIRST_WAIT: Duration = Duration::from_millis(200);
const READING_LONGEST_WAIT: Duration = Duration::from_secs(3);

/// The features of the daemon that starting work takes.
#[derive(Clone)]
pub(crate) struct Starting {
    pub(crate) fleet: FleetClient,
    pub(crate) sessions: SessionsClient,
    /// What only reads: an answer comes at once, or not at all.
    pub(crate) asking: WorkspacesClient,
    /// What makes one, which takes as long as cloning a repository does.
    pub(crate) making: WorkspacesClient,
    pub(crate) socket: PathBuf,
}

/// Why a question got no answer.
enum Unasked {
    Refused(StartWorkspaceError),
    NotSent(SendError),
}

impl Starting {
    /// The projects, with the folders that they have. When only those are not known, there are none to choose from.
    pub(crate) async fn places(&self) -> Result<Places, String> {
        let fleet = self.fleet.directory().await;
        let fleet = fleet.map_err(|error| no_projects(&error, &self.socket))?;
        let tree = self.asking.tree().await.unwrap_or_else(|error| {
            tracing::warn!("the folders of the projects are not known: {error}");
            komrade_workspaces_client::Tree::default()
        });
        Ok(Places::of(fleet, &tree))
    }

    pub(crate) async fn branches(
        &self,
        list: ListBranches,
    ) -> Result<BranchesToStartFrom, NoAnswer> {
        let ask = || async {
            match self.asking.list_branches(list.clone()).await {
                Ok(Ok(branches)) => Ok(branches),
                Ok(Err(refused)) => Err(Unasked::Refused(refused)),
                Err(error) => Err(Unasked::NotSent(error)),
            }
        };
        let answered = ask.retry(while_it_reads()).when(is_reading).await;
        answered.map_err(|error| self.no_answer(&error))
    }

    pub(crate) async fn proposals(
        &self,
        propose: ProposeWorkspace,
    ) -> Result<Vec<Proposal>, NoAnswer> {
        let ask = || async {
            match self.asking.propose_workspace(propose.clone()).await {
                Ok(Ok(proposed)) => Ok(proposed.proposals),
                Ok(Err(refused)) => Err(Unasked::Refused(refused)),
                Err(error) => Err(Unasked::NotSent(error)),
            }
        };
        let answered = ask.retry(while_it_reads()).when(is_reading).await;
        answered.map_err(|error| self.no_answer(&error))
    }

    fn no_answer(&self, error: &Unasked) -> NoAnswer {
        match error {
            Unasked::Refused(
                refused @ (StartWorkspaceError::NotLoaded { .. }
                | StartWorkspaceError::Unavailable { .. }),
            ) => NoAnswer::NotNow {
                reason: refused.to_string(),
            },
            Unasked::Refused(refused @ StartWorkspaceError::OfOtherProject { project, .. }) => {
                NoAnswer::OfOtherProject {
                    project: project.clone(),
                    reason: refused.to_string(),
                }
            }
            Unasked::Refused(refused @ StartWorkspaceError::OfNoProject { repository }) => {
                NoAnswer::OfNoProject {
                    repository: repository.clone(),
                    reason: refused.to_string(),
                }
            }
            Unasked::Refused(refused) => NoAnswer::Refused {
                reason: refused.to_string(),
            },
            Unasked::NotSent(error) => NoAnswer::NotNow {
                reason: not_answered(error, &self.socket, "start a workspace"),
            },
        }
    }

    /// Makes the workspace, starts a session in it that runs `session`, or none, and shows that one in my terminal.
    pub(crate) async fn workspace(
        &self,
        start: StartWorkspace,
        session: Option<SessionRuns>,
    ) -> Outcome {
        let workspace = match self.making.start_workspace(start).await {
            Ok(Ok(workspace)) => workspace,
            Ok(Err(StartWorkspaceError::NotFinished { workspace, reason })) => {
                return Outcome::Unfinished { workspace, reason };
            }
            Ok(Err(refused)) => {
                return Outcome::NotMade {
                    reason: refused.to_string(),
                };
            }
            Err(error) => {
                let reason = not_answered(&error, &self.socket, "start a workspace");
                return match may_be_done(&error) {
                    true => Outcome::NotAnswered { reason },
                    false => Outcome::NotMade { reason },
                };
            }
        };
        match (session, workspace.directory) {
            (None, _) => Outcome::Made {
                workspace: workspace.address,
            },
            (Some(runs), Some(directory)) => self.session(workspace.address, directory, runs).await,
            (Some(_), None) => Outcome::SessionNotStarted {
                workspace: workspace.address,
                directory: None,
                reason: "the daemon did not say in which directory it is".to_owned(),
            },
        }
    }

    /// Starts a session in `workspace`, which is at `directory`, and shows it in my terminal.
    pub(crate) async fn session(
        &self,
        workspace: WorkspaceAddress,
        directory: PathBuf,
        runs: SessionRuns,
    ) -> Outcome {
        let start = StartSession {
            directory: directory.clone(),
            place: Some(Place::Workspace {
                workspace: workspace.clone(),
            }),
            name: None,
            prompt: None,
            command: match runs {
                SessionRuns::Shell => None,
                SessionRuns::Command { command } => Some(command),
            },
        };
        let (id, not_typed) = match self.sessions.start_session(start).await {
            Ok(Ok(session)) => (session.id, None),
            Ok(Err(StartSessionError::CommandNotStarted { id, reason })) => (id, Some(reason)),
            Ok(Err(refused)) => {
                return Outcome::SessionNotStarted {
                    workspace,
                    directory: Some(directory),
                    reason: refused.to_string(),
                };
            }
            Err(error) => {
                let reason = not_answered(&error, &self.socket, "start a session");
                return match may_be_done(&error) {
                    true => Outcome::SessionNotAnswered { workspace, reason },
                    false => Outcome::SessionNotStarted {
                        workspace,
                        directory: Some(directory),
                        reason,
                    },
                };
            }
        };
        let open = OpenTerminal {
            of: TerminalOf::Session { id },
            client: None,
        };
        let not_shown = match self.sessions.open_terminal(open).await {
            Ok(Ok(_)) => None,
            Ok(Err(refused)) => Some(refused.to_string()),
            Err(error) => Some(not_answered(&error, &self.socket, "open a session")),
        };
        // What to do about a command that was not started opens the session too.
        match (not_typed, not_shown) {
            (Some(reason), _) => Outcome::CommandNotStarted { workspace, reason },
            (None, Some(reason)) => Outcome::SessionNotShown { workspace, reason },
            (None, None) => Outcome::Made { workspace },
        }
    }
}

fn while_it_reads() -> ExponentialBuilder {
    ExponentialBuilder::default()
        .with_min_delay(READING_FIRST_WAIT)
        .with_max_delay(READING_LONGEST_WAIT)
        .with_max_times(READING_TRIES)
}

fn is_reading(error: &Unasked) -> bool {
    matches!(
        error,
        Unasked::Refused(StartWorkspaceError::NotLoaded { .. })
    )
}

/// Whether the daemon may have done what it did not answer.
fn may_be_done(error: &SendError) -> bool {
    match error {
        SendError::Unanswered { .. } | SendError::Unreadable | SendError::Unavailable { .. } => {
            true
        }
        SendError::Unreachable | SendError::NotServed { .. } | SendError::NotRead { .. } => false,
    }
}

/// Why it is not known which projects there are.
fn no_projects(error: &StreamError, socket: &Path) -> String {
    match error {
        StreamError::Unreachable => not_answered(&SendError::Unreachable, socket, ""),
        StreamError::NotServed { .. } => "The daemon is older than this app and knows no \
             projects. Start it again with this komrade."
            .to_owned(),
        error => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_that_was_never_reached_did_nothing_and_one_that_fell_silent_may_have() {
        assert!(!may_be_done(&SendError::Unreachable));
        let not_served = SendError::NotServed {
            feature: "workspaces",
            operation: "start-workspace",
        };
        assert!(!may_be_done(&not_served));
        let unanswered = SendError::Unanswered {
            feature: "workspaces",
            operation: "start-workspace",
        };
        assert!(may_be_done(&unanswered));
    }
}
