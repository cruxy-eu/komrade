//! What deleting a row asks of the daemon, step by step.
//!
//! `d` agrees to lose nothing. The daemon also reports what would go without a loss, such as another repository in the
//! worktree whose work is elsewhere: that is agreed to without a word. `D` agrees to lose whatever is reported.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use komrade_kernel::WorkspaceAddress;
use komrade_sessions_api::{
    self as sessions, EndSession, EndSessionError, EndSessionWithWorktree, SessionId,
};
use komrade_workspaces_api::{
    MergedAt, NestedWork, RemoveClone, RemoveWorktree, RemoveWorktreeError, Removed, ToGiveUp,
};

use crate::app::{Action, Done};
use crate::picker::{Answer, Request};

/// A deletion that was asked for.
#[derive(Debug, Clone)]
pub(crate) struct Removal {
    pub(crate) action: Action,
    force: Force,
    /// Why the worktree stays, once that is known and its session ends all the same.
    stays: Option<String>,
}

/// Whether work may be lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Force {
    No,
    Yes,
}

/// What comes next.
#[derive(Debug)]
pub(crate) enum Step {
    Ask(Request),
    Finished(Result<Done, String>),
}

impl Removal {
    /// The removal that `action` is, with what it asks first. `None` when it removes nothing.
    pub(crate) fn begin(action: Action) -> Option<(Self, Request)> {
        let (force, request) = match &action {
            Action::Clean { .. } => return None,
            Action::DeleteSession { session, force, .. } => {
                let request = if action.takes_worktree() {
                    end_with_worktree(session.id.clone(), None)
                } else {
                    end(session.id.clone())
                };
                (*force, request)
            }
            Action::DeleteWorktree { worktree, force } => {
                let agreed = force.then(|| worktree.path.clone());
                let remove = RemoveWorktree {
                    path: worktree.path.clone(),
                    lose_work: agreed.into_iter().collect(),
                    end_sessions: BTreeSet::new(),
                };
                (*force, Request::RemoveWorktree(remove))
            }
            Action::DeleteClone { clone } => {
                let remove = RemoveClone {
                    path: clone.path.clone(),
                    lose_work: [clone.path.clone()].into(),
                    end_sessions: BTreeSet::new(),
                };
                (true, Request::RemoveClone(remove))
            }
        };
        let removal = Self {
            action,
            force: if force { Force::Yes } else { Force::No },
            stays: None,
        };
        Some((removal, request))
    }

    /// What follows on `answer` to `asked`.
    pub(crate) fn answered(&mut self, asked: &Request, answer: Answer) -> Step {
        match (asked, answer) {
            (Request::RemoveWorktree(remove), Answer::Removed(answer)) => {
                let agreed = &remove.lose_work;
                self.removed(answer, agreed, "worktree", |lose_work| {
                    Request::RemoveWorktree(RemoveWorktree {
                        lose_work,
                        ..remove.clone()
                    })
                })
            }
            (Request::RemoveClone(remove), Answer::Removed(answer)) => {
                let agreed = &remove.lose_work;
                self.removed(answer, agreed, "clone", |lose_work| {
                    Request::RemoveClone(RemoveClone {
                        lose_work,
                        ..remove.clone()
                    })
                })
            }
            (Request::EndSessionWithWorktree(asked), Answer::Ended(answer)) => {
                self.ended_with_worktree(asked, answer)
            }
            (_, Answer::Ended(Ok(()))) => Step::Finished(Ok(match self.stays.take() {
                Some(reason) => Done::DeletedAllBut {
                    left: format!("its worktree stays: {reason}"),
                },
                None => Done::Deleted,
            })),
            (_, Answer::Ended(Err(refused))) => Step::Finished(Err(refused.to_string())),
            (_, Answer::NotGiven { reason }) => Step::Finished(Err(reason)),
            (_, Answer::Removed(_) | Answer::Cleaned(_) | Answer::PullRequestsChecked(_)) => {
                Step::Finished(Err("the daemon answered something else".to_owned()))
            }
        }
    }

    fn removed(
        &self,
        answer: Result<Removed, RemoveWorktreeError>,
        agreed: &BTreeSet<PathBuf>,
        what: &str,
        again: impl FnOnce(BTreeSet<PathBuf>) -> Request,
    ) -> Step {
        match answer {
            Ok(Removed { left: None, .. }) => Step::Finished(Ok(Done::Deleted)),
            Ok(Removed {
                left: Some(left), ..
            }) => Step::Finished(Ok(Done::DeletedAllBut {
                left: format!("some of it is at {}: {}", left.path.display(), left.reason),
            })),
            Err(RemoveWorktreeError::ConsentNeeded { to_give_up, .. }) => {
                if self.force == Force::No
                    && let Some(lost) = lost_with(&to_give_up)
                {
                    return Step::Finished(Err(format!("The {what} {lost}")));
                }
                let paths = paths_of(&to_give_up);
                // What was agreed to and is reported again would be so for ever.
                if paths.is_subset(agreed) {
                    return Step::Finished(Err(to_give_up.to_string()));
                }
                Step::Ask(again(agreed.union(&paths).cloned().collect()))
            }
            Err(RemoveWorktreeError::HoldsSessions { sessions, .. }) => {
                let terminals: Vec<String> = sessions.into_iter().map(|it| it.terminal).collect();
                Step::Finished(Err(inhabited(what, &terminals)))
            }
            Err(refused) => Step::Finished(Err(refused.to_string())),
        }
    }

    fn ended_with_worktree(
        &mut self,
        asked: &EndSessionWithWorktree,
        answer: Result<(), EndSessionError>,
    ) -> Step {
        match answer {
            Ok(()) => Step::Finished(Ok(Done::Deleted)),
            Err(EndSessionError::WorkWouldBeLost { lose, .. }) => {
                if self.force == Force::No
                    && let Some(lost) = lost_with_session(&lose)
                {
                    return Step::Finished(Err(format!("it {lost}")));
                }
                if asked.lose.is_some() {
                    let says = "something else turned up in its worktree meanwhile: ask again";
                    return Step::Finished(Err(says.to_owned()));
                }
                Step::Ask(end_with_worktree(asked.id.clone(), Some(*lose)))
            }
            Err(EndSessionError::WorktreeStays { reason, .. }) if self.force == Force::Yes => {
                self.stays = Some(reason);
                Step::Ask(end(asked.id.clone()))
            }
            // It was adopted meanwhile, and stays with its workspace.
            Err(EndSessionError::InWorkspace { .. }) => Step::Ask(end(asked.id.clone())),
            Err(EndSessionError::HoldsSessions { terminals }) => {
                Step::Finished(Err(inhabited("worktree", &terminals)))
            }
            Err(refused) => Step::Finished(Err(refused.to_string())),
        }
    }

    /// The directory that is gone once it is done, when one goes.
    pub(crate) fn removes(&self, asked: &Request) -> Option<PathBuf> {
        match asked {
            Request::RemoveWorktree(remove) => Some(remove.path.clone()),
            Request::RemoveClone(remove) => Some(remove.path.clone()),
            Request::EndSessionWithWorktree(_) => match &self.action {
                Action::DeleteSession { session, .. } => Some(session.directory.clone()),
                _ => None,
            },
            Request::EndSession(_) | Request::Clean(_) | Request::CheckPullRequests(_) => None,
        }
    }
}

fn end(id: SessionId) -> Request {
    Request::EndSession(EndSession { id, caller: None })
}

fn end_with_worktree(id: SessionId, lose: Option<sessions::WorkToLose>) -> Request {
    Request::EndSessionWithWorktree(EndSessionWithWorktree {
        id,
        caller: None,
        lose,
    })
}

fn inhabited(what: &str, terminals: &[String]) -> String {
    let terminals = terminals.join(", ");
    format!("Sessions live in the {what}: {terminals}; end them first")
}

fn paths_of(to_give_up: &ToGiveUp) -> BTreeSet<PathBuf> {
    let work = to_give_up.work.iter().map(|it| &it.path);
    let nested = to_give_up.nested.iter().map(|it| &it.path);
    let not_read = to_give_up.not_read.iter().map(|it| &it.path);
    work.chain(nested)
        .chain(not_read)
        .chain(&to_give_up.worktrees)
        .cloned()
        .collect()
}

/// What would be lost with a worktree, the first of it. `None` when all that would go is elsewhere too.
fn lost_with(to_give_up: &ToGiveUp) -> Option<String> {
    let own = to_give_up.work.iter().find_map(|work| {
        let counts = Counts {
            uncommitted: work.uncommitted,
            unpushed: work.unpushed,
            only_tagged: work.only_tagged,
        };
        let has = counts.has()?;
        Some(match &work.merged {
            Some(MergedAt::NotAnswered { reason }) if work.uncommitted == 0 => {
                format!("{has}, and whether they were merged could not be asked: {reason}")
            }
            _ => has,
        })
    });
    let not_read = || {
        let unknown = to_give_up.not_read.first()?;
        let path = unknown.path.display();
        Some(format!("cannot be read whole: {path}: {}", unknown.reason))
    };
    let nested = || {
        let mut nested = to_give_up.nested.iter();
        nested.find_map(|nested| match &nested.work {
            NestedWork::Read {
                uncommitted,
                unpushed,
                only_tagged,
            } => {
                let counts = Counts {
                    uncommitted: *uncommitted,
                    unpushed: *unpushed,
                    only_tagged: *only_tagged,
                };
                holds(&nested.path, &counts.has()?)
            }
            NestedWork::NotRead { not_read } => {
                holds(&nested.path, &format!("cannot be read: {not_read}"))
            }
            NestedWork::Folder {
                folder_of: workspace,
            } => folder_of(&nested.path, workspace),
        })
    };
    own.or_else(not_read)
        .or_else(nested)
        .or_else(|| clone_of(to_give_up.worktrees.first()))
}

/// As [`lost_with`], of a session's worktree.
fn lost_with_session(lose: &sessions::WorkToLose) -> Option<String> {
    let counts = Counts {
        uncommitted: lose.uncommitted,
        unpushed: lose.unpushed,
        only_tagged: lose.only_tagged,
    };
    let not_read = || {
        let reason = lose.not_read.as_ref()?;
        Some(format!("cannot be read whole: {reason}"))
    };
    let nested = || {
        lose.nested.iter().find_map(|nested| {
            if let Some(reason) = &nested.not_read {
                return holds(&nested.path, &format!("cannot be read: {reason}"));
            }
            if let Some(workspace) = &nested.folder_of {
                return folder_of(&nested.path, workspace);
            }
            let counts = Counts {
                uncommitted: nested.uncommitted,
                unpushed: nested.unpushed,
                only_tagged: nested.only_tagged,
            };
            holds(&nested.path, &counts.has()?)
        })
    };
    counts
        .has()
        .or_else(not_read)
        .or_else(nested)
        .or_else(|| clone_of(lose.worktrees.first()))
}

fn folder_of(path: &Path, workspace: &WorkspaceAddress) -> Option<String> {
    Some(format!(
        "holds a folder of the workspace {workspace}, which is no git repository: {}",
        path.display()
    ))
}

fn holds(nested: &Path, what: &str) -> Option<String> {
    let nested = nested.display();
    Some(format!("holds another repository, {nested}, which {what}"))
}

fn clone_of(worktree: Option<&PathBuf>) -> Option<String> {
    let worktree = worktree?.display();
    Some(format!("is the clone of the worktree {worktree}"))
}

/// How much work there is nowhere else.
struct Counts {
    uncommitted: usize,
    unpushed: usize,
    only_tagged: usize,
}

impl Counts {
    fn has(&self) -> Option<String> {
        let what = if self.uncommitted > 0 {
            "uncommitted changes"
        } else if self.unpushed > 0 {
            "unpushed commits"
        } else if self.only_tagged > 0 {
            "commits that only a tag holds"
        } else {
            return None;
        };
        Some(format!("has {what}"))
    }
}

#[cfg(test)]
mod tests {
    use komrade_sessions_api::{Place, Session, TerminalState, Timestamp};
    use komrade_workspaces_api::{NestedRepository, SessionThere, WorkToLose};

    use super::*;
    use crate::rows::{PickerSession, PickerWorktree, PickerWorktreeKind};

    const PATH: &str = "/git/kp/login";

    fn session() -> Session {
        Session {
            id: "a1b2c3d4".into(),
            place: Place::Free,
            name: "login".to_owned(),
            terminal: "login".to_owned(),
            state: TerminalState::Live,
            directory: PATH.into(),
            branch: Some("login".to_owned()),
            prompt: None,
            started_at: Timestamp::default(),
            agent: None,
            conversation: None,
            role: komrade_sessions_api::SessionRole::Other,
        }
    }

    fn of_session(session: Session, force: bool) -> (Removal, Request) {
        let entry = PickerSession::from(session);
        Removal::begin(Action::DeleteSession {
            session: entry.session,
            directory: entry.directory,
            force,
        })
        .expect("a removal")
    }

    fn of_worktree(force: bool) -> (Removal, Request) {
        Removal::begin(Action::DeleteWorktree {
            worktree: PickerWorktree {
                path: PATH.into(),
                kind: PickerWorktreeKind::Linked,
                branch: None,
                workspace: None,
                live: false,
                build_dirs: None,
                pull_request: None,
                change: None,
            },
            force,
        })
        .expect("a removal")
    }

    fn needs(to_give_up: ToGiveUp) -> Answer {
        Answer::Removed(Err(RemoveWorktreeError::ConsentNeeded {
            path: PATH.into(),
            to_give_up: Box::new(to_give_up),
        }))
    }

    fn work(uncommitted: usize, unpushed: usize) -> ToGiveUp {
        ToGiveUp {
            work: vec![WorkToLose {
                path: PATH.into(),
                uncommitted,
                unpushed,
                only_tagged: 0,
                merged: None,
            }],
            ..ToGiveUp::default()
        }
    }

    fn nested(unpushed: usize) -> ToGiveUp {
        ToGiveUp {
            nested: vec![NestedRepository {
                path: "/git/kp/login/vendor".into(),
                work: NestedWork::Read {
                    uncommitted: 0,
                    unpushed,
                    only_tagged: 0,
                },
            }],
            ..ToGiveUp::default()
        }
    }

    fn refusal(step: Step) -> String {
        match step {
            Step::Finished(Err(said)) => said,
            other => panic!("it goes on: {other:?}"),
        }
    }

    #[test]
    fn d_refuses_what_would_be_lost_in_the_words_of_before() {
        let (mut removal, asked) = of_worktree(false);

        let said = [work(2, 1), work(0, 1), nested(3)]
            .map(|to_give_up| refusal(removal.answered(&asked, needs(to_give_up))));

        assert_eq!(
            said,
            [
                "The worktree has uncommitted changes",
                "The worktree has unpushed commits",
                "The worktree holds another repository, /git/kp/login/vendor, which has unpushed commits",
            ]
        );
    }

    #[test]
    fn d_goes_on_when_nothing_of_what_goes_is_lost() {
        let (mut removal, asked) = of_worktree(false);

        let step = removal.answered(&asked, needs(nested(0)));

        let Step::Ask(Request::RemoveWorktree(again)) = step else {
            panic!("nothing would be lost: {step:?}");
        };
        assert_eq!(again.lose_work, ["/git/kp/login/vendor".into()].into());
    }

    #[test]
    fn shift_d_agrees_to_what_is_reported_and_not_for_ever() {
        let (mut removal, asked) = of_worktree(true);
        let Request::RemoveWorktree(first) = &asked else {
            panic!("it removes a worktree");
        };
        assert_eq!(first.lose_work, [PATH.into()].into());

        let Step::Ask(again) = removal.answered(&asked, needs(nested(3))) else {
            panic!("it agrees to lose the nested repository");
        };
        let said = refusal(removal.answered(&again, needs(nested(3))));

        assert!(said.contains("vendor"), "{said}");
    }

    #[test]
    fn sessions_in_a_worktree_hold_it_back_by_name() {
        let (mut removal, asked) = of_worktree(true);
        let holds = Answer::Removed(Err(RemoveWorktreeError::HoldsSessions {
            path: PATH.into(),
            sessions: vec![SessionThere {
                id: "e5f6a7b8".into(),
                terminal: "notes".to_owned(),
            }],
        }));

        assert_eq!(
            refusal(removal.answered(&asked, holds)),
            "Sessions live in the worktree: notes; end them first"
        );
    }

    #[test]
    fn a_session_takes_the_worktree_that_was_made_for_it_and_no_other() {
        let handed = Session {
            branch: None,
            ..session()
        };
        let adopted = Session {
            place: Place::Workspace {
                workspace: "kp/login".parse().unwrap(),
            },
            ..session()
        };
        let gone = Session {
            state: TerminalState::Gone,
            ..session()
        };

        let (_, made) = of_session(session(), false);
        assert!(matches!(made, Request::EndSessionWithWorktree(_)));
        for session in [handed, adopted, gone] {
            let (removal, asked) = of_session(session, true);
            assert!(matches!(asked, Request::EndSession(_)));
            assert_eq!(removal.removes(&asked), None);
        }
    }

    #[test]
    fn a_session_is_asked_for_again_with_what_shift_d_loses() {
        let lose = sessions::WorkToLose {
            unpushed: 1,
            ..sessions::WorkToLose::default()
        };
        let lost = || {
            Answer::Ended(Err(EndSessionError::WorkWouldBeLost {
                directory: PATH.into(),
                lose: Box::new(lose.clone()),
            }))
        };
        let (mut kept, asked) = of_session(session(), false);
        assert_eq!(
            refusal(kept.answered(&asked, lost())),
            "it has unpushed commits"
        );

        let (mut removal, asked) = of_session(session(), true);
        let Step::Ask(again) = removal.answered(&asked, lost()) else {
            panic!("it agrees to lose the commit");
        };
        assert!(
            matches!(&again, Request::EndSessionWithWorktree(end) if end.lose.as_ref() == Some(&lose))
        );
        let done = removal.answered(&again, Answer::Ended(Ok(())));
        assert!(matches!(done, Step::Finished(Ok(Done::Deleted))));
        assert_eq!(removal.removes(&again), Some(PATH.into()));
    }

    #[test]
    fn shift_d_ends_a_session_whose_worktree_cannot_go_and_says_that_it_stays() {
        let (mut removal, asked) = of_session(session(), true);
        let stays = Answer::Ended(Err(EndSessionError::WorktreeStays {
            directory: PATH.into(),
            reason: "it is locked".to_owned(),
        }));

        let Step::Ask(alone) = removal.answered(&asked, stays) else {
            panic!("the session ends alone");
        };
        let done = removal.answered(&alone, Answer::Ended(Ok(())));

        assert!(matches!(alone, Request::EndSession(_)));
        assert!(matches!(
            done,
            Step::Finished(Ok(Done::DeletedAllBut { left })) if left == "its worktree stays: it is locked"
        ));
    }
}
