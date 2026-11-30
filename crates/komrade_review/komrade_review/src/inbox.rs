//! The inbox: the changes that concern me, as stacks, grouped by repository.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use komrade_kernel::Repository;

use crate::change::Change;
use crate::stack;
use crate::vocabulary::BranchName;
use crate::watching::ForgeStatus;

/// Why a change is in the inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// One of my checkouts has its branch.
    Mine,
    /// It is stacked on a change of mine, at any depth, and no checkout of mine has its branch.
    Stacked,
    /// A change of mine is stacked on it, at any depth: it is there so the stack is whole.
    Below,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Mine => "mine",
            Self::Stacked => "stacked",
            Self::Below => "below",
        })
    }
}

/// A change of the inbox, at its place in its stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub change: Change,
    pub reason: Reason,
    /// The entries stacked on it: by the number of their pull request, and the ones without after them, by branch.
    pub children: Vec<Entry>,
}

/// The stacks of one repository that has a change in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub repository: Repository,
    pub status: ForgeStatus,
    /// The root of each stack: by the number of its pull request, and the ones without after them, by branch.
    pub stacks: Vec<Entry>,
}

/// The changes that concern me, one group for each repository, by repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inbox {
    pub groups: Vec<Group>,
}

impl Inbox {
    /// Picks what concerns me from the changes, and arranges it.
    pub(crate) fn build(
        changes: impl IntoIterator<Item = Change>,
        status: impl Fn(&Repository) -> ForgeStatus,
    ) -> Self {
        let mut by_repository: BTreeMap<Repository, BTreeMap<BranchName, Change>> = BTreeMap::new();
        for change in changes {
            by_repository
                .entry(change.id().repository.clone())
                .or_default()
                .insert(change.id().branch.clone(), change);
        }
        let groups = by_repository
            .into_iter()
            .filter_map(|(repository, changes)| {
                let stacks = stacks(changes);
                (!stacks.is_empty()).then(|| Group {
                    status: status(&repository),
                    repository,
                    stacks,
                })
            })
            .collect();
        Self { groups }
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

/// The stacks of the changes of one repository that concern me.
fn stacks(mut changes: BTreeMap<BranchName, Change>) -> Vec<Entry> {
    let parents = stack::parents(&changes);
    let mut children: BTreeMap<&BranchName, Vec<&BranchName>> = BTreeMap::new();
    for (child, parent) in &parents {
        children.entry(parent).or_default().push(child);
    }

    let mut reasons: BTreeMap<BranchName, Reason> = changes
        .iter()
        .filter(|(_, change)| !change.checkouts().is_empty())
        .map(|(branch, _)| (branch.clone(), Reason::Mine))
        .collect();
    let mut above: Vec<&BranchName> = reasons.keys().collect();
    let mut stacked = BTreeSet::new();
    while let Some(branch) = above.pop() {
        for child in children.get(branch).into_iter().flatten() {
            if !reasons.contains_key(*child) && stacked.insert((*child).clone()) {
                above.push(child);
            }
        }
    }
    let mut below = BTreeSet::new();
    for branch in reasons.keys() {
        let mut at = branch;
        while let Some(parent) = parents.get(at) {
            if !reasons.contains_key(parent) && !stacked.contains(parent) {
                below.insert(parent.clone());
            }
            at = parent;
        }
    }
    reasons.extend(stacked.into_iter().map(|branch| (branch, Reason::Stacked)));
    reasons.extend(below.into_iter().map(|branch| (branch, Reason::Below)));

    let roots: Vec<BranchName> = reasons
        .keys()
        .filter(|branch| {
            !parents
                .get(*branch)
                .is_some_and(|parent| reasons.contains_key(parent))
        })
        .cloned()
        .collect();
    let children: BTreeMap<BranchName, Vec<BranchName>> = children
        .into_iter()
        .map(|(parent, children)| (parent.clone(), children.into_iter().cloned().collect()))
        .collect();
    let mut stacks: Vec<Entry> = roots
        .iter()
        .filter_map(|root| entry(root, &mut changes, &children, &reasons))
        .collect();
    stacks.sort_by(in_order);
    stacks
}

/// The entry of a branch that concerns me, with the entries stacked on it.
fn entry(
    branch: &BranchName,
    changes: &mut BTreeMap<BranchName, Change>,
    children: &BTreeMap<BranchName, Vec<BranchName>>,
    reasons: &BTreeMap<BranchName, Reason>,
) -> Option<Entry> {
    let reason = *reasons.get(branch)?;
    let change = changes.remove(branch)?;
    let mut stacked: Vec<Entry> = children
        .get(branch)
        .into_iter()
        .flatten()
        .filter_map(|child| entry(child, changes, children, reasons))
        .collect();
    stacked.sort_by(in_order);
    Some(Entry {
        change,
        reason,
        children: stacked,
    })
}

/// By the number of their pull request, and the ones without after them, by branch.
fn in_order(one: &Entry, other: &Entry) -> std::cmp::Ordering {
    let key = |entry: &Entry| {
        (
            entry.change.pull_request().map(|pr| pr.number).is_none(),
            entry.change.pull_request().map(|pr| pr.number),
            entry.change.id().branch.clone(),
        )
    };
    key(one).cmp(&key(other))
}

/// The inbox as text: each group with its status, and each entry under its parent with its reason.
///
/// ```text
/// example.com/acme/widgets: current at 2026-11-30T09:00:00Z
///   feature/one: mine #1 ↑2 ✎
///     feature/two: stacked #2
/// ```
impl fmt::Display for Inbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for group in &self.groups {
            writeln!(f, "{}: {}", group.repository, group.status)?;
            for stack in &group.stacks {
                write_entry(f, stack, 1)?;
            }
        }
        Ok(())
    }
}

fn write_entry(f: &mut fmt::Formatter<'_>, entry: &Entry, depth: usize) -> fmt::Result {
    write!(
        f,
        "{:indent$}{}: {}",
        "",
        entry.change.id().branch,
        entry.reason,
        indent = depth * 2
    )?;
    if let Some(pr) = entry.change.pull_request() {
        write!(f, " {}", pr.number)?;
    }
    if let Some(state) = entry.change.local() {
        if state.unpushed > 0 {
            write!(f, " ↑{}", state.unpushed)?;
        }
        if state.uncommitted {
            f.write_str(" ✎")?;
        }
    }
    writeln!(f)?;
    for child in &entry.children {
        write_entry(f, child, depth + 1)?;
    }
    Ok(())
}
