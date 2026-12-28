//! Archiving and removing a workspace: first with no consent, and once more with what I agreed to lose.

use komrade_control_client::SendError;
use komrade_machine::prelude::*;
use komrade_tmux::PopupAnswer;
use komrade_workspaces_client::{
    ArchiveWorkspace, Caller, Consent, EndWorkspaceError, Ended, LeftBehind, NestedWork,
    RemoveWorkspace, ToGiveUp, WorkspaceAddress,
};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::stop_ask::{NOT_ANSWERED, WHAT_GOES, ask_in_popup};
use crate::cmd::tmux::Here;
use crate::prompt;

/// That the directory of a workspace which ended stays, and why.
pub fn directory_stays(left: &LeftBehind) -> String {
    format!(
        "The directory `{}` stays: {}.",
        left.path.display(),
        left.reason
    )
}

/// What becomes of the workspace.
#[derive(Debug, Clone)]
pub enum How {
    /// Its worktrees go, and its branches and its record stay. The session that `caller` is in ends last.
    Archive { caller: Option<Caller> },
    /// Its record goes too.
    Remove { caller: Option<Caller> },
}

impl How {
    /// As in "is not removed".
    pub fn done(&self) -> &'static str {
        match self {
            Self::Archive { .. } => "archived",
            Self::Remove { .. } => "removed",
        }
    }
}

/// What to do when the workspace holds what would be lost.
#[derive(Debug, Clone)]
pub enum WhenSomethingIsLost {
    /// Ask here, in this terminal.
    AskInTerminal,
    /// Ask in a tmux popup over the session that this runs in.
    AskInPopup { here: Here },
    /// Nobody can be asked.
    Refuse,
    /// Agree to what the daemon just said, without asking.
    LoseIt,
}

/// How the end of a workspace went.
#[derive(Debug)]
pub enum Outcome {
    Ended(Box<Ended>),
    /// I did not agree, and nothing of it went.
    Spared,
    /// It is the clone itself, which stays with every branch in it.
    IsClone,
    /// The daemon does not know it, or does not know its workspaces: this says why.
    NotKnown {
        reason: String,
    },
}

/// Ends `workspace`, and asks as `when` says before anything is lost: again when it holds more by the time I agreed.
pub async fn end_workspace(
    daemon: &ControlPlane,
    workspace: &WorkspaceAddress,
    how: &How,
    when: WhenSomethingIsLost,
) -> Result<Outcome, CmdError> {
    let mut to_give_up = match send(daemon, workspace, how, Consent::default()).await? {
        Said::Is(outcome) => return Ok(outcome),
        Said::Holds(to_give_up) => to_give_up,
    };
    if !matches!(when, WhenSomethingIsLost::LoseIt) {
        loop {
            if !is_agreed(workspace, how, &when, &losses(&to_give_up))? {
                return Ok(Outcome::Spared);
            }
            // Consent names paths and not what is there, so what came while I read the question is looked for first.
            match send(daemon, workspace, how, Consent::default()).await? {
                Said::Is(outcome) => return Ok(outcome),
                Said::Holds(now) if to_give_up.covers(&now) => break,
                Said::Holds(now) => to_give_up = now,
            }
        }
    }
    match send(daemon, workspace, how, to_give_up.consent()).await? {
        Said::Is(outcome) => Ok(outcome),
        Said::Holds(to_give_up) => bail!(CmdError::failed(format!(
            "The workspace `{workspace}` is not {}: something else turned up meanwhile. It holds\n{}",
            how.done(),
            bullets(&losses(&to_give_up))
        ))),
    }
}

/// Whether I agree to lose what the workspace `holds`.
fn is_agreed(
    workspace: &WorkspaceAddress,
    how: &How,
    when: &WhenSomethingIsLost,
    holds: &[String],
) -> Result<bool, CmdError> {
    let why_not = match when {
        WhenSomethingIsLost::LoseIt => return Ok(true),
        WhenSomethingIsLost::AskInTerminal => {
            return Ok(prompt::confirm(&format!(
                "The workspace `{workspace}` still holds\n{}\n{WHAT_GOES}\nIs it to be {}?",
                bullets(holds),
                how.done()
            )));
        }
        WhenSomethingIsLost::AskInPopup { here } => {
            let what = format!("the workspace `{workspace}`");
            match ask_in_popup(&here.terminal, &what, holds) {
                Ok(PopupAnswer::Yes) => return Ok(true),
                Ok(PopupAnswer::No) => return Ok(false),
                Ok(PopupAnswer::NobodyToAsk) => "nobody is looking to answer".to_owned(),
                Ok(PopupAnswer::NotAnswered) => NOT_ANSWERED.to_owned(),
                Err(error) => error.to_string(),
            }
        }
        WhenSomethingIsLost::Refuse => "there is no terminal to ask in".to_owned(),
    };
    bail!(unasked(workspace, how, holds, &why_not))
}

/// What the daemon said to a request to end a workspace.
enum Said {
    Is(Outcome),
    /// It ends once I agree to give this up.
    Holds(Box<ToGiveUp>),
}

async fn send(
    daemon: &ControlPlane,
    workspace: &WorkspaceAddress,
    how: &How,
    consent: Consent,
) -> Result<Said, CmdError> {
    let of = workspace.clone();
    let workspaces = daemon.patient_workspaces();
    let sent = match how {
        How::Archive { caller } => {
            let archive = ArchiveWorkspace {
                workspace: of,
                consent,
                caller: caller.clone(),
            };
            workspaces.archive_workspace(archive).await
        }
        How::Remove { caller } => {
            let remove = RemoveWorkspace {
                workspace: of,
                consent,
                caller: caller.clone(),
            };
            workspaces.remove_workspace(remove).await
        }
    };
    let answer = match sent {
        Ok(answer) => answer,
        Err(error) => {
            let said = daemon.unsent(&error);
            return match error {
                SendError::Unavailable { .. } | SendError::NotServed { .. } => {
                    Ok(Said::Is(Outcome::NotKnown {
                        reason: said.to_string(),
                    }))
                }
                _ => Err(said.into()),
            };
        }
    };
    match answer {
        Ok(ended) => Ok(Said::Is(Outcome::Ended(Box::new(ended)))),
        Err(EndWorkspaceError::IsClone { .. }) => Ok(Said::Is(Outcome::IsClone)),
        Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) => Ok(Said::Holds(to_give_up)),
        Err(
            unknown @ (EndWorkspaceError::UnknownWorkspace { .. }
            | EndWorkspaceError::NotLoaded { .. }
            | EndWorkspaceError::Unavailable { .. }
            | EndWorkspaceError::Unreadable { .. }
            | EndWorkspaceError::OnOtherMachine { .. }
            | EndWorkspaceError::NoDirectory { .. }),
        ) => Ok(Said::Is(Outcome::NotKnown {
            reason: format!("The workspace is not {}: {unknown}.", how.done()),
        })),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
}

fn unasked(workspace: &WorkspaceAddress, how: &How, holds: &[String], why: &str) -> CmdError {
    let lose_it = match how {
        How::Archive { .. } => "Ask again from a terminal.",
        How::Remove { .. } => "Use `--force` if it may go.",
    };
    CmdError::failed(format!(
        "The workspace `{workspace}` is not {}, because it holds\n{}\nand {why}. {lose_it}",
        how.done(),
        bullets(holds)
    ))
}

/// `lines` as a list.
pub fn bullets(lines: &[String]) -> String {
    let lines: Vec<_> = lines.iter().map(|line| format!("  · {line}")).collect();
    lines.join("\n")
}

/// Each thing that `to_give_up` names, in words.
fn losses(to_give_up: &ToGiveUp) -> Vec<String> {
    let ToGiveUp {
        work,
        nested,
        worktrees,
        not_read,
        not_found,
    } = to_give_up;
    let nested = nested.iter().map(|nested| {
        let path = nested.path.display();
        match &nested.work {
            NestedWork::Read {
                uncommitted,
                unpushed,
                only_tagged,
            } => format!(
                "another repository, `{path}`, with {uncommitted} files not committed, {unpushed} commits on no \
                 remote and {only_tagged} that only a tag holds"
            ),
            NestedWork::NotRead { not_read } => {
                format!("another repository, `{path}`, which cannot be read: {not_read}")
            }
        }
    });
    let worktrees = worktrees
        .iter()
        .map(|path| format!("the clone of the worktree `{}`", path.display()));
    let not_read = not_read.iter().map(|it| {
        format!(
            "what cannot be read in `{}`: {}",
            it.path.display(),
            it.reason
        )
    });
    let not_found = not_found.iter().map(|it| {
        format!(
            "a worktree that was not found and would be forgotten, `{}`: {}",
            it.path.display(),
            it.reason
        )
    });
    work.iter()
        .map(ToString::to_string)
        .chain(nested)
        .chain(worktrees)
        .chain(not_read)
        .chain(not_found)
        .collect()
}

#[cfg(test)]
mod tests {
    use komrade_workspaces_client::{NestedRepository, Unknown, WorkToLose};

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, at, soon};

    #[test]
    fn a_directory_that_stays_is_named_with_what_is_in_it() {
        let left = LeftBehind {
            path: "/git/kp/links".into(),
            reason: "it holds `notes` and `spike`".into(),
        };
        assert_eq!(
            directory_stays(&left),
            "The directory `/git/kp/links` stays: it holds `notes` and `spike`."
        );
    }

    #[tokio::test]
    async fn a_daemon_whose_workspaces_are_not_there_does_not_know_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _server = OlderDaemon::default().listen(&socket);
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let workspace = "kp/authz".parse().unwrap();

        let how = How::Remove { caller: None };
        let ending = end_workspace(&daemon, &workspace, &how, WhenSomethingIsLost::LoseIt);
        let ended = soon(ending).await;

        assert!(matches!(ended, Ok(Outcome::NotKnown { .. })), "{ended:?}");
    }

    #[test]
    fn everything_that_would_be_lost_is_said_and_nothing_else_is_agreed_to() {
        let unknown = |path: &str, reason: &str| Unknown {
            path: path.into(),
            reason: reason.into(),
        };
        let to_give_up = ToGiveUp {
            work: vec![WorkToLose {
                path: "/git/kp/authz".into(),
                uncommitted: 2,
                unpushed: 1,
                only_tagged: 0,
                merged: None,
            }],
            nested: vec![NestedRepository {
                path: "/git/kp/authz/vendor".into(),
                work: NestedWork::NotRead {
                    not_read: "denied".into(),
                },
            }],
            worktrees: vec!["/git/elsewhere".into()],
            not_read: vec![unknown("/git/kp/authz/docs", "its clone is gone")],
            not_found: vec![unknown("/git/kp/authz/web", "the disk is missing")],
        };

        assert_eq!(
            losses(&to_give_up),
            [
                "`/git/kp/authz` has 2 files not committed and 1 commits on no remote",
                "another repository, `/git/kp/authz/vendor`, which cannot be read: denied",
                "the clone of the worktree `/git/elsewhere`",
                "what cannot be read in `/git/kp/authz/docs`: its clone is gone",
                "a worktree that was not found and would be forgotten, `/git/kp/authz/web`: the disk is missing",
            ]
        );
        assert_eq!(
            to_give_up.consent(),
            Consent {
                lose_work: [
                    "/git/kp/authz",
                    "/git/kp/authz/vendor",
                    "/git/elsewhere",
                    "/git/kp/authz/docs",
                ]
                .map(Into::into)
                .into(),
                forget: ["/git/kp/authz/web"].map(Into::into).into(),
            }
        );
    }
}
