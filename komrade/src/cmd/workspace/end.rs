//! Archiving and removing a workspace: first with no consent, and once more with what I agreed to lose and to cut off.
//! The daemon says what that is.

use std::path::Path;

use komrade_control_client::SendError;
use komrade_kernel::SessionId;
use komrade_machine::prelude::*;
use komrade_session::{QuestionAnswer, Seat, TerminalName};
use komrade_workspaces_client::{
    ArchiveWorkspace, Caller, Consent, EndWorkspaceError, Ended, LeftBehind, NestedWork,
    RemoveWorkspace, SessionThere, ToGiveUp, WorkspaceAddress,
};

use crate::cmd::stop::ask::{Begun, Held, NOT_ANSWERED, ask_in_popup};
use crate::error::CmdError;
use crate::local_daemon::ControlPlane;
use crate::prompt::Agree;

/// That the directory of a workspace which ended stays, and why.
pub fn directory_stays(left: &LeftBehind) -> String {
    format!(
        "The directory `{}` stays: {}.",
        left.path.display(),
        left.reason
    )
}

/// That the files of a worktree which lost its `.git` stay at `path`.
pub fn files_stay(path: &Path) -> String {
    format!(
        "The files at `{}` stay: their `.git` was gone.",
        path.display()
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

/// How I am asked whether what the workspace holds may go with it: work, and agents that work.
pub enum HowIAmAsked<'a, S> {
    /// In the terminal that this runs in.
    InTerminal { agree: Agree<'a> },
    /// In a popup at `seat`, over the terminal that this runs in.
    InPopup { seat: &'a S, over: TerminalName },
    /// Nobody can be asked, so it is refused.
    NobodyIsThere,
    /// I am not: I agree to whatever the daemon just said.
    NotAtAll,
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

/// Ends `workspace`, and asks as `asked` says before anything is lost or cut off: again when it holds more by the time I
/// agreed.
pub async fn end_workspace(
    daemon: &ControlPlane,
    workspace: &WorkspaceAddress,
    how: &How,
    asked: HowIAmAsked<'_, impl Seat>,
) -> Result<Outcome, CmdError> {
    let (mut to_give_up, mut begun) = match send(daemon, workspace, how, Consent::default()).await?
    {
        Said::Is(outcome) => return Ok(outcome),
        Said::Holds { to_give_up, begun } => (to_give_up, begun),
    };
    if !matches!(asked, HowIAmAsked::NotAtAll) {
        loop {
            if !is_agreed(workspace, how, &asked, &held(&to_give_up, begun)).await? {
                return Ok(Outcome::Spared);
            }
            // Consent names paths and not what is there, so what came while I read the question is looked for first.
            match send(daemon, workspace, how, Consent::default()).await? {
                Said::Is(outcome) => return Ok(outcome),
                Said::Holds {
                    to_give_up: now, ..
                } if to_give_up.covers(&now) => break,
                Said::Holds {
                    to_give_up: now,
                    begun: now_begun,
                } => (to_give_up, begun) = (now, now_begun),
            }
        }
    }
    match send(daemon, workspace, how, to_give_up.consent()).await? {
        Said::Is(outcome) => Ok(outcome),
        Said::Holds { to_give_up, begun } => bail!(CmdError::failed(format!(
            "The workspace `{workspace}` is not {}: something else turned up meanwhile. It holds\n{}{}",
            how.done(),
            held(&to_give_up, begun).listed(),
            and_goes_on(begun)
        ))),
    }
}

/// Whether I agree that what the workspace `holds` goes with it.
async fn is_agreed(
    workspace: &WorkspaceAddress,
    how: &How,
    asked: &HowIAmAsked<'_, impl Seat>,
    holds: &Held,
) -> Result<bool, CmdError> {
    let why_not = match asked {
        HowIAmAsked::NotAtAll => return Ok(true),
        HowIAmAsked::InTerminal { agree } => {
            return Ok(agree(&format!(
                "The workspace `{workspace}` still holds\n{}\n{}\nIs it to be {}?",
                holds.listed(),
                holds.what_goes(),
                how.done()
            )));
        }
        HowIAmAsked::InPopup { seat, over } => {
            let what = format!("the workspace `{workspace}`");
            match ask_in_popup(*seat, over, &what, holds).await {
                Ok(QuestionAnswer::Yes) => return Ok(true),
                Ok(QuestionAnswer::No) => return Ok(false),
                Ok(QuestionAnswer::NobodyToAsk) => "nobody is looking to answer".to_owned(),
                Ok(QuestionAnswer::NotAnswered) => NOT_ANSWERED.to_owned(),
                Err(error) => error.to_string(),
            }
        }
        HowIAmAsked::NobodyIsThere => "there is no terminal to ask in".to_owned(),
    };
    bail!(unasked(workspace, how, holds, &why_not))
}

/// What the daemon said to a request to end a workspace.
enum Said {
    Is(Outcome),
    /// It ends once I agree to give this up.
    Holds {
        to_give_up: Box<ToGiveUp>,
        /// An earlier end that is not finished.
        begun: Option<Begun>,
    },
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
        Err(EndWorkspaceError::ConsentNeeded {
            mut to_give_up,
            unfinished,
            ..
        }) => {
            let is_asked_about = |it: &SessionThere| Some(&it.id) != how.stops();
            to_give_up.working.retain(is_asked_about);
            to_give_up.may_work.retain(is_asked_about);
            Ok(Said::Holds {
                to_give_up,
                begun: unfinished.map(Begun::from),
            })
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
        How::Remove { .. } | How::Stop { .. } => {
            let lost = match holds.work.is_empty() {
                true => "",
                false => ", and all of this is lost",
            };
            format!(
                "Run `komrade workspace rm {workspace}` in a terminal, where you are asked. `--force` asks \
                 nothing{lost}."
            )
        }
    };
    CmdError::failed(format!(
        "The workspace `{workspace}` is not {}, because it holds\n{}\nand {why}. {ask}{}",
        how.done(),
        holds.listed(),
        and_goes_on(holds.begun)
    ))
}

/// That an earlier end goes on, as the last lines of a refusal.
fn and_goes_on(begun: Option<Begun>) -> String {
    begun.map_or_else(String::new, |begun| format!("\n{}", begun.goes_on()))
}

/// Each thing that `to_give_up` names, in words, of a workspace whose end was `begun` before or was not.
fn held(to_give_up: &ToGiveUp, begun: Option<Begun>) -> Held {
    let ToGiveUp {
        work,
        nested,
        worktrees,
        not_read,
        not_found,
        without_git,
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
            NestedWork::Folder { folder_of } => format!(
                "the files in `{path}`, a folder of the workspace `{folder_of}` that is no git repository, so Komrade \
                 cannot tell what is in them"
            ),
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
    let stay = without_git.iter().map(|path| {
        format!(
            "files at `{}` whose `.git` is gone, so Komrade cannot tell what is in them",
            path.display()
        )
    });
    let work = work.iter().map(ToString::to_string);
    let lost = work.chain(nested).chain(worktrees);
    Held {
        agents: working.chain(may_work).collect(),
        work: lost.chain(not_read).chain(not_found).collect(),
        stay: stay.collect(),
        begun,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use komrade_session::MemorySeat;
    use komrade_sessions_client::Place;
    use komrade_workspaces_client::{NestedRepository, UnfinishedEnd, Unknown, WorkToLose};

    use super::*;
    use crate::caller::Caller;
    use crate::cmd::workspace::list::tests::workspace;
    use crate::local_daemon::fake::{FakeDaemon, session_in};
    use crate::local_daemon::tests::{OlderDaemon, at, soon};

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
        how_asked: HowIAmAsked<'_, MemorySeat>,
        needs: ToGiveUp,
    ) -> (Result<Outcome, CmdError>, Vec<String>) {
        let needed = EndWorkspaceError::ConsentNeeded {
            workspace: "kp/authz".parse().unwrap(),
            to_give_up: Box::new(needs),
            unfinished: None,
        };
        let ended = Ended {
            workspace: workspace("kp/authz"),
            nothing_at: Vec::new(),
            files_at: Vec::new(),
            merged: Vec::new(),
            left: None,
        };
        let answers = [Err(needed), Ok(ended)];
        let daemon = FakeDaemon::start(session_in(Place::Free), [], answers);
        let authz = "kp/authz".parse().unwrap();
        let ended = soon(end_workspace(&daemon.plane, &authz, &how, how_asked)).await;
        (ended, daemon.asked())
    }

    /// What an archiving of `kp/authz` comes to that the daemon refuses as `refused` says.
    async fn refused(refused: EndWorkspaceError, asked: HowIAmAsked<'_, MemorySeat>) -> String {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], [Err(refused)]);
        let authz = "kp/authz".parse().unwrap();
        let how = How::Archive { caller: None };
        match soon(end_workspace(&daemon.plane, &authz, &how, asked)).await {
            Err(error) => error.to_string(),
            Ok(outcome) => format!("{outcome:?}"),
        }
    }

    #[tokio::test]
    async fn whoever_is_asked_in_a_popup_ends_the_workspace_only_with_a_yes() {
        let once = vec!["archive `kp/authz`"];
        for (answer, said) in [
            (QuestionAnswer::Yes, "Ended"),
            (QuestionAnswer::No, "Spared"),
            (
                QuestionAnswer::NobodyToAsk,
                "and nobody is looking to answer. Run `komrade workspace archive kp/authz` in a terminal, where you are \
                 asked.",
            ),
            (
                QuestionAnswer::NotAnswered,
                "and the question in the tmux popup got no answer: another popup may be open. Run `komrade workspace \
                 archive kp/authz` in a terminal, where you are asked.",
            ),
        ] {
            let over = TerminalName::new("kp/login/claude");
            let seat = MemorySeat::in_terminal(over.clone()).answering(answer);
            let popup = HowIAmAsked::InPopup { seat: &seat, over };

            let how = How::Archive { caller: None };
            let (outcome, asked) = ending(how, popup, holding(2, 0)).await;

            let outcome = match outcome {
                Ok(outcome) => format!("{outcome:?}"),
                Err(error) => error.to_string(),
            };
            match answer {
                QuestionAnswer::Yes => assert!(outcome.starts_with(said), "{outcome}"),
                _ => {
                    assert!(outcome.ends_with(said), "{answer:?}: {outcome}");
                    assert_eq!(asked, once, "{answer:?}");
                }
            }
            assert_eq!(seat.calls().len(), 1);
        }
    }

    #[tokio::test]
    async fn an_earlier_end_that_a_no_does_not_call_off_is_in_the_question_and_in_the_refusal() {
        let needed = || EndWorkspaceError::ConsentNeeded {
            workspace: "kp/authz".parse().unwrap(),
            to_give_up: Box::new(with_agents(&["claude"], &[])),
            unfinished: Some(UnfinishedEnd::Removing),
        };
        let questions = RefCell::new(Vec::new());
        let agree = |question: &str| {
            questions.borrow_mut().push(question.to_owned());
            false
        };

        let spared = refused(needed(), HowIAmAsked::InTerminal { agree: &agree }).await;
        let unasked = refused(needed(), HowIAmAsked::NobodyIsThere).await;

        let goes_on = Begun::Removing.goes_on();
        let questions = questions.into_inner();
        assert_eq!(spared, "Spared");
        assert_eq!(questions.len(), 1);
        assert!(questions[0].contains(goes_on), "{questions:?}");
        assert!(unasked.ends_with(goes_on), "{unasked}");
    }

    #[tokio::test]
    async fn an_end_that_stays_begun_is_said_whole() {
        let reason = "what runs there did not end within 30s. Asking again goes on with the end, and so does the next \
                      start of the daemon, unless work would be lost or an agent works";
        let not_ended = EndWorkspaceError::NotEnded {
            workspace: "kp/authz".parse().unwrap(),
            reason: reason.into(),
            worktrees: Vec::new(),
        };

        let said = refused(not_ended, HowIAmAsked::NobodyIsThere).await;

        assert!(said.ends_with(reason), "{said}");
    }

    #[tokio::test]
    async fn where_nobody_can_be_asked_nothing_is_agreed_to_and_the_refusal_names_a_terminal() {
        let both = || ToGiveUp {
            working: vec![there("claude")],
            ..holding(2, 0)
        };
        let refuse = || HowIAmAsked::NobodyIsThere;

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

        let (outcome, asked) =
            ending(How::Remove { caller: None }, HowIAmAsked::NotAtAll, both).await;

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
            caller: Caller::in_terminal("claude").of_workspaces(),
            session: "claude".into(),
        };
        let working = with_agents(&["claude", "docs"], &[]);

        let (refused, asked) = ending(how, HowIAmAsked::NobodyIsThere, working).await;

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
        let asked = HowIAmAsked::<MemorySeat>::NotAtAll;
        let ending = end_workspace(&daemon, &workspace, &how, asked);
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
            without_git: vec!["/git/kp/authz/tools".into()],
            working: vec![there("claude")],
            may_work: vec![there("docs")],
        };

        assert_eq!(
            held(&to_give_up, None).agents,
            [
                "an agent that works, in `kp/authz/claude`",
                "a session where an agent may be working, `kp/authz/docs`",
            ]
        );
        assert_eq!(
            held(&to_give_up, None).work,
            [
                "`/git/kp/authz` has 2 files not committed and 1 commits on no remote",
                "another repository, `/git/kp/authz/vendor`, which cannot be read: denied",
                "the clone of the worktree `/git/elsewhere`",
                "what cannot be read in `/git/kp/authz/docs`: its clone is gone",
                "a worktree that was not found and would be forgotten, `/git/kp/authz/web`: the disk is missing",
            ]
        );
        assert_eq!(
            held(&to_give_up, None).stay,
            [
                "files at `/git/kp/authz/tools` whose `.git` is gone, so Komrade cannot tell what is in them"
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
                forget: ["/git/kp/authz/web", "/git/kp/authz/tools"]
                    .map(Into::into)
                    .into(),
                end_sessions: ["claude", "docs"].map(Into::into).into(),
            }
        );
    }
}
