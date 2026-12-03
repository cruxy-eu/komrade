//! What review knows of the branches of every repository, and how they are stacked.

use std::collections::BTreeMap;

use crate::change::ChangeId;
use crate::pull_request::PullRequestSummary;
use crate::row::StackPlace;
use crate::vocabulary::BranchName;

/// A branch that review knows: one that a row names, or the head of a delivered pull request.
#[derive(Debug, Clone, Default)]
struct Known {
    /// The branch it is compared with: the base of its pull request, and what a row says of it otherwise.
    base: Option<BranchName>,
    pull_request: Option<PullRequestSummary>,
}

/// The branches review knows, each with its pull request and its base, and which is stacked on which.
///
/// A branch is stacked on its base when that one is known and has a base itself.
/// A branch whose base is not known is a trunk as far as review can tell, as `main` is:
/// nothing is stacked on it, or every branch of a repository would hang under its `main`.
/// A cycle is cut: of the branches whose bases name each other, the one that sorts first is stacked on nothing.
#[derive(Debug, Clone, Default)]
pub(crate) struct Branches {
    known: BTreeMap<ChangeId, Known>,
    parents: BTreeMap<ChangeId, ChangeId>,
}

impl Branches {
    /// What the pull requests of the forges and the branches that rows name make known.
    ///
    /// `pull_requests` are in the order of their numbers within a repository:
    /// of two from one branch, into two bases, the one with the lowest number is the branch's.
    /// A pull request from a fork has its head branch in another repository, and does not count.
    /// Neither does one whose base is its own head branch.
    pub(crate) fn new<'a>(
        pull_requests: impl IntoIterator<Item = &'a PullRequestSummary>,
        named: impl IntoIterator<Item = (&'a ChangeId, Option<&'a BranchName>)>,
    ) -> Self {
        let mut known: BTreeMap<ChangeId, Known> = BTreeMap::new();
        for pull_request in pull_requests {
            if pull_request.from_fork || pull_request.base == pull_request.head {
                continue;
            }
            let change = ChangeId {
                repository: pull_request.repository.clone(),
                branch: pull_request.head.clone(),
            };
            known.entry(change).or_insert_with(|| Known {
                base: Some(pull_request.base.clone()),
                pull_request: Some(pull_request.clone()),
            });
        }
        for (change, base) in named {
            let branch = known.entry(change.clone()).or_default();
            if branch.base.is_none() {
                branch.base = base.filter(|base| **base != change.branch).cloned();
            }
        }
        let parents = parents(&known);
        Self { known, parents }
    }

    /// The pull request of a branch, as the forge of its repository last delivered it.
    pub(crate) fn pull_request(&self, change: &ChangeId) -> Option<&PullRequestSummary> {
        self.known.get(change)?.pull_request.as_ref()
    }

    /// The branch that a branch is compared with, when it is known.
    pub(crate) fn base(&self, change: &ChangeId) -> Option<&BranchName> {
        self.known.get(change)?.base.as_ref()
    }

    /// The branches that `change` is stacked on, the nearest first.
    pub(crate) fn below(&self, change: &ChangeId) -> Vec<&ChangeId> {
        std::iter::successors(self.parents.get(change), |below| self.parents.get(*below)).collect()
    }

    /// The branches that are stacked on `change` itself:
    /// by the number of their pull request, and the ones without after them, by branch.
    pub(crate) fn stacked_on(&self, change: &ChangeId) -> Vec<&ChangeId> {
        let mut stacked: Vec<&ChangeId> = self
            .parents
            .iter()
            .filter(|(_, parent)| *parent == change)
            .map(|(child, _)| child)
            .collect();
        stacked.sort_by_key(|child| {
            let number = self.pull_request(child).map(|pr| pr.number);
            (number.is_none(), number, *child)
        });
        stacked
    }

    /// The place of `change` in its stack, or `None` for a branch that is stacked on nothing and has nothing
    /// stacked on it.
    ///
    /// It is the forge's, when the forge keeps the pull request of the branch in a stack.
    /// Otherwise it is counted over the tree of the bases, from its root down, each branch before the ones
    /// stacked on it.
    pub(crate) fn place(&self, change: &ChangeId) -> Option<StackPlace> {
        let kept = self
            .pull_request(change)
            .and_then(|pull_request| pull_request.stack.as_ref());
        if let Some(stack) = kept {
            return Some(StackPlace {
                position: stack.position,
                size: stack.size,
                id: Some(stack.id.clone()),
            });
        }
        let root = self.below(change).last().copied().unwrap_or(change);
        let stack = self.with_the_stacked(root);
        let at = stack.iter().position(|branch| *branch == change)?;
        let counted = |branches: usize| u32::try_from(branches).unwrap_or(u32::MAX);
        (stack.len() > 1).then(|| StackPlace {
            position: counted(at + 1),
            size: counted(stack.len()),
            id: None,
        })
    }

    /// `change` and every branch that is stacked on it, at any depth: each before the ones stacked on it.
    fn with_the_stacked<'a>(&'a self, change: &'a ChangeId) -> Vec<&'a ChangeId> {
        let mut stack = vec![change];
        for stacked in self.stacked_on(change) {
            stack.extend(self.with_the_stacked(stacked));
        }
        stack
    }
}

fn parents(known: &BTreeMap<ChangeId, Known>) -> BTreeMap<ChangeId, ChangeId> {
    let mut parents: BTreeMap<ChangeId, ChangeId> = known
        .iter()
        .filter_map(|(change, branch)| {
            let parent = ChangeId {
                repository: change.repository.clone(),
                branch: branch.base.clone()?,
            };
            known.get(&parent)?.base.as_ref()?;
            Some((change.clone(), parent))
        })
        .collect();
    for start in known.keys() {
        let mut path: Vec<ChangeId> = Vec::new();
        let mut at = start.clone();
        loop {
            if let Some(entered) = path.iter().position(|change| *change == at) {
                if let Some(first) = path[entered..].iter().min() {
                    parents.remove(first);
                }
                break;
            }
            let parent = parents.get(&at).cloned();
            path.push(at);
            match parent {
                Some(parent) => at = parent,
                None => break,
            }
        }
    }
    parents
}
