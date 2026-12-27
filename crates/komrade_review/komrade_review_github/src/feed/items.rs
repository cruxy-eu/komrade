//! What has a number on GitHub, in the words of review.

use komrade_github::{ItemState, NumberIn, RepositoryName};
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{BranchName, ForgeHost, ForgeItem, IssueState, ItemKind, PullRequestState};

/// `repository`, as GitHub names it.
pub(crate) fn name_of(repository: &Repository) -> RepositoryName {
    RepositoryName {
        owner: repository.owner().to_owned(),
        name: repository.name().to_owned(),
    }
}

/// What has `number` in the repository of `found`, on the forge of `host`.
/// It is `None` when GitHub says nothing of that repository, or names something that review has no word for.
pub(crate) fn item_in(
    host: &ForgeHost,
    number: ItemNumber,
    found: NumberIn,
) -> Option<(Repository, Option<ForgeItem>)> {
    let named = |name: RepositoryName| format!("{host}/{name}").parse::<Repository>().ok();
    let (repository, item) = match found {
        NumberIn::Item { repository, item } => (named(repository)?, item),
        NumberIn::Nothing { repository } => return Some((named(repository)?, None)),
        NumberIn::NotReadable { .. } => return None,
    };
    let kind = match item.kind {
        komrade_github::ItemKind::Issue => ItemKind::Issue {
            state: match item.state {
                ItemState::Open => IssueState::Open,
                ItemState::Closed | ItemState::Merged => IssueState::Closed,
            },
        },
        komrade_github::ItemKind::PullRequest {
            draft,
            head,
            base,
            from_fork,
        } => ItemKind::PullRequest {
            state: match item.state {
                ItemState::Open if draft => PullRequestState::Draft,
                ItemState::Open => PullRequestState::Open,
                ItemState::Merged => PullRequestState::Merged,
                ItemState::Closed => PullRequestState::Closed,
            },
            head: BranchName::new(&head).ok()?,
            base: BranchName::new(&base).ok()?,
            from_fork,
        },
    };
    let item = ForgeItem {
        repository: repository.clone(),
        number,
        title: item.title,
        author: item.author,
        kind,
    };
    Some((repository, Some(item)))
}
