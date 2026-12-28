//! What has a number on GitHub, in the words of review.

use komrade_github::{Item, ItemState, NumberIn, RepositoryName, TitlesPage};
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    BranchName, Extent, ForgeHost, ForgeItem, FoundTitles, IssueState, ItemKind, PullRequestState,
};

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
    let (repository, item) = match found {
        NumberIn::Item { repository, item } => (named(host, &repository)?, item),
        NumberIn::Nothing { repository } => return Some((named(host, &repository)?, None)),
        NumberIn::NotReadable { .. } => return None,
    };
    let item = forge_item(repository.clone(), number, item)?;
    Some((repository, Some(item)))
}

/// What GitHub found under some words of a title, on the forge of `host`, without what review has no word for.
pub(crate) fn titles_in(host: &ForgeHost, page: TitlesPage) -> FoundTitles {
    let titled = page.titled.into_iter().filter_map(|found| {
        let number = ItemNumber::new(found.number).ok()?;
        forge_item(named(host, &found.repository)?, number, found.item)
    });
    FoundTitles {
        items: titled.collect(),
        extent: match page.has_more {
            true => Extent::Newest,
            false => Extent::Everything,
        },
    }
}

fn named(host: &ForgeHost, name: &RepositoryName) -> Option<Repository> {
    format!("{host}/{name}").parse().ok()
}

/// `item` in the words of review, or `None` when a branch of it is none there.
fn forge_item(repository: Repository, number: ItemNumber, item: Item) -> Option<ForgeItem> {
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
    Some(ForgeItem {
        repository,
        number,
        title: item.title,
        author: item.author,
        kind,
    })
}
