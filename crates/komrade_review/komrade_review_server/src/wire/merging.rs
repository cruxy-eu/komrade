//! Merging as the wire has it.

use komrade_review::{
    BranchName, CanMergeError, ChangeId, ChecksAtMerge, CommitId, FailedChecks, FeedError,
    MergeError, MergeMethod, MergeStands, MergeWhat, Mergeable, Request, ReviewsAtMerge,
    StopsMerge,
};
use komrade_review_api as api;

/// What `merge` asks for.
///
/// # Errors
///
/// Its branch is none that git has, so review knows no such change. Its head is no commit, or its base no branch, so the
/// pull request is not at them. Or nobody here knows its method.
pub(crate) fn merge(merge: api::Merge) -> Result<Request, api::MergeError> {
    let api::Merge {
        repository,
        branch,
        head,
        base,
        method,
        checks,
        reviews,
    } = merge;
    let Ok(name) = BranchName::new(&branch) else {
        return Err(api::MergeError::UnknownChange { repository, branch });
    };
    let Ok(commit) = CommitId::new(&head) else {
        return Err(api::MergeError::AnotherHead { head, now: None });
    };
    let Ok(into) = BranchName::new(&base) else {
        return Err(api::MergeError::AnotherBase { base, now: None });
    };
    Ok(Request::Merge {
        change: ChangeId {
            repository,
            branch: name,
        },
        what: MergeWhat {
            head: commit,
            base: into,
            method: match method {
                api::MergeMethod::Merge => MergeMethod::Merge,
                api::MergeMethod::Squash => MergeMethod::Squash,
                api::MergeMethod::Rebase => MergeMethod::Rebase,
                api::MergeMethod::Unknown => return Err(api::MergeError::UnknownMethod),
            },
            checks: match checks {
                api::ChecksAtMerge::NoChecks => ChecksAtMerge::NoChecks,
                api::ChecksAtMerge::Passed => ChecksAtMerge::Passed,
                api::ChecksAtMerge::Failed(failed) => ChecksAtMerge::Failed(seen_failed(failed)),
                api::ChecksAtMerge::Running(failed) => ChecksAtMerge::Running(seen_failed(failed)),
                api::ChecksAtMerge::NotSaid => ChecksAtMerge::NotSaid,
            },
            reviews: match reviews {
                api::ReviewsAtMerge::NoneAgainst => ReviewsAtMerge::NoneAgainst,
                api::ReviewsAtMerge::ChangesRequested => ReviewsAtMerge::ChangesRequested,
                api::ReviewsAtMerge::NotSaid => ReviewsAtMerge::NotSaid,
            },
        },
    })
}

/// What `can-merge` asks for.
///
/// # Errors
///
/// Its branch is none that git has, so review knows no such change.
pub(crate) fn can_merge(ask: api::CanMerge) -> Result<Request, api::CanMergeError> {
    let api::CanMerge { repository, branch } = ask;
    match BranchName::new(&branch) {
        Ok(branch) => Ok(Request::CanMerge {
            change: ChangeId { repository, branch },
        }),
        Err(_) => Err(api::CanMergeError::UnknownChange { repository, branch }),
    }
}

pub(crate) fn mergeable(mergeable: Mergeable) -> api::Mergeable {
    api::Mergeable {
        head: mergeable.head.to_string(),
        base: mergeable.base.to_string(),
        method: match mergeable.method {
            MergeMethod::Merge => api::MergeMethod::Merge,
            MergeMethod::Squash => api::MergeMethod::Squash,
            MergeMethod::Rebase => api::MergeMethod::Rebase,
        },
        stands: match mergeable.stands {
            MergeStands::Ready { checks, reviews } => api::MergeStands::Ready {
                checks: said_checks(checks),
                reviews: said_reviews(reviews),
            },
            MergeStands::Merged => api::MergeStands::Merged,
            MergeStands::Stopped { by } => api::MergeStands::Stopped { by: stops(by) },
        },
    }
}

fn seen_failed(failed: api::FailedChecks) -> FailedChecks {
    let api::FailedChecks { named, unnamed } = failed;
    FailedChecks { named, unnamed }
}

fn said_failed(failed: FailedChecks) -> api::FailedChecks {
    let FailedChecks { named, unnamed } = failed;
    api::FailedChecks { named, unnamed }
}

fn said_checks(checks: ChecksAtMerge) -> api::ChecksAtMerge {
    match checks {
        ChecksAtMerge::NoChecks => api::ChecksAtMerge::NoChecks,
        ChecksAtMerge::NotSaid => api::ChecksAtMerge::NotSaid,
        ChecksAtMerge::Passed => api::ChecksAtMerge::Passed,
        ChecksAtMerge::Failed(failed) => api::ChecksAtMerge::Failed(said_failed(failed)),
        ChecksAtMerge::Running(failed) => api::ChecksAtMerge::Running(said_failed(failed)),
    }
}

fn said_reviews(reviews: ReviewsAtMerge) -> api::ReviewsAtMerge {
    match reviews {
        ReviewsAtMerge::NoneAgainst => api::ReviewsAtMerge::NoneAgainst,
        ReviewsAtMerge::ChangesRequested => api::ReviewsAtMerge::ChangesRequested,
        ReviewsAtMerge::NotSaid => api::ReviewsAtMerge::NotSaid,
    }
}

fn stops(by: StopsMerge) -> api::StopsMerge {
    match by {
        StopsMerge::Closed => api::StopsMerge::Closed,
        StopsMerge::NoRight => api::StopsMerge::NoRight,
        StopsMerge::Draft => api::StopsMerge::Draft,
        StopsMerge::Conflicts => api::StopsMerge::Conflicts,
        StopsMerge::Behind => api::StopsMerge::Behind,
        StopsMerge::Queue => api::StopsMerge::Queue,
        StopsMerge::ChangesRequested => api::StopsMerge::ChangesRequested,
        StopsMerge::ReviewMissing => api::StopsMerge::ReviewMissing,
        StopsMerge::ChecksFailed => api::StopsMerge::ChecksFailed,
        StopsMerge::ChecksRunning => api::StopsMerge::ChecksRunning,
        StopsMerge::Rule => api::StopsMerge::Rule,
        StopsMerge::NotKnownYet => api::StopsMerge::NotKnownYet,
    }
}

pub(crate) fn can_merge_error(error: CanMergeError) -> api::CanMergeError {
    match error {
        CanMergeError::UnknownChange { change } => api::CanMergeError::UnknownChange {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        CanMergeError::NoPullRequest { change } => api::CanMergeError::NoPullRequest {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        CanMergeError::ForgeCannotMerge => api::CanMergeError::ForgeCannotMerge,
        CanMergeError::NotAnswered {
            error: FeedError::SwitchedOff,
        } => api::CanMergeError::SwitchedOff,
        CanMergeError::NotAnswered { error } => api::CanMergeError::NotAnswered {
            reason: error.to_string(),
        },
    }
}

pub(crate) fn merge_error(error: MergeError) -> api::MergeError {
    match error {
        MergeError::UnknownChange { change } => api::MergeError::UnknownChange {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        MergeError::NoPullRequest { change } => api::MergeError::NoPullRequest {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        MergeError::ForgeCannotMerge => api::MergeError::ForgeCannotMerge,
        MergeError::AnotherHead { head, now } => api::MergeError::AnotherHead {
            head: head.to_string(),
            now: now.map(|it| it.to_string()),
        },
        MergeError::AnotherBase { base, now } => api::MergeError::AnotherBase {
            base: base.to_string(),
            now: Some(now.to_string()),
        },
        MergeError::MergedAlready { head } => api::MergeError::MergedAlready {
            head: head.to_string(),
        },
        MergeError::Stopped { by } => api::MergeError::Stopped { by: stops(by) },
        MergeError::OtherChecks { now } => api::MergeError::OtherChecks {
            now: said_checks(now),
        },
        MergeError::OtherReviews { now } => api::MergeError::OtherReviews {
            now: said_reviews(now),
        },
        MergeError::OnItsWay => api::MergeError::OnItsWay,
        MergeError::Refused { reason } => api::MergeError::Refused { reason },
        MergeError::NotAnswered {
            error: FeedError::SwitchedOff,
        } => api::MergeError::SwitchedOff,
        MergeError::NotAnswered { error } => api::MergeError::NotAnswered {
            reason: error.to_string(),
        },
        MergeError::NotKnown { reason } => api::MergeError::NotKnown { reason },
    }
}
