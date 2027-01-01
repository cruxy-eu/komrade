//! Ending a session with the worktree that was made for it: first with nothing agreed to, and once more with what I
//! agreed to lose, as the daemon reported it. It leaves with the old factory, in step D6 of the plan.

use komrade_machine::prelude::*;
use komrade_session::{QuestionAnswer, Seat, TerminalName};
use komrade_sessions_client::{
    Caller, EndSession, EndSessionError, EndSessionWithWorktree, Session, WorkToLose,
};

use crate::cmd::stop::ask::{Held, NOT_ANSWERED, ask_in_popup, bullets};
use crate::error::CmdError;
use crate::local_daemon::ControlPlane;

/// What to do when the worktree holds work that would be lost.
pub enum WhenWorkIsLost<'a, S> {
    Refuse,
    /// Ask in a popup at `seat`, over this terminal.
    AskInPopup {
        seat: &'a S,
        over: TerminalName,
    },
    /// Agree to what the daemon just said, without asking.
    LoseIt,
}

/// How the end of a session went.
#[derive(Debug)]
pub enum Outcome {
    Ended,
    /// The session ended, and its worktree cannot be removed: this says why.
    WorktreeStays {
        reason: String,
    },
    /// I did not agree, and nothing ended.
    Spared,
}

/// Ends `session` and removes the worktree that was made for it, and does as `when` says before work is lost.
pub async fn end_with_worktree(
    daemon: &ControlPlane,
    session: &Session,
    caller: Option<Caller>,
    when: WhenWorkIsLost<'_, impl Seat>,
) -> Result<Outcome, CmdError> {
    let send = async |lose| {
        let end = EndSessionWithWorktree {
            id: session.id.clone(),
            caller: caller.clone(),
            lose,
        };
        let sent = daemon
            .patient_sessions()
            .end_session_with_worktree(end)
            .await;
        sent.map_err(|error| daemon.unsent(&error))
    };

    let mut ended = send(None).await?;
    if let Err(EndSessionError::WorkWouldBeLost { lose, .. }) = &ended {
        let holds = held(lose);
        match &when {
            WhenWorkIsLost::LoseIt => {}
            WhenWorkIsLost::AskInPopup { seat, over } => {
                let what = format!("the session `{}`", session.terminal);
                let held = Held {
                    work: holds.clone(),
                    ..Held::default()
                };
                match ask_in_popup(*seat, over, &what, &held).await {
                    Ok(QuestionAnswer::Yes) => {}
                    Ok(QuestionAnswer::No) => return Ok(Outcome::Spared),
                    Ok(QuestionAnswer::NobodyToAsk) => {
                        bail!(not_agreed(&holds, "and nobody is looking to answer."))
                    }
                    Ok(QuestionAnswer::NotAnswered) => {
                        bail!(not_agreed(&holds, &format!("and {NOT_ANSWERED}.")))
                    }
                    Err(error) => bail!(not_agreed(
                        &holds,
                        &format!("and the question could not be asked ({error}).")
                    )),
                }
            }
            WhenWorkIsLost::Refuse => {
                bail!(not_agreed(
                    &holds,
                    "Commit and push it, or stash it, first."
                ))
            }
        }
        ended = send(Some((**lose).clone())).await?;
        if let Err(EndSessionError::WorkWouldBeLost { lose, .. }) = &ended {
            bail!(CmdError::failed(format!(
                "The session goes on: something else turned up meanwhile. Its worktree holds\n{}",
                bullets(&held(lose))
            )))
        }
    }
    match ended {
        Ok(_) => Ok(Outcome::Ended),
        Err(EndSessionError::WorktreeStays { reason, .. })
            if matches!(when, WhenWorkIsLost::LoseIt) =>
        {
            let end = EndSession {
                id: session.id.clone(),
                caller,
            };
            let ended = daemon.sessions().end_session(end).await;
            match ended.map_err(|error| daemon.unsent(&error))? {
                Ok(_) => Ok(Outcome::WorktreeStays { reason }),
                Err(refused) => bail!(CmdError::failed(refused.to_string())),
            }
        }
        Err(refused @ EndSessionError::WorktreeStays { .. }) => bail!(CmdError::failed(format!(
            "The session goes on, because {refused}. Use `--force` to end it all the same and leave the worktree."
        ))),
        Err(refused @ EndSessionError::InWorkspace { .. }) => bail!(CmdError::failed(format!(
            "The session goes on: {refused}. It was adopted meanwhile, so ask again."
        ))),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
}

fn not_agreed(holds: &[String], why: &str) -> CmdError {
    CmdError::failed(format!(
        "The session goes on, because its worktree holds\n{}\n{why} Use `--force` if it may go.",
        bullets(holds)
    ))
}

/// Each thing that would be lost, in words.
fn held(lose: &WorkToLose) -> Vec<String> {
    let WorkToLose {
        uncommitted,
        unpushed,
        only_tagged,
        head: _,
        nested,
        worktrees,
        not_read,
    } = lose;
    let counted = [
        (uncommitted, "files not committed"),
        (unpushed, "commits on no remote"),
        (only_tagged, "commits that only a tag holds"),
    ];
    let own = counted
        .into_iter()
        .filter(|(count, _)| **count > 0)
        .map(|(count, what)| format!("{count} {what}"));
    let not_read = not_read
        .iter()
        .map(|reason| format!("what cannot be read: {reason}"));
    let nested = nested.iter().map(|it| {
        let path = it.path.display();
        match (&it.folder_of, &it.not_read) {
            (Some(workspace), _) => format!(
                "the files in `{path}`, a folder of the workspace `{workspace}` that is no git repository"
            ),
            (None, Some(reason)) => {
                format!("another repository, `{path}`, which cannot be read: {reason}")
            }
            (None, None) => format!(
                "another repository, `{path}`, with {} files not committed, {} commits on no remote and {} that only \
                 a tag holds",
                it.uncommitted, it.unpushed, it.only_tagged
            ),
        }
    });
    let worktrees = worktrees
        .iter()
        .map(|path| format!("the clone of the worktree `{}`", path.display()));
    own.chain(not_read).chain(nested).chain(worktrees).collect()
}

#[cfg(test)]
mod tests {
    use komrade_session::{MemorySeat, SeatError};
    use komrade_sessions_client::{NestedRepository, Place};

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, holding, session_in};
    use crate::local_daemon::tests::{OlderDaemon, at, soon};

    #[tokio::test]
    async fn an_older_daemon_ends_no_session_whose_worktree_is_to_go() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let older = OlderDaemon::default();
        let _server = older.listen(&socket);
        let session = session_in(Place::Free);

        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let when = WhenWorkIsLost::<MemorySeat>::LoseIt;
        let ending = end_with_worktree(&daemon, &session, None, when);
        let ended = soon(ending).await;

        let said = ended.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
        assert!(older.asked().is_empty());
    }

    #[test]
    fn everything_that_would_be_lost_is_said() {
        let lose = WorkToLose {
            uncommitted: 2,
            unpushed: 1,
            nested: vec![
                NestedRepository {
                    path: "/git/one/vendor".into(),
                    not_read: Some("denied".into()),
                    ..NestedRepository::default()
                },
                NestedRepository {
                    path: "/git/one/inner".into(),
                    folder_of: Some("kp/inner".parse().unwrap()),
                    ..NestedRepository::default()
                },
            ],
            worktrees: ["/git/two".into()].into(),
            not_read: Some("its clone is gone".into()),
            ..WorkToLose::default()
        };

        assert_eq!(
            held(&lose),
            [
                "2 files not committed",
                "1 commits on no remote",
                "what cannot be read: its clone is gone",
                "another repository, `/git/one/vendor`, which cannot be read: denied",
                "the files in `/git/one/inner`, a folder of the workspace `kp/inner` that is no git repository",
                "the clone of the worktree `/git/two`",
            ]
        );
    }
    const ASKED: &str = "end `a1b2c3d4` and its worktree, losing 0";
    const AGREED: &str = "end `a1b2c3d4` and its worktree, losing 2";

    async fn ended(
        daemon: &FakeDaemon,
        when: WhenWorkIsLost<'_, MemorySeat>,
    ) -> Result<Outcome, CmdError> {
        let session = session_in(Place::Free);
        soon(end_with_worktree(&daemon.plane, &session, None, when)).await
    }

    #[tokio::test]
    async fn whoever_is_asked_in_a_popup_loses_the_work_only_with_a_yes() {
        for (answer, said) in [
            (QuestionAnswer::Yes, "Ended"),
            (QuestionAnswer::No, "Spared"),
            (
                QuestionAnswer::NobodyToAsk,
                "and nobody is looking to answer. Use `--force` if it may go.",
            ),
            (
                QuestionAnswer::NotAnswered,
                "and the question in the tmux popup got no answer: another popup may be open. Use `--force` if it may \
                 go.",
            ),
        ] {
            let daemon = FakeDaemon::start(session_in(Place::Free), [Err(holding(2)), Ok(())], []);

            let seat = MemorySeat::in_terminal("login").answering(answer);
            let when = WhenWorkIsLost::AskInPopup {
                seat: &seat,
                over: TerminalName::new("login"),
            };

            let outcome = match ended(&daemon, when).await {
                Ok(outcome) => format!("{outcome:?}"),
                Err(error) => error.to_string(),
            };

            assert!(outcome.ends_with(said), "{answer:?}: {outcome}");
            let asked: &[&str] = match answer {
                QuestionAnswer::Yes => &[ASKED, AGREED],
                _ => &[ASKED],
            };
            assert_eq!(daemon.asked(), asked, "{answer:?}");
        }
    }

    #[tokio::test]
    async fn a_question_that_cannot_be_asked_says_why_and_ends_nothing() {
        let error = SeatError::Failed {
            reason: "Failed to execute tmux command: no".to_owned(),
        };
        let seat = MemorySeat::in_terminal("login").refusing(error);
        let daemon = FakeDaemon::start(session_in(Place::Free), [Err(holding(2))], []);
        let when = WhenWorkIsLost::AskInPopup {
            seat: &seat,
            over: TerminalName::new("login"),
        };

        let said = ended(&daemon, when).await.unwrap_err().to_string();

        let why = "and the question could not be asked (Failed to execute tmux command: no).";
        assert!(said.contains(why), "{said}");
        assert_eq!(daemon.asked(), [ASKED]);
    }

    #[tokio::test]
    async fn work_that_would_be_lost_is_refused_and_nothing_ends() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [Err(holding(2))], []);

        let said = ended(&daemon, WhenWorkIsLost::Refuse).await.unwrap_err();

        let said = said.to_string();
        assert!(said.contains("2 files not committed"), "{said}");
        assert_eq!(daemon.asked(), [ASKED]);
    }

    #[tokio::test]
    async fn what_was_reported_is_agreed_to_and_the_session_goes_with_its_worktree() {
        let answers = [Err(holding(2)), Ok(())];
        let daemon = FakeDaemon::start(session_in(Place::Free), answers, []);

        let outcome = ended(&daemon, WhenWorkIsLost::LoseIt).await;

        assert!(matches!(outcome, Ok(Outcome::Ended)), "{outcome:?}");
        assert_eq!(daemon.asked(), [ASKED, AGREED]);
    }

    #[tokio::test]
    async fn work_that_turns_up_once_i_agreed_ends_nothing() {
        let answers = [Err(holding(2)), Err(holding(7))];
        let daemon = FakeDaemon::start(session_in(Place::Free), answers, []);

        let said = ended(&daemon, WhenWorkIsLost::LoseIt).await.unwrap_err();

        let said = said.to_string();
        assert!(said.contains("7 files not committed"), "{said}");
        assert_eq!(daemon.asked(), [ASKED, AGREED]);
    }

    #[tokio::test]
    async fn a_worktree_that_stays_keeps_its_session_unless_it_is_forced() {
        let stays = || {
            Err(EndSessionError::WorktreeStays {
                directory: "/git/login".into(),
                reason: "somebody locked it".to_owned(),
            })
        };
        let refusing = FakeDaemon::start(session_in(Place::Free), [stays()], []);
        let forced = FakeDaemon::start(session_in(Place::Free), [stays()], []);

        let refused = ended(&refusing, WhenWorkIsLost::Refuse).await;
        let outcome = ended(&forced, WhenWorkIsLost::LoseIt).await;

        assert!(refused.is_err());
        assert_eq!(refusing.asked(), [ASKED]);
        assert!(
            matches!(&outcome, Ok(Outcome::WorktreeStays { reason }) if reason == "somebody locked it"),
            "{outcome:?}"
        );
        assert_eq!(forced.asked(), [ASKED, "end `a1b2c3d4`"]);
    }
}
