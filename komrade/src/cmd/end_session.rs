//! Ending a session with the worktree that was made for it: first with nothing agreed to, and once more with what I
//! agreed to lose, as the daemon reported it. It leaves with the old factory, in step D6 of the plan.

use komrade_machine::prelude::*;
use komrade_pty::PtyName;
use komrade_sessions_client::{
    Caller, EndSession, EndSessionError, EndSessionWithWorktree, Session, WorkToLose,
};
use komrade_tmux::PopupAnswer;

use crate::cmd::CmdError;
use crate::cmd::end_workspace::bullets;
use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::stop_ask::ask_in_popup;

/// What to do when the worktree holds work that would be lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhenWorkIsLost {
    Refuse,
    /// Ask in a tmux popup over this tmux session.
    AskInPopup {
        over: PtyName,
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
    when: WhenWorkIsLost,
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
            WhenWorkIsLost::AskInPopup { over } => {
                let what = format!("the session `{}`", session.terminal);
                match ask_in_popup(over, &what, &holds) {
                    Ok(PopupAnswer::Yes) => {}
                    Ok(PopupAnswer::No) => return Ok(Outcome::Spared),
                    Ok(PopupAnswer::NobodyToAsk) => {
                        bail!(not_agreed(&holds, "and nobody is looking to answer."))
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
        Err(EndSessionError::WorktreeStays { reason, .. }) if when == WhenWorkIsLost::LoseIt => {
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
        match &it.not_read {
            Some(reason) => {
                format!("another repository, `{path}`, which cannot be read: {reason}")
            }
            None => format!(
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
    use komrade_sessions_client::{NestedRepository, Place, TerminalState, Timestamp};

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, at};

    #[tokio::test]
    async fn an_older_daemon_ends_no_session_whose_worktree_is_to_go() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let older = OlderDaemon::default();
        let _server = older.listen(&socket);
        let session = Session {
            id: "a1b2c3d4".into(),
            place: Place::Free,
            name: "login".to_owned(),
            terminal: "login".to_owned(),
            state: TerminalState::Live,
            directory: "/git/login".into(),
            branch: Some("login".to_owned()),
            prompt: None,
            started_at: Timestamp::UNIX_EPOCH,
        };

        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let ended = end_with_worktree(&daemon, &session, None, WhenWorkIsLost::LoseIt).await;

        let said = ended.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
        assert!(older.asked().is_empty());
    }

    #[test]
    fn everything_that_would_be_lost_is_said() {
        let lose = WorkToLose {
            uncommitted: 2,
            unpushed: 1,
            nested: vec![NestedRepository {
                path: "/git/one/vendor".into(),
                not_read: Some("denied".into()),
                ..NestedRepository::default()
            }],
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
                "the clone of the worktree `/git/two`",
            ]
        );
    }
}
