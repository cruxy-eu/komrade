//! GitHub as a forge that merges.

use komrade_github::{FullCommitId, GitHubMerges, HeadChecksAre, Merge, MergeError, ReviewsAre};
use komrade_review::{
    BranchName, ChecksAtMerge, CommitId, FailedChecks, FeedError, MergeEnded, MergeMethod,
    MergeStands, MergeWhat, Mergeable, MergeableError, NotMerged, PullRequestId, PullRequestMerge,
    ReviewsAtMerge, StopsMerge,
};

use crate::feed::{asked, items};

/// Merging on `github.com`. It asks GitHub when it is asked, and holds nothing.
pub struct GitHubMerging<G> {
    github: G,
}

impl<G: GitHubMerges> GitHubMerging<G> {
    pub fn new(github: G) -> Self {
        Self { github }
    }

    async fn ask(
        &self,
        pull_request: &PullRequestId,
    ) -> Result<komrade_github::Mergeable, MergeableError> {
        let repository = items::name_of(&pull_request.repository);
        let number = pull_request.number.get();
        let answer = self.github.mergeable(number, &repository).await;
        let found = answer.found.map_err(|error| {
            tracing::warn!(
                ?error,
                "GitHub did not say whether a pull request can be merged"
            );
            MergeableError::NotAnswered {
                error: asked::feed_error((*error).clone()),
            }
        })?;
        found.ok_or(MergeableError::NoPullRequest)
    }

    /// Sends the merge, once, when it is still `what` I saw. What GitHub said to it.
    ///
    /// # Errors
    ///
    /// Nothing was sent.
    async fn send(
        &self,
        pull_request: &PullRequestId,
        what: &MergeWhat,
    ) -> Result<Result<(), MergeError>, NotMerged> {
        let repository = items::name_of(&pull_request.repository);
        let found = self.ask(pull_request).await.map_err(not_asked)?;
        let is_called = found.repository.clone();
        what.may_be_merged(&mergeable(found).map_err(not_asked)?)?;
        // GitHub answers a question to an older name too, and takes no merge to one.
        if !is_called.eq_ignore_ascii_case(&repository.to_string()) {
            return Err(NotMerged::Refused {
                reason: format!("the repository is called `{is_called}` now"),
            });
        }
        let merge = Merge {
            repository,
            number: pull_request.number.get(),
            head: FullCommitId::new(what.head.to_string()).map_err(|error| {
                NotMerged::NotAnswered {
                    error: FeedError::Unreachable {
                        reason: format!("GitHub was not asked: {error}"),
                    },
                }
            })?,
            method: match what.method {
                MergeMethod::Merge => komrade_github::MergeMethod::Merge,
                MergeMethod::Squash => komrade_github::MergeMethod::Squash,
                MergeMethod::Rebase => komrade_github::MergeMethod::Rebase,
            },
        };
        Ok(self.github.merge(&merge).await)
    }
}

impl<G: GitHubMerges> PullRequestMerge for GitHubMerging<G> {
    async fn mergeable(&self, pull_request: PullRequestId) -> Result<Mergeable, MergeableError> {
        mergeable(self.ask(&pull_request).await?)
    }

    async fn merge(&self, pull_request: PullRequestId, what: MergeWhat) -> MergeEnded {
        let error = match self.send(&pull_request, &what).await {
            Ok(Ok(())) => return Ok(()).into(),
            Ok(Err(error)) => not_merged(error),
            Err(not_sent) => return Err(not_sent).into(),
        };
        if !error.leaves_open_whether_it_is_merged() {
            return Err(error).into();
        }
        match self.mergeable(pull_request).await {
            Ok(after) => what.came_to(error, &after).into(),
            // Without an answer it stays with what is known.
            Err(MergeableError::NotAnswered {
                error: FeedError::AskedToWait { until },
            }) => MergeEnded {
                came_to: Err(error),
                wait_until: Some(until),
            },
            Err(_) => Err(error).into(),
        }
    }
}

/// Nothing was sent, since GitHub did not say whether it can be merged.
fn not_asked(error: MergeableError) -> NotMerged {
    match error {
        MergeableError::CannotMerge => NotMerged::CannotMerge,
        MergeableError::NoPullRequest => NotMerged::NoPullRequest,
        MergeableError::NotAnswered { error } => NotMerged::NotAnswered { error },
    }
}

fn mergeable(found: komrade_github::Mergeable) -> Result<Mergeable, MergeableError> {
    let head = CommitId::new(&found.head).ok();
    let named = head.zip(BranchName::new(&found.base).ok());
    let (head, base) = named.ok_or_else(|| MergeableError::NotAnswered {
        error: FeedError::Unreachable {
            reason: "GitHub names a head or a base that is none".into(),
        },
    })?;
    Ok(Mergeable {
        head,
        base,
        method: match found.method {
            komrade_github::MergeMethod::Merge => MergeMethod::Merge,
            komrade_github::MergeMethod::Squash => MergeMethod::Squash,
            komrade_github::MergeMethod::Rebase => MergeMethod::Rebase,
        },
        stands: stands(found.stands),
    })
}

fn stands(stands: komrade_github::MergeStands) -> MergeStands {
    match stands {
        komrade_github::MergeStands::Ready { checks, reviews } => MergeStands::Ready {
            checks: match checks {
                HeadChecksAre::NoChecks => ChecksAtMerge::NoChecks,
                HeadChecksAre::Passed => ChecksAtMerge::Passed,
                HeadChecksAre::Failed(checks) => ChecksAtMerge::Failed(failed(checks)),
                HeadChecksAre::Running(checks) => ChecksAtMerge::Running(failed(checks)),
                HeadChecksAre::NotSaid => ChecksAtMerge::NotSaid,
            },
            reviews: match reviews {
                ReviewsAre::NoneAgainst => ReviewsAtMerge::NoneAgainst,
                ReviewsAre::ChangesRequested => ReviewsAtMerge::ChangesRequested,
                ReviewsAre::NotSaid => ReviewsAtMerge::NotSaid,
            },
        },
        komrade_github::MergeStands::Merged => MergeStands::Merged,
        komrade_github::MergeStands::Stopped { by } => MergeStands::Stopped { by: stops(by) },
    }
}

fn failed(checks: komrade_github::FailedChecks) -> FailedChecks {
    let komrade_github::FailedChecks { named, unnamed } = checks;
    FailedChecks { named, unnamed }
}

fn stops(by: komrade_github::StopsMerge) -> StopsMerge {
    use komrade_github::StopsMerge as Said;

    match by {
        Said::Closed => StopsMerge::Closed,
        Said::NoRight => StopsMerge::NoRight,
        Said::Draft => StopsMerge::Draft,
        Said::Conflicts => StopsMerge::Conflicts,
        Said::Behind => StopsMerge::Behind,
        Said::Queue => StopsMerge::Queue,
        Said::ChangesRequested => StopsMerge::ChangesRequested,
        Said::ReviewMissing => StopsMerge::ReviewMissing,
        Said::ChecksFailed => StopsMerge::ChecksFailed,
        Said::ChecksRunning => StopsMerge::ChecksRunning,
        Said::Rule => StopsMerge::Rule,
        Said::NotKnownYet => StopsMerge::NotKnownYet,
    }
}

fn not_merged(error: MergeError) -> NotMerged {
    match error {
        MergeError::NotAsked { error } => NotMerged::NotAnswered {
            error: asked::feed_error(error),
        },
        MergeError::NotThere => NotMerged::NoPullRequest,
        MergeError::NoRight => NotMerged::Stopped {
            by: StopsMerge::NoRight,
        },
        MergeError::AnotherHead => NotMerged::AnotherHead { now: None },
        MergeError::Refused { reason } => NotMerged::Refused { reason },
        MergeError::NotKnown { reason } => NotMerged::NotKnown { reason },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use komrade_github::{Answer, AskError, RepositoryName, Spent};
    use komrade_review::PullRequestNumber;

    use super::*;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    type Found = Result<Option<komrade_github::Mergeable>, AskError>;

    /// GitHub that says each of `found` in turn, and `merged` of every merge, which it holds.
    struct GitHub {
        found: Mutex<VecDeque<Found>>,
        merged: Result<(), MergeError>,
        merges: Mutex<Vec<Merge>>,
    }

    impl GitHub {
        fn new(found: impl IntoIterator<Item = Found>, merged: Result<(), MergeError>) -> Self {
            Self {
                found: Mutex::new(found.into_iter().collect()),
                merged,
                merges: Mutex::default(),
            }
        }
    }

    impl GitHubMerges for &GitHub {
        async fn mergeable(
            &self,
            number: u64,
            repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::Mergeable>> {
            assert_eq!((number, repository.to_string()), (4, "acme/widgets".into()));
            let found = self.found.lock().unwrap().pop_front();
            Answer {
                found: found.expect("a question less").map_err(exn::Exn::new),
                spent: Spent::NotSaid,
            }
        }

        async fn merge(&self, merge: &Merge) -> Result<(), MergeError> {
            self.merges.lock().unwrap().push(merge.clone());
            self.merged.clone()
        }
    }

    fn pull_request() -> PullRequestId {
        PullRequestId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            number: PullRequestNumber::new(4).unwrap(),
        }
    }

    fn said(head: &str) -> komrade_github::Mergeable {
        komrade_github::Mergeable {
            repository: "Acme/widgets".into(),
            head: head.into(),
            base: "main".into(),
            method: komrade_github::MergeMethod::Rebase,
            stands: komrade_github::MergeStands::Ready {
                checks: HeadChecksAre::Failed(komrade_github::FailedChecks {
                    named: vec!["CI / test (push)".into()],
                    unnamed: 1,
                }),
                reviews: ReviewsAre::ChangesRequested,
            },
        }
    }

    fn is_merged() -> komrade_github::Mergeable {
        komrade_github::Mergeable {
            stands: komrade_github::MergeStands::Merged,
            ..said(HEAD)
        }
    }

    fn what() -> MergeWhat {
        MergeWhat {
            head: CommitId::new(HEAD).unwrap(),
            base: BranchName::new("main").unwrap(),
            method: MergeMethod::Squash,
            checks: ChecksAtMerge::Failed(FailedChecks {
                named: vec!["CI / test (push)".into()],
                unnamed: 1,
            }),
            reviews: ReviewsAtMerge::ChangesRequested,
        }
    }

    #[tokio::test]
    async fn whether_it_can_be_merged_is_what_github_says() {
        let MergeWhat {
            head,
            base,
            checks,
            reviews,
            ..
        } = what();
        let ready = Mergeable {
            head,
            base,
            method: MergeMethod::Rebase,
            stands: MergeStands::Ready { checks, reviews },
        };
        let not_answered = |error| Err(MergeableError::NotAnswered { error });
        let no_commit = FeedError::Unreachable {
            reason: "GitHub names a head or a base that is none".into(),
        };
        for (found, expected) in [
            (Ok(Some(said(HEAD))), Ok(ready)),
            (Ok(Some(said("no commit"))), not_answered(no_commit)),
            (Ok(None), Err(MergeableError::NoPullRequest)),
            (
                Err(AskError::NotSignedIn),
                not_answered(FeedError::NotSignedIn),
            ),
        ] {
            let github = GitHub::new([found], Ok(()));
            let merging = GitHubMerging::new(&github);
            assert_eq!(merging.mergeable(pull_request()).await, expected);
            assert_eq!(*github.merges.lock().unwrap(), []);
        }
    }

    #[tokio::test]
    async fn nothing_is_sent_when_it_is_not_what_i_saw_or_github_does_not_say() {
        let blocked = komrade_github::Mergeable {
            stands: komrade_github::MergeStands::Stopped {
                by: komrade_github::StopsMerge::ReviewMissing,
            },
            ..said(HEAD)
        };
        let by = StopsMerge::ReviewMissing;
        let renamed = komrade_github::Mergeable {
            repository: "acme/gadgets".into(),
            ..said(HEAD)
        };
        let reason = "the repository is called `acme/gadgets` now".into();
        let next = "2".repeat(40);
        let now = Some(CommitId::new(&next).unwrap());
        for (found, expected) in [
            (Ok(Some(blocked)), NotMerged::Stopped { by }),
            (Ok(Some(said(&next))), NotMerged::AnotherHead { now }),
            (Ok(Some(renamed)), NotMerged::Refused { reason }),
            (Ok(None), NotMerged::NoPullRequest),
            (
                Err(AskError::NotSignedIn),
                NotMerged::NotAnswered {
                    error: FeedError::NotSignedIn,
                },
            ),
        ] {
            let github = GitHub::new([found], Ok(()));
            let merging = GitHubMerging::new(&github);
            let merged = merging.merge(pull_request(), what()).await;
            assert_eq!(merged, Err(expected).into());
            assert_eq!(*github.merges.lock().unwrap(), []);
        }
    }

    #[tokio::test]
    async fn a_merge_is_sent_once_and_what_came_of_it_is_asked_when_it_is_open() {
        let reason = || "it said so".to_owned();
        let refused = || MergeError::Refused { reason: reason() };
        let not_known = || MergeError::NotKnown { reason: reason() };
        let head = CommitId::new(HEAD).unwrap();
        for (merged, after, expected) in [
            (Ok(()), None, Ok(())),
            (
                Err(MergeError::NoRight),
                None,
                Err(NotMerged::Stopped {
                    by: StopsMerge::NoRight,
                }),
            ),
            (
                Err(MergeError::NotThere),
                None,
                Err(NotMerged::NoPullRequest),
            ),
            (
                Err(MergeError::NotAsked {
                    error: AskError::NotSignedIn,
                }),
                None,
                Err(NotMerged::NotAnswered {
                    error: FeedError::NotSignedIn,
                }),
            ),
            (
                Err(MergeError::AnotherHead),
                Some(Ok(Some(said(HEAD)))),
                Err(NotMerged::AnotherHead { now: None }),
            ),
            (
                Err(refused()),
                Some(Ok(Some(said(HEAD)))),
                Err(NotMerged::Refused { reason: reason() }),
            ),
            (
                Err(refused()),
                Some(Ok(Some(is_merged()))),
                Err(NotMerged::MergedAlready { head }),
            ),
            (Err(not_known()), Some(Ok(Some(is_merged()))), Ok(())),
            (
                Err(not_known()),
                Some(Err(AskError::NotSignedIn)),
                Err(NotMerged::NotKnown { reason: reason() }),
            ),
        ] {
            let github = GitHub::new([Ok(Some(said(HEAD)))].into_iter().chain(after), merged);
            let merging = GitHubMerging::new(&github);

            let merged = merging.merge(pull_request(), what()).await;

            assert_eq!(merged, expected.into());
            assert_eq!(*github.found.lock().unwrap(), [], "each was asked");
            let sent = Merge {
                repository: RepositoryName {
                    owner: "acme".into(),
                    name: "widgets".into(),
                },
                number: 4,
                head: FullCommitId::new(HEAD).unwrap(),
                method: komrade_github::MergeMethod::Squash,
            };
            assert_eq!(*github.merges.lock().unwrap(), [sent]);
        }
    }
    #[tokio::test]
    async fn that_github_asks_to_wait_after_a_refused_merge_goes_along_with_the_refusal() {
        let until = chrono::DateTime::UNIX_EPOCH;
        let refused = MergeError::Refused {
            reason: "it said so".into(),
        };
        let found = [Ok(Some(said(HEAD))), Err(AskError::AskedToWait { until })];
        let github = GitHub::new(found, Err(refused));

        let merging = GitHubMerging::new(&github);
        let ended = merging.merge(pull_request(), what());

        let expected = MergeEnded {
            came_to: Err(NotMerged::Refused {
                reason: "it said so".into(),
            }),
            wait_until: Some(until),
        };
        assert_eq!(ended.await, expected);
    }
}
