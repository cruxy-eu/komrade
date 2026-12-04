//! How the inbox is listed: which rows a filter and a search keep, and in which order they come.
//!
//! An item is a row of a group, with everything under it: a worktree with its stack.
//! A filter and a search keep an item whole or leave it out whole, so a stack is never torn.

use komrade_hq_shell::PullRequestRef;
use komrade_kernel::SessionId;
use komrade_review_api::{Attachment, Group, Inbox, PullRequest, Row};

/// Which items of the inbox are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    /// Every item.
    #[default]
    All,
    /// The items that have a pull request, on their own row or on one under it.
    PullRequests,
}

/// What a row has attached, by kind. A row may have none of them.
pub(crate) trait Attached {
    fn pull_request(&self) -> Option<&PullRequest>;
    /// What names its pull request anywhere: the repository of the branch it names, and the number of the pull
    /// request. A row that names no branch has none.
    fn pull_request_ref(&self) -> Option<PullRequestRef>;
    fn session(&self) -> Option<&SessionId>;
    fn worktree(&self) -> Option<&str>;
    /// The branch it names, and the branch that one is compared with.
    fn branch(&self) -> Option<(&str, Option<&str>)>;
    /// The place of its branch in its stack, and how many branches that stack has.
    fn stack(&self) -> Option<(u32, u32)>;
}

impl Attached for Row {
    fn pull_request(&self) -> Option<&PullRequest> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::PullRequest(pull_request) => Some(pull_request),
                _ => None,
            })
    }

    fn pull_request_ref(&self) -> Option<PullRequestRef> {
        let repository = self
            .attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Branch { repository, .. } => Some(repository),
                _ => None,
            })?;
        Some(PullRequestRef {
            repository: repository.clone(),
            number: self.pull_request()?.number,
        })
    }

    fn session(&self) -> Option<&SessionId> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Session { id } => Some(id),
                _ => None,
            })
    }

    fn worktree(&self) -> Option<&str> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Worktree { path } => Some(path.as_str()),
                _ => None,
            })
    }

    fn branch(&self) -> Option<(&str, Option<&str>)> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Branch { branch, base, .. } => Some((branch.as_str(), base.as_deref())),
                _ => None,
            })
    }

    fn stack(&self) -> Option<(u32, u32)> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Stack { position, size, .. } => Some((*position, *size)),
                _ => None,
            })
    }
}

/// A row and every row under it, the row first and each row before the ones under it.
pub(crate) fn with_rows_under(row: &Row) -> Vec<&Row> {
    let mut rows = vec![row];
    for child in &row.children {
        rows.extend(with_rows_under(child));
    }
    rows
}

/// The words of a search, in lower case. A search with no word keeps every item.
pub(crate) fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Whether one row has every word, in any order, in what a search reads of it:
/// its title, the number, the title and the author of its pull request, its branch, and the title of its group.
fn has_words(group: &Group, row: &Row, words: &[String]) -> bool {
    let mut read = vec![row.title.to_lowercase()];
    read.extend(group.title.as_deref().map(str::to_lowercase));
    read.extend(row.branch().map(|(branch, _)| branch.to_lowercase()));
    if let Some(pull_request) = row.pull_request() {
        read.push(format!("#{}", pull_request.number));
        read.push(pull_request.title.to_lowercase());
        read.push(pull_request.author.to_lowercase());
    }
    words
        .iter()
        .all(|word| read.iter().any(|text| text.contains(word.as_str())))
}

/// The groups that are listed, each with the items that `filter` and the `words` of a search keep.
/// A group with no item left is not listed.
pub(crate) fn listed<'a>(
    inbox: &'a Inbox,
    filter: Filter,
    words: &[String],
) -> Vec<(&'a Group, Vec<&'a Row>)> {
    inbox
        .groups
        .iter()
        .map(|group| {
            let items = group
                .rows
                .iter()
                .filter(|item| {
                    let rows = with_rows_under(item);
                    let passes = match filter {
                        Filter::All => true,
                        Filter::PullRequests => rows.iter().any(|row| row.pull_request().is_some()),
                    };
                    passes && rows.iter().any(|row| has_words(group, row, words))
                })
                .collect::<Vec<_>>();
            (group, items)
        })
        .filter(|(_, items)| !items.is_empty())
        .collect()
}

/// The names of the listed rows, in the order of the list.
pub(crate) fn listed_rows(inbox: &Inbox, filter: Filter, words: &[String]) -> Vec<String> {
    listed(inbox, filter, words)
        .into_iter()
        .flat_map(|(_, items)| items)
        .flat_map(with_rows_under)
        .map(|row| row.id.clone())
        .collect()
}

/// Every row of the inbox, listed or not.
pub(crate) fn every_row(inbox: &Inbox) -> impl Iterator<Item = &Row> {
    inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .flat_map(with_rows_under)
}
