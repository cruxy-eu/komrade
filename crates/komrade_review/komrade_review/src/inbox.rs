//! The inbox: my checkouts as changes, in stacks, grouped by repository, and the sources it is built from.

use std::collections::BTreeMap;

use komrade_kernel::Repository;

use crate::change::Change;
use crate::source::Source;
use crate::stack;
use crate::vocabulary::BranchName;

/// A change of the inbox, at its place in its stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub change: Change,
    /// The entries stacked on it: by the number of their pull request, and the ones without after them, by branch.
    pub children: Vec<Entry>,
}

/// The stacks of one repository that has a change in the inbox. A group groups, and says nothing of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub repository: Repository,
    /// The root of each stack: by the number of its pull request, and the ones without after them, by branch.
    pub stacks: Vec<Entry>,
}

/// The changes of my checkouts, one group for each repository, by repository,
/// and the sources they were learned from, each with how current it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inbox {
    /// The sessions first, and then each forge, by host.
    pub sources: Vec<Source>,
    pub groups: Vec<Group>,
}

impl Inbox {
    /// Arranges the changes, under the sources they were learned from.
    pub(crate) fn build(sources: Vec<Source>, changes: impl IntoIterator<Item = Change>) -> Self {
        let mut by_repository: BTreeMap<Repository, BTreeMap<BranchName, Change>> = BTreeMap::new();
        for change in changes {
            by_repository
                .entry(change.id().repository.clone())
                .or_default()
                .insert(change.id().branch.clone(), change);
        }
        let groups = by_repository
            .into_iter()
            .map(|(repository, changes)| Group {
                repository,
                stacks: stacks(changes),
            })
            .collect();
        Self { sources, groups }
    }

    /// Every entry, each before its children.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        let mut pending: Vec<&Entry> = self
            .groups
            .iter()
            .rev()
            .flat_map(|group| group.stacks.iter().rev())
            .collect();
        std::iter::from_fn(move || {
            let entry = pending.pop()?;
            pending.extend(entry.children.iter().rev());
            Some(entry)
        })
    }
}

/// The stacks of the changes of one repository.
fn stacks(mut changes: BTreeMap<BranchName, Change>) -> Vec<Entry> {
    let parents = stack::parents(&changes);
    let mut children: BTreeMap<BranchName, Vec<BranchName>> = BTreeMap::new();
    for (child, parent) in &parents {
        children
            .entry(parent.clone())
            .or_default()
            .push(child.clone());
    }
    let roots: Vec<BranchName> = changes
        .keys()
        .filter(|branch| !parents.contains_key(*branch))
        .cloned()
        .collect();
    let mut stacks: Vec<Entry> = roots
        .iter()
        .filter_map(|root| entry(root, &mut changes, &children))
        .collect();
    stacks.sort_by(in_order);
    stacks
}

/// The entry of a branch, with the entries stacked on it.
fn entry(
    branch: &BranchName,
    changes: &mut BTreeMap<BranchName, Change>,
    children: &BTreeMap<BranchName, Vec<BranchName>>,
) -> Option<Entry> {
    let change = changes.remove(branch)?;
    let mut stacked: Vec<Entry> = children
        .get(branch)
        .into_iter()
        .flatten()
        .filter_map(|child| entry(child, changes, children))
        .collect();
    stacked.sort_by(in_order);
    Some(Entry {
        change,
        children: stacked,
    })
}

/// By the number of their pull request, and the ones without after them, by branch.
fn in_order(one: &Entry, other: &Entry) -> std::cmp::Ordering {
    let key = |entry: &Entry| {
        let number = entry.change.pull_request().map(|pr| pr.number);
        (number.is_none(), number, entry.change.id().branch.clone())
    };
    key(one).cmp(&key(other))
}
