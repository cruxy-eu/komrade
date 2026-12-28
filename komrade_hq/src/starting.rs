//! What the dialog that starts work asks of the daemon: which projects and branches there are, what would be made of
//! my words, and making it.
//!
//! A workspace and its first session are two operations, one after the other, so that a failure in the second says
//! what the first one left there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_control_client::{SendError, StreamError};
use komrade_fleet_client::FleetClient;
use komrade_hq_shell::{Failure, NewSession, StartAnswer};
use komrade_hq_start::{NoAnswer, Outcome, Places, SessionRuns};
use komrade_review_client::{ItemText, ReadItemText, ReviewClient};
use komrade_sessions_client::{
    AgentCli, AgentToStart, Place, Session, SessionsClient, StartSession, StartSessionError,
    StartSessionWithAgent,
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
    pub(crate) review: ReviewClient,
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

    /// What a pull request or an issue says now, or why that cannot be read.
    pub(crate) async fn item_text(&self, read: ReadItemText) -> Result<ItemText, String> {
        match self.review.read_item_text(read).await {
            Ok(read) => read.map_err(|error| error.to_string()),
            Err(error) => Err(match &*error {
                // What the others say is about something that is done.
                SendError::Unanswered { .. } => "the daemon gave no answer".to_owned(),
                SendError::Unavailable { .. } => error.to_string(),
                error => not_answered(
                    error,
                    &self.socket,
                    "read the text of a pull request or an issue",
                ),
            }),
        }
    }

    /// Makes the workspace, and starts a session in it that runs `session`, or none.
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
                session: None,
            },
            (Some(runs), Some(directory)) => self.session(workspace.address, directory, runs).await,
            (Some(_), None) => Outcome::SessionNotStarted {
                workspace: workspace.address,
                directory: None,
                reason: "the daemon did not say in which directory it is".to_owned(),
            },
        }
    }

    /// Starts a session in `workspace`, which is at `directory`.
    pub(crate) async fn session(
        &self,
        workspace: WorkspaceAddress,
        directory: PathBuf,
        runs: SessionRuns,
    ) -> Outcome {
        let place = Place::Workspace {
            workspace: workspace.clone(),
        };
        let what = what_starts(&runs);
        match self.start(directory.clone(), Some(place), runs).await {
            Ok(Ok(session)) => Outcome::Made {
                workspace,
                session: Some(session.id),
            },
            Ok(Err(StartSessionError::CommandNotStarted { id, reason })) => {
                Outcome::CommandNotStarted {
                    workspace,
                    session: id,
                    reason,
                }
            }
            Ok(Err(StartSessionError::AgentNotStarted { id, reason })) => {
                Outcome::AgentNotStarted {
                    workspace,
                    session: id,
                    reason,
                }
            }
            Ok(Err(refused)) => Outcome::SessionNotStarted {
                workspace,
                directory: Some(directory),
                reason: refused.to_string(),
            },
            Err(error) => {
                let reason = not_answered(&error, &self.socket, what);
                match may_be_done(&error) {
                    true => Outcome::SessionNotAnswered { workspace, reason },
                    false => Outcome::SessionNotStarted {
                        workspace,
                        directory: Some(directory),
                        reason,
                    },
                }
            }
        }
    }

    /// Starts a session in `directory`, in the place that the directory is of.
    pub(crate) async fn in_place(&self, directory: PathBuf, runs: NewSession) -> StartAnswer {
        let runs = match runs {
            NewSession::Claude => SessionRuns::Agent {
                agent: AgentToStart {
                    cli: AgentCli::Claude,
                    model: None,
                    message: None,
                },
            },
            NewSession::Shell => SessionRuns::Shell,
        };
        let what = what_starts(&runs);
        match self.start(directory, None, runs).await {
            Ok(Ok(session)) => StartAnswer::Started(session.id),
            Ok(Err(StartSessionError::AgentNotStarted { id, reason })) => {
                StartAnswer::WithoutItsAgent {
                    session: id,
                    reason,
                }
            }
            Ok(Err(refused)) => StartAnswer::Failed(refused_with(&refused)),
            Err(error) => StartAnswer::Failed(failure(&error, &self.socket, what)),
        }
    }

    async fn start(
        &self,
        directory: PathBuf,
        place: Option<Place>,
        runs: SessionRuns,
    ) -> exn::Result<Result<Session, StartSessionError>, SendError> {
        let command = match runs {
            SessionRuns::Shell => None,
            SessionRuns::Command { command } => Some(command),
            SessionRuns::Agent { agent } => {
                let start = StartSessionWithAgent {
                    directory,
                    place,
                    name: None,
                    agent,
                };
                return self.sessions.start_session_with_agent(start).await;
            }
        };
        let start = StartSession {
            directory,
            place,
            name: None,
            prompt: None,
            command,
        };
        self.sessions.start_session(start).await
    }
}

/// What a daemon that is too old for it cannot do.
fn what_starts(runs: &SessionRuns) -> &'static str {
    match runs {
        SessionRuns::Shell | SessionRuns::Command { .. } => "start a session",
        SessionRuns::Agent { .. } => "start an agent",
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

/// What the daemon refused to do, in its words.
pub(crate) fn refused_with(refused: &impl std::fmt::Display) -> Failure {
    Failure::NotDone {
        reason: refused.to_string(),
    }
}

/// What came of asking the daemon on `socket` to do `what` when it gave no answer of its own.
pub(crate) fn failure(error: &SendError, socket: &Path, what: &str) -> Failure {
    let reason = not_answered(error, socket, what);
    match may_be_done(error) {
        true => Failure::NotKnown { reason },
        false => Failure::NotDone { reason },
    }
}

/// Whether the daemon may have done what it did not answer.
fn may_be_done(error: &SendError) -> bool {
    match error {
        SendError::Unanswered { .. } | SendError::Unreadable | SendError::Unavailable { .. } => {
            true
        }
        SendError::Unreachable
        | SendError::NotServed { .. }
        | SendError::NotRead { .. }
        | SendError::NotProven { .. } => false,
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

        let socket = Path::new("/run/daemon.sock");
        let of = |error: &SendError| failure(error, socket, "start a session");
        assert!(matches!(of(&unanswered), Failure::NotKnown { .. }));
        assert!(matches!(
            of(&SendError::Unreachable),
            Failure::NotDone { .. }
        ));
    }
}
