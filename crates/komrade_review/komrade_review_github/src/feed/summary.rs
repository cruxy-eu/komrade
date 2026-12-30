//! What GitHub says of a pull request, in review's words.

use komrade_github::OpenPullRequest;
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, CheckCounts, Checks, CommitId, Concern, FetchSource, ForgeHost, ForgeStack,
    PullRequestNumber, PullRequestSummary,
};

/// The summary of a pull request on the forge of `host`.
///
/// It is `None` when GitHub names something that review has no word for, such as a branch with a space:
/// git allows none of those, so such a pull request is left out.
pub(crate) fn summary(
    host: &ForgeHost,
    pull_request: &OpenPullRequest,
    concern: Concern,
) -> Option<PullRequestSummary> {
    let repository: Repository = format!("{host}/{}", pull_request.repository).parse().ok()?;
    Some(PullRequestSummary {
        repository,
        number: PullRequestNumber::new(pull_request.number).ok()?,
        title: pull_request.title.clone(),
        author: pull_request.author.clone(),
        draft: pull_request.draft,
        head: BranchName::new(&pull_request.head).ok()?,
        head_commit: CommitId::new(&pull_request.head_commit).ok()?,
        base: BranchName::new(&pull_request.base).ok()?,
        from_fork: pull_request.from_fork,
        checks: match pull_request.checks {
            Some(checks) => Checks::Counted(CheckCounts {
                passed: checks.passed,
                failed: checks.failed,
                running: checks.running,
            }),
            None => Checks::NotSaid,
        },
        updated_at: pull_request.updated_at,
        url: pull_request.url.clone(),
        concern: Some(concern),
        fetch: FetchSource {
            address: pull_request.clone_url.clone(),
            head_ref: pull_request.head_ref(),
        },
        stack: pull_request.stack.as_ref().map(|place| ForgeStack {
            id: place.stack.clone(),
            position: place.position,
            size: place.size,
        }),
    })
}
