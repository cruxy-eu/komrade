//! What the picker asks of the daemon, sent, with what the daemon says to it.

use std::fmt::Display;
use std::ops::Deref;

use komrade_control_client::SendError;
use komrade_picker::{Answer, Request};
use komrade_sessions_client::{ReadTerminal, TerminalName};

use crate::cmd::local_daemon::ControlPlane;

/// Sends `request`, and waits for its answer.
pub async fn carry_out(daemon: &ControlPlane, request: Request) -> Answer {
    let not_given = |error: &SendError| Answer::NotGiven {
        reason: daemon.unsent(error).to_string(),
    };
    match request {
        Request::Clean(clean) => {
            let sent = daemon
                .patient_workspaces()
                .clean_build_directories(clean)
                .await;
            sent.map_or_else(
                |error| not_given(&error),
                |answer| Answer::Cleaned(in_words(answer)),
            )
        }
        Request::RemoveWorktree(remove) => {
            let sent = daemon.patient_workspaces().remove_worktree(remove).await;
            sent.map_or_else(|error| not_given(&error), Answer::Removed)
        }
        Request::RemoveClone(remove) => {
            let sent = daemon.patient_workspaces().remove_clone(remove).await;
            sent.map_or_else(|error| not_given(&error), Answer::Removed)
        }
        Request::EndSession(end) => {
            let sent = daemon.sessions().end_session(end).await;
            sent.map_or_else(
                |error| not_given(error.deref()),
                |answer| Answer::Ended(answer.map(drop)),
            )
        }
        Request::EndSessionWithWorktree(end) => {
            let sent = daemon
                .patient_sessions()
                .end_session_with_worktree(end)
                .await;
            sent.map_or_else(
                |error| not_given(error.deref()),
                |answer| Answer::Ended(answer.map(drop)),
            )
        }
        Request::CheckPullRequests(check) => {
            let sent = daemon.review().check_pull_requests(check).await;
            sent.map_or_else(
                |error| Answer::NotGiven {
                    reason: daemon.unread_answer(&error).to_string(),
                },
                |answer| Answer::PullRequestsChecked(in_words(answer)),
            )
        }
    }
}

/// What the tmux session `terminal` shows now. `None` when that cannot be read.
pub async fn preview(daemon: &ControlPlane, terminal: &str) -> Option<String> {
    let terminal = TerminalName::new(terminal).ok()?;
    let sessions = daemon.sessions();
    let read = sessions.read_terminal(ReadTerminal { terminal }).await;
    let screen = read.ok()?.ok()?;
    Some(screen.text)
}

fn in_words<T>(answer: Result<T, impl Display>) -> Result<T, String> {
    answer.map_err(|refused| refused.to_string())
}
