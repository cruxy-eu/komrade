//! The changes review knows, and how they are stacked.

use std::collections::BTreeMap;

use crate::change::ChangeId;
use crate::checkout::{LocalHead, StatedBranch};
use crate::pull_request::{Checks, PullRequestSummary};
use crate::vocabulary::{BranchName, CommitId, PullRequestNumber};

/// The place of a change in its stack: the changes that are stacked on each other, from a trunk up.
///
/// It is what the forge says of the pull request of the change, when the forge keeps stacks.
/// Otherwise review counts it from the bases of the changes it knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackPlace {
    /// The place in the stack, where 1 is the nearest to the trunk.
    /// Review counts from the root of the stack down, each change before the ones stacked on it.
    pub position: u32,
    /// How many changes the stack has.
    pub size: u32,
    /// What names the stack on its forge, when the forge keeps it as one.
    pub id: Option<String>,
}

/// One change of a stack, with what names it and how it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackedChange {
    pub branch: BranchName,
    /// None for a branch that no forge knows a pull request of.
    pub pull_request: Option<StackedPullRequest>,
}

/// What a stack says of a pull request in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackedPullRequest {
    pub number: PullRequestNumber,
    pub title: String,
    pub draft: bool,
    pub checks: Checks,
}

/// What makes a change known, and what it is compared with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Known {
    /// The branch it is compared with: the base of its pull request, and what a checkout says of it otherwise.
    pub(crate) base: Option<BranchName>,
    /// The one that is the change's.
    pub(crate) pull_request: Option<PullRequestSummary>,
    /// The other open ones from its branch, into other bases, by number. Only the events speak of them.
    pub(crate) others: Vec<PullRequestSummary>,
    /// The commit that a checkout has its branch at, when a source said so.
    pub(crate) local: Option<LocalHead>,
}

/// The changes review knows, each with its pull request and its base, and which is stacked on which.
///
/// A change is known while a checkout has its branch, or a forge has an open pull request of it.
/// A change is stacked on its base when that one is known and has a base itself.
/// A change whose base is not known is a trunk as far as review can tell, as `main` is:
/// nothing is stacked on it, or every branch of a repository would hang under its `main`.
/// A cycle is cut: of the changes whose bases name each other, the one that sorts first is stacked on nothing.
#[derive(Debug, Clone, Default)]
pub(crate) struct KnownChanges {
    known: BTreeMap<ChangeId, Known>,
    parents: BTreeMap<ChangeId, ChangeId>,
}

impl Known {
    /// Every open pull request from its branch.
    pub(crate) fn open(&self) -> impl Iterator<Item = &PullRequestSummary> {
        self.pull_request.iter().chain(&self.others)
    }

    /// Whether `commit` is a head of it now: the one of its pull request, or the one that a checkout has.
    pub(crate) fn is_at(&self, commit: &CommitId) -> bool {
        let pushed = self.pull_request.as_ref().map(|it| &it.head_commit);
        let local = self.local.as_ref().map(|it| &it.commit);
        [pushed, local].contains(&Some(commit))
    }
}

impl KnownChanges {
    /// What the pull requests of the forges and the branches that checkouts have make known.
    ///
    /// `pull_requests` are in the order of their numbers within a repository:
    /// of two from one branch, into two bases, the one with the lowest number is the change's.
    /// A pull request from a fork has its head branch in another repository, and does not count.
    /// Neither does one whose base is its own head branch.
    /// Of the bases and the heads that checkouts state for one branch, the first one of each counts.
    pub(crate) fn new<'a>(
        pull_requests: impl IntoIterator<Item = &'a PullRequestSummary>,
        stated: impl IntoIterator<Item = &'a StatedBranch>,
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
            let branch = known.entry(change).or_default();
            if branch.pull_request.is_some() {
                branch.others.push(pull_request.clone());
            } else {
                branch.base = Some(pull_request.base.clone());
                branch.pull_request = Some(pull_request.clone());
            }
        }
        for StatedBranch { change, base, head } in stated {
            let branch = known.entry(change.clone()).or_default();
            if branch.base.is_none() {
                branch.base = base.clone().filter(|base| *base != change.branch);
            }
            if branch.local.is_none() {
                branch.local = head.clone();
            }
        }
        let parents = parents(&known);
        Self { known, parents }
    }

    /// Every change, by its repository and then by its branch, with what makes it known.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&ChangeId, &Known)> {
        self.known.iter()
    }

    pub(crate) fn get(&self, change: &ChangeId) -> Option<&Known> {
        self.known.get(change)
    }

    /// The pull request of a change, as the forge of its repository last delivered it.
    pub(crate) fn pull_request(&self, change: &ChangeId) -> Option<&PullRequestSummary> {
        self.known.get(change)?.pull_request.as_ref()
    }

    /// The changes that `change` is stacked on, the nearest first.
    pub(crate) fn below(&self, change: &ChangeId) -> Vec<&ChangeId> {
        std::iter::successors(self.parents.get(change), |below| self.parents.get(*below)).collect()
    }

    /// The changes that are stacked on `change` itself:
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

    /// The place of `change` in its stack and every change of that, or `None` for a change that is stacked on nothing and
    /// has nothing stacked on it.
    ///
    /// The changes are those that review knows, from the root down, each before the ones stacked on it. A forge that keeps
    /// the stack can count more of them.
    pub(crate) fn stack(&self, change: &ChangeId) -> Option<(StackPlace, Vec<StackedChange>)> {
        let root = self.below(change).last().copied().unwrap_or(change);
        let stack = self.with_the_stacked(root);
        let place = self.place(change, &stack)?;
        let changes = stack.into_iter().map(|change| StackedChange {
            branch: change.branch.clone(),
            pull_request: self.pull_request(change).map(|it| StackedPullRequest {
                number: it.number,
                title: it.title.clone(),
                draft: it.draft,
                checks: it.checks,
            }),
        });
        Some((place, changes.collect()))
    }

    /// The place of `change` in `stack`, which is its own.
    ///
    /// It is the forge's, when the forge keeps the pull request of the change in a stack.
    /// Otherwise it is counted over the tree of the bases, from its root down, each change before the ones
    /// stacked on it.
    fn place(&self, change: &ChangeId, stack: &[&ChangeId]) -> Option<StackPlace> {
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
        let at = stack.iter().position(|branch| *branch == change)?;
        let counted = |branches: usize| u32::try_from(branches).unwrap_or(u32::MAX);
        (stack.len() > 1).then(|| StackPlace {
            position: counted(at + 1),
            size: counted(stack.len()),
            id: None,
        })
    }

    /// `change` and every change that is stacked on it, at any depth: each before the ones stacked on it.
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
