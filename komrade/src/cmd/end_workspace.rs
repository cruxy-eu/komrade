//! Archiving and removing a workspace: first with no consent, and once more with what I agreed to lose and to cut off.
//! The daemon says what that is.

use komrade_control_client::SendError;
use komrade_kernel::SessionId;
use komrade_machine::prelude::*;
use komrade_tmux::PopupAnswer;
use komrade_workspaces_client::{
    ArchiveWorkspace, Caller, Consent, EndWorkspaceError, Ended, LeftBehind, NestedWork,
    RemoveWorkspace, SessionThere, ToGiveUp, WorkspaceAddress,
};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::stop_ask::{Held, NOT_ANSWERED, ask_in_popup};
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
    /// The same, from `session` in it, which is to stop: whether its agent works is no question.
    Stop { caller: Caller, session: SessionId },
}

impl How {
    /// As in "is not removed".
    pub fn done(&self) -> &'static str {
        match self {
            Self::Archive { .. } => "archived",
            Self::Remove { .. } | Self::Stop { .. } => "removed",
        }
    }

    /// The session that is to end whatever its agent does.
    fn stops(&self) -> Option<&SessionId> {
        match self {
            Self::Stop { session, .. } => Some(session),
            Self::Archive { .. } | Self::Remove { .. } => None,
        }
    }
}

/// What to do when the workspace holds what would be lost, or an agent that works.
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

/// Ends `workspace`, and asks as `when` says before anything is lost or cut off: again when it holds more by the time I
/// agreed.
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
            if !is_agreed(workspace, how, &when, &held(&to_give_up))? {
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
            held(&to_give_up).listed()
        ))),
    }
}

/// Whether I agree that what the workspace `holds` goes with it.
fn is_agreed(
    workspace: &WorkspaceAddress,
    how: &How,
    when: &WhenSomethingIsLost,
    holds: &Held,
) -> Result<bool, CmdError> {
    let why_not = match when {
        WhenSomethingIsLost::LoseIt => return Ok(true),
        WhenSomethingIsLost::AskInTerminal => {
            return Ok(prompt::confirm(&format!(
                "The workspace `{workspace}` still holds\n{}\n{}\nIs it to be {}?",
                holds.listed(),
                holds.what_goes(),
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
    mut consent: Consent,
) -> Result<Said, CmdError> {
    consent.end_sessions.extend(how.stops().cloned());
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
        How::Remove { .. } | How::Stop { .. } => {
            let caller = match how {
                How::Stop { caller, .. } => Some(caller.clone()),
                How::Archive { caller } | How::Remove { caller } => caller.clone(),
            };
            let remove = RemoveWorkspace {
                workspace: of,
                consent,
                caller,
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
        Err(EndWorkspaceError::ConsentNeeded { mut to_give_up, .. }) => {
            let is_asked_about = |it: &SessionThere| Some(&it.id) != how.stops();
            to_give_up.working.retain(is_asked_about);
            to_give_up.may_work.retain(is_asked_about);
            Ok(Said::Holds(to_give_up))
        }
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

fn unasked(workspace: &WorkspaceAddress, how: &How, holds: &Held, why: &str) -> CmdError {
    let ask = match how {
        How::Archive { .. } => {
            format!(
                "Run `komrade workspace archive {workspace}` in a terminal, where you are asked."
            )
        }
        How::Remove { .. } | How::Stop { .. } => format!(
            "Run `komrade workspace rm {workspace}` in a terminal, where you are asked. `--force` asks nothing, and \
             all of this is lost."
        ),
    };
    CmdError::failed(format!(
        "The workspace `{workspace}` is not {}, because it holds\n{}\nand {why}. {ask}",
        how.done(),
        holds.listed()
    ))
}

/// Each thing that `to_give_up` names, in words.
fn held(to_give_up: &ToGiveUp) -> Held {
    let ToGiveUp {
        work,
        nested,
        worktrees,
        not_read,
        not_found,
        working,
        may_work,
    } = to_give_up;
    let working = working.iter();
    let working = working.map(|it| format!("an agent that works, in `{}`", it.terminal));
    let may_work = may_work.iter();
    let may_work =
        may_work.map(|it| format!("a session where an agent may be working, `{}`", it.terminal));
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
    let work = work.iter().map(ToString::to_string);
    let lost = work.chain(nested).chain(worktrees);
    Held {
        agents: working.chain(may_work).collect(),
        work: lost.chain(not_read).chain(not_found).collect(),
    }
}

#[cfg(test)]
mod tests {
    use komrade_sessions_client::Place;
    use komrade_workspaces_client::{NestedRepository, Unknown, WorkToLose};

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, at, soon};
    use crate::cmd::scripted_daemon::{ScriptedDaemon, session_in};
    use crate::cmd::workspace_list::tests::workspace;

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

    fn holding(uncommitted: usize, unpushed: usize) -> ToGiveUp {
        ToGiveUp {
            work: vec![WorkToLose {
                path: "/git/kp/authz".into(),
                uncommitted,
                unpushed,
                only_tagged: 0,
                merged: None,
            }],
            ..ToGiveUp::default()
        }
    }

    fn there(id: &str) -> SessionThere {
        SessionThere {
            id: id.into(),
            terminal: format!("kp/authz/{id}"),
        }
    }

    fn with_agents(working: &[&str], may_work: &[&str]) -> ToGiveUp {
        let each = |ids: &[&str]| ids.iter().map(|id| there(id)).collect();
        ToGiveUp {
            working: each(working),
            may_work: each(may_work),
            ..ToGiveUp::default()
        }
    }

    /// The end of `kp/authz` as `how` says, by a daemon that says once what it `needs`, and ends it when asked again.
    async fn ending(
        how: How,
        when: WhenSomethingIsLost,
        needs: ToGiveUp,
    ) -> (Result<Outcome, CmdError>, Vec<String>) {
        let needed = EndWorkspaceError::ConsentNeeded {
            workspace: "kp/authz".parse().unwrap(),
            to_give_up: Box::new(needs),
        };
        let ended = Ended {
            workspace: workspace("kp/authz"),
            nothing_at: Vec::new(),
            merged: Vec::new(),
            left: None,
        };
        let answers = [Err(needed), Ok(ended)];
        let daemon = ScriptedDaemon::start(session_in(Place::Free), [], answers);
        let authz = "kp/authz".parse().unwrap();
        let ended = soon(end_workspace(&daemon.plane, &authz, &how, when)).await;
        (ended, daemon.asked())
    }

    #[tokio::test]
    async fn where_nobody_can_be_asked_nothing_is_agreed_to_and_the_refusal_names_a_terminal() {
        let both = || ToGiveUp {
            working: vec![there("claude")],
            ..holding(2, 0)
        };
        let refuse = || WhenSomethingIsLost::Refuse;

        let (archived, asked_to_archive) =
            ending(How::Archive { caller: None }, refuse(), both()).await;
        let (removed, asked_to_remove) =
            ending(How::Remove { caller: None }, refuse(), both()).await;

        let archived = archived.unwrap_err().to_string();
        let removed = removed.unwrap_err().to_string();
        assert_eq!(asked_to_archive, ["archive `kp/authz`"]);
        assert_eq!(asked_to_remove, ["remove `kp/authz`"]);
        for said in [&archived, &removed] {
            assert!(
                said.contains("an agent that works, in `kp/authz/claude`"),
                "{said}"
            );
            assert!(said.contains("2 files not committed"), "{said}");
        }
        assert!(
            archived.contains("`komrade workspace archive kp/authz` in a terminal"),
            "{archived}"
        );
        assert!(!archived.contains("--force"), "{archived}");
        assert!(
            removed.contains("`komrade workspace rm kp/authz` in a terminal"),
            "{removed}"
        );
        assert!(
            removed.contains("`--force` asks nothing, and all of this is lost"),
            "{removed}"
        );
    }

    #[tokio::test]
    async fn a_forced_removal_agrees_to_the_sessions_and_the_work_that_it_was_told_of() {
        let both = ToGiveUp {
            working: vec![there("claude")],
            ..holding(2, 0)
        };

        let (outcome, asked) = ending(
            How::Remove { caller: None },
            WhenSomethingIsLost::LoseIt,
            both,
        )
        .await;

        assert!(matches!(outcome, Ok(Outcome::Ended(_))), "{outcome:?}");
        assert_eq!(
            asked,
            [
                "remove `kp/authz`",
                "remove `kp/authz`, ending `claude`, losing `/git/kp/authz`"
            ]
        );
    }

    #[tokio::test]
    async fn stopping_my_own_session_is_no_question_and_the_agents_next_to_it_are() {
        let how = How::Stop {
            caller: Here::in_terminal("claude").of_workspaces(),
            session: "claude".into(),
        };
        let working = with_agents(&["claude", "docs"], &[]);

        let (refused, asked) = ending(how, WhenSomethingIsLost::Refuse, working).await;

        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("kp/authz/docs"), "{refused}");
        assert!(!refused.contains("kp/authz/claude"), "{refused}");
        assert_eq!(asked, ["remove `kp/authz`, ending `claude`"]);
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
            working: vec![there("claude")],
            may_work: vec![there("docs")],
        };

        assert_eq!(
            held(&to_give_up).agents,
            [
                "an agent that works, in `kp/authz/claude`",
                "a session where an agent may be working, `kp/authz/docs`",
            ]
        );
        assert_eq!(
            held(&to_give_up).work,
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
                end_sessions: ["claude", "docs"].map(Into::into).into(),
            }
        );
    }
}
