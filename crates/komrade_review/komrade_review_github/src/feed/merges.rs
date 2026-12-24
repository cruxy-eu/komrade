//! The branches that review looks for merges of, and what GitHub says of them, in the words of each.

use komrade_github::{HeadBranch, RepositoryName, UnmergedPullRequest};
use komrade_review::{
    BranchName, ChangeId, CommitId, ForgeHost, MergedBranch, MergedDetails, MergedPullRequest,
    PullRequestNumber, Unmerged, UnmergedState,
};

/// The branch of `change`, as GitHub names it.
pub(crate) fn head_branch(change: &ChangeId) -> HeadBranch {
    HeadBranch {
        repository: RepositoryName {
            owner: change.repository.owner().to_owned(),
            name: change.repository.name().to_owned(),
        },
        branch: change.branch.as_str().to_owned(),
    }
}

/// The default branch of the repository that `found` is about, as review names it, when GitHub said which it is.
pub(crate) fn default_branch(
    host: &ForgeHost,
    found: &komrade_github::MergedBranch,
) -> Option<ChangeId> {
    Some(ChangeId {
        repository: format!("{host}/{}", found.branch.repository).parse().ok()?,
        branch: BranchName::new(found.default_branch.as_deref()?).ok()?,
    })
}

/// What was merged from a branch on the forge of `host`.
/// It is `None` when GitHub names something that review has no word for.
pub(crate) fn merged_branch(
    host: &ForgeHost,
    found: &komrade_github::MergedBranch,
) -> Option<MergedBranch> {
    let pull_requests = found
        .pull_requests
        .iter()
        .map(|merged| {
            Some(MergedPullRequest {
                number: PullRequestNumber::new(merged.number).ok()?,
                head: CommitId::new(&merged.head_commit).ok()?,
                at: merged.merged_at,
                details: Some(MergedDetails {
                    title: merged.title.clone(),
                    base: BranchName::new(&merged.base).ok()?,
                    url: merged.url.clone(),
                }),
            })
        })
        .collect::<Option<_>>()?;
    let newest = |of: &[UnmergedPullRequest]| of.iter().max_by_key(|it| it.number).cloned();
    let unmerged = match (newest(&found.open), newest(&found.closed)) {
        (Some(open), _) if open.draft => Some(unmerged(&open, UnmergedState::Draft)?),
        (Some(open), _) => Some(unmerged(&open, UnmergedState::Open)?),
        (None, Some(closed)) => Some(unmerged(&closed, UnmergedState::Closed)?),
        (None, None) => None,
    };
    Some(MergedBranch {
        change: ChangeId {
            repository: format!("{host}/{}", found.branch.repository).parse().ok()?,
            branch: BranchName::new(&found.branch.branch).ok()?,
        },
        pull_requests,
        unmerged,
    })
}

/// `found` in the words of review, or `None` when GitHub names something that review has no word for.
fn unmerged(found: &UnmergedPullRequest, state: UnmergedState) -> Option<Unmerged> {
    Some(Unmerged {
        number: PullRequestNumber::new(found.number).ok()?,
        state,
        title: found.title.clone(),
        base: BranchName::new(&found.base).ok()?,
        url: found.url.clone(),
    })
}
