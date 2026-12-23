//! Archiving and removing a workspace: first with no consent, and once more with what I agreed to lose.

use komrade_machine::prelude::*;
use komrade_tmux::PopupAnswer;
use komrade_workspaces_client::{
    ArchiveWorkspace, Caller, Consent, EndWorkspaceError, Ended, NestedWork, RemoveWorkspace,
    ToGiveUp, WorkspaceAddress,
};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::stop_ask::ask_in_popup;
use crate::cmd::tmux::Here;
use crate::prompt;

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
}

/// Ends `workspace`, and asks as `when` says before anything is lost.
pub async fn end_workspace(
    daemon: &ControlPlane,
    workspace: &WorkspaceAddress,
    how: &How,
    when: WhenSomethingIsLost,
) -> Result<Outcome, CmdError> {
    let to_give_up = match send(daemon, workspace, how, Consent::default()).await? {
        Ok(ended) => return Ok(Outcome::Ended(Box::new(ended))),
        Err(EndWorkspaceError::IsClone { .. }) => return Ok(Outcome::IsClone),
        Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) => to_give_up,
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    };
    let holds = losses(&to_give_up);
    let agreed = match when {
        WhenSomethingIsLost::LoseIt => true,
        WhenSomethingIsLost::AskInTerminal => prompt::confirm(&format!(
            "The workspace `{workspace}` still holds\n{}\nIt is lost once the workspace is {}. Go on?",
            bullets(&holds),
            how.done()
        )),
        WhenSomethingIsLost::AskInPopup { here } => {
            match ask_in_popup(
                &here.terminal,
                &format!("the workspace `{workspace}`"),
                &holds,
            ) {
                Ok(PopupAnswer::Yes) => true,
                Ok(PopupAnswer::No) => false,
                Ok(PopupAnswer::NobodyToAsk) => {
                    bail!(unasked(
                        workspace,
                        how,
                        &holds,
                        "nobody is looking to answer"
                    ))
                }
                Err(error) => bail!(unasked(workspace, how, &holds, &error.to_string())),
            }
        }
        WhenSomethingIsLost::Refuse => {
            bail!(unasked(
                workspace,
                how,
                &holds,
                "there is no terminal to ask in"
            ))
        }
    };
    if !agreed {
        return Ok(Outcome::Spared);
    }
    match send(daemon, workspace, how, consent_to(&to_give_up)).await? {
        Ok(ended) => Ok(Outcome::Ended(Box::new(ended))),
        Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) => {
            bail!(CmdError::failed(format!(
                "The workspace `{workspace}` is not {}: something else turned up meanwhile. It holds\n{}",
                how.done(),
                bullets(&losses(&to_give_up))
            )))
        }
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
}

async fn send(
    daemon: &ControlPlane,
    workspace: &WorkspaceAddress,
    how: &How,
    consent: Consent,
) -> Result<std::result::Result<Ended, EndWorkspaceError>, CmdError> {
    let workspace = workspace.clone();
    let workspaces = daemon.workspaces();
    let sent = match how {
        How::Archive { caller } => {
            let archive = ArchiveWorkspace {
                workspace,
                consent,
                caller: caller.clone(),
            };
            workspaces.archive_workspace(archive).await
        }
        How::Remove { caller } => {
            let remove = RemoveWorkspace {
                workspace,
                consent,
                caller: caller.clone(),
            };
            workspaces.remove_workspace(remove).await
        }
    };
    sent.map_err(|error| daemon.unsent(&error).into())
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

/// The consent that covers each path of `to_give_up`, and nothing else.
fn consent_to(to_give_up: &ToGiveUp) -> Consent {
    let ToGiveUp {
        work,
        nested,
        worktrees,
        not_read,
        not_found,
    } = to_give_up;
    let lose_work = work
        .iter()
        .map(|it| &it.path)
        .chain(nested.iter().map(|it| &it.path))
        .chain(worktrees)
        .chain(not_read.iter().map(|it| &it.path));
    Consent {
        lose_work: lose_work.cloned().collect(),
        forget: not_found.iter().map(|it| it.path.clone()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use komrade_workspaces_client::{NestedRepository, Unknown, WorkToLose};

    use super::*;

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
            consent_to(&to_give_up),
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
