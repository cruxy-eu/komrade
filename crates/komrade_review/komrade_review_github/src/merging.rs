//! GitHub as a forge that merges.

use komrade_github::{FullCommitId, GitHubMerges, HeadChecksAre, Merge, MergeError, ReviewsAre};
use komrade_review::{
    BranchName, ChecksAtMerge, CommitId, FeedError, MergeMethod, MergeStands, MergeWhat, Mergeable,
    MergeableError, NotMerged, PullRequestId, PullRequestMerge, ReviewsAtMerge, StopsMerge,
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
}

impl<G: GitHubMerges> PullRequestMerge for GitHubMerging<G> {
    async fn mergeable(&self, pull_request: PullRequestId) -> Result<Mergeable, MergeableError> {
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
        mergeable(found.ok_or(MergeableError::NoPullRequest)?)
    }

    async fn merge(&self, pull_request: PullRequestId, what: MergeWhat) -> Result<(), NotMerged> {
        let not_sent = |reason: &str| NotMerged::NotAnswered {
            error: FeedError::Unreachable {
                reason: reason.into(),
            },
        };
        let merge = Merge {
            repository: items::name_of(&pull_request.repository),
            number: pull_request.number.get(),
            head: FullCommitId::new(what.head.to_string())
                .map_err(|_| not_sent("the head is no whole name of a commit"))?,
            base: what.base.to_string(),
            method: match what.method {
                MergeMethod::Merge => komrade_github::MergeMethod::Merge,
                MergeMethod::Squash => komrade_github::MergeMethod::Squash,
                MergeMethod::Rebase => komrade_github::MergeMethod::Rebase,
            },
            checks: match what.checks {
                ChecksAtMerge::NoChecks => HeadChecksAre::NoChecks,
                ChecksAtMerge::Passed => HeadChecksAre::Passed,
                ChecksAtMerge::Failed { checks } => HeadChecksAre::Failed { checks },
                ChecksAtMerge::Running => HeadChecksAre::Running,
                ChecksAtMerge::NotSaid => HeadChecksAre::NotSaid,
            },
            reviews: match what.reviews {
                ReviewsAtMerge::NoneAgainst => ReviewsAre::NoneAgainst,
                ReviewsAtMerge::ChangesRequested => ReviewsAre::ChangesRequested,
                ReviewsAtMerge::NotSaid => ReviewsAre::NotSaid,
            },
        };
        self.github.merge(&merge).await.map_err(not_merged)
    }
}

/// GitHub named a commit or a branch by what is no name of one.
fn unreadable() -> FeedError {
    FeedError::Unreachable {
        reason: "GitHub names a head or a base that is none".into(),
    }
}

fn mergeable(found: komrade_github::Mergeable) -> Result<Mergeable, MergeableError> {
    let head = CommitId::new(&found.head).ok();
    let named = head.zip(BranchName::new(&found.base).ok());
    let (head, base) = named.ok_or_else(|| MergeableError::NotAnswered {
        error: unreadable(),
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
            checks: checks_are(checks),
            reviews: reviews_are(reviews),
        },
        komrade_github::MergeStands::Merged => MergeStands::Merged,
        komrade_github::MergeStands::Stopped { by } => MergeStands::Stopped { by: stops(by) },
    }
}

fn checks_are(checks: HeadChecksAre) -> ChecksAtMerge {
    match checks {
        HeadChecksAre::NoChecks => ChecksAtMerge::NoChecks,
        HeadChecksAre::Passed => ChecksAtMerge::Passed,
        HeadChecksAre::Failed { checks } => ChecksAtMerge::Failed { checks },
        HeadChecksAre::Running => ChecksAtMerge::Running,
        HeadChecksAre::NotSaid => ChecksAtMerge::NotSaid,
    }
}

fn reviews_are(reviews: ReviewsAre) -> ReviewsAtMerge {
    match reviews {
        ReviewsAre::NoneAgainst => ReviewsAtMerge::NoneAgainst,
        ReviewsAre::ChangesRequested => ReviewsAtMerge::ChangesRequested,
        ReviewsAre::NotSaid => ReviewsAtMerge::NotSaid,
    }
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
    let unreadable = || NotMerged::NotAnswered {
        error: unreadable(),
    };
    match error {
        MergeError::NotAsked { error } => NotMerged::NotAnswered {
            error: asked::feed_error(error),
        },
        MergeError::NotThere => NotMerged::NoPullRequest,
        MergeError::MergedAlready { head } => CommitId::new(&head)
            .map_or_else(|_| unreadable(), |head| NotMerged::MergedAlready { head }),
        MergeError::AnotherHead => NotMerged::AnotherHead,
        MergeError::AnotherBase { now } => BranchName::new(&now)
            .map_or_else(|_| unreadable(), |now| NotMerged::AnotherBase { now }),
        MergeError::Stopped { by } => NotMerged::Stopped { by: stops(by) },
        MergeError::OtherChecks { now } => NotMerged::OtherChecks {
            now: checks_are(now),
        },
        MergeError::OtherReviews { now } => NotMerged::OtherReviews {
            now: reviews_are(now),
        },
        MergeError::Refused { reason } => NotMerged::Refused { reason },
        MergeError::NotKnown { reason } => NotMerged::NotKnown { reason },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use komrade_github::{Answer, AskError, RepositoryName, Spent};
    use komrade_review::PullRequestNumber;

    use super::*;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    /// GitHub that says `found` of every pull request, and `merged` of every merge, which it holds.
    struct GitHub {
        found: Result<Option<komrade_github::Mergeable>, AskError>,
        merged: Result<(), MergeError>,
        merges: Mutex<Vec<Merge>>,
    }

    impl GitHubMerges for &GitHub {
        async fn mergeable(
            &self,
            number: u64,
            repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::Mergeable>> {
            assert_eq!((number, repository.to_string()), (4, "acme/widgets".into()));
            Answer {
                found: self.found.clone().map_err(exn::Exn::new),
                spent: Spent::NotSaid,
            }
        }

        async fn merge(&self, merge: &Merge) -> Result<(), MergeError> {
            self.merges.lock().unwrap().push(merge.clone());
            self.merged.clone()
        }
    }

    fn github(merged: Result<(), MergeError>) -> GitHub {
        GitHub {
            found: Ok(None),
            merged,
            merges: Mutex::default(),
        }
    }

    fn failed() -> std::collections::BTreeSet<String> {
        ["CI / test".to_owned()].into()
    }

    fn pull_request() -> PullRequestId {
        PullRequestId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            number: PullRequestNumber::new(4).unwrap(),
        }
    }

    #[tokio::test]
    async fn whether_it_can_be_merged_is_what_github_says() {
        let said = |head: &str| komrade_github::Mergeable {
            repository: "acme/widgets".into(),
            head: head.into(),
            base: "main".into(),
            method: komrade_github::MergeMethod::Rebase,
            stands: komrade_github::MergeStands::Ready {
                checks: HeadChecksAre::Failed { checks: failed() },
                reviews: ReviewsAre::ChangesRequested,
            },
        };
        let ready = Mergeable {
            head: CommitId::new(HEAD).unwrap(),
            base: BranchName::new("main").unwrap(),
            method: MergeMethod::Rebase,
            stands: MergeStands::Ready {
                checks: ChecksAtMerge::Failed { checks: failed() },
                reviews: ReviewsAtMerge::ChangesRequested,
            },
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
            let github = GitHub {
                found,
                ..github(Ok(()))
            };
            let merging = GitHubMerging::new(&github);
            assert_eq!(merging.mergeable(pull_request()).await, expected);
            assert_eq!(*github.merges.lock().unwrap(), []);
        }
    }

    #[tokio::test]
    async fn a_merge_names_what_i_saw_and_what_github_refuses_is_a_case_each() {
        let reason = || "it said so".to_owned();
        for (merged, expected) in [
            (Ok(()), Ok(())),
            (Err(MergeError::AnotherHead), Err(NotMerged::AnotherHead)),
            (
                Err(MergeError::Stopped {
                    by: komrade_github::StopsMerge::NoRight,
                }),
                Err(NotMerged::Stopped {
                    by: StopsMerge::NoRight,
                }),
            ),
            (
                Err(MergeError::OtherChecks {
                    now: HeadChecksAre::Running,
                }),
                Err(NotMerged::OtherChecks {
                    now: ChecksAtMerge::Running,
                }),
            ),
            (
                Err(MergeError::OtherReviews {
                    now: ReviewsAre::NotSaid,
                }),
                Err(NotMerged::OtherReviews {
                    now: ReviewsAtMerge::NotSaid,
                }),
            ),
            (
                Err(MergeError::MergedAlready { head: HEAD.into() }),
                Err(NotMerged::MergedAlready {
                    head: CommitId::new(HEAD).unwrap(),
                }),
            ),
            (
                Err(MergeError::AnotherBase {
                    now: "release".into(),
                }),
                Err(NotMerged::AnotherBase {
                    now: BranchName::new("release").unwrap(),
                }),
            ),
            (Err(MergeError::NotThere), Err(NotMerged::NoPullRequest)),
            (
                Err(MergeError::Refused { reason: reason() }),
                Err(NotMerged::Refused { reason: reason() }),
            ),
            (
                Err(MergeError::NotAsked {
                    error: AskError::NotSignedIn,
                }),
                Err(NotMerged::NotAnswered {
                    error: FeedError::NotSignedIn,
                }),
            ),
            (
                Err(MergeError::NotKnown { reason: reason() }),
                Err(NotMerged::NotKnown { reason: reason() }),
            ),
        ] {
            let github = github(merged);
            let merging = GitHubMerging::new(&github);
            let what = MergeWhat {
                head: CommitId::new(HEAD).unwrap(),
                base: BranchName::new("main").unwrap(),
                method: MergeMethod::Squash,
                checks: ChecksAtMerge::Failed { checks: failed() },
                reviews: ReviewsAtMerge::ChangesRequested,
            };
            let merged = merging.merge(pull_request(), what);
            assert_eq!(merged.await, expected);
            let sent = Merge {
                repository: RepositoryName {
                    owner: "acme".into(),
                    name: "widgets".into(),
                },
                number: 4,
                head: FullCommitId::new(HEAD).unwrap(),
                base: "main".into(),
                method: komrade_github::MergeMethod::Squash,
                checks: HeadChecksAre::Failed { checks: failed() },
                reviews: ReviewsAre::ChangesRequested,
            };
            assert_eq!(*github.merges.lock().unwrap(), [sent]);
        }
    }
}
