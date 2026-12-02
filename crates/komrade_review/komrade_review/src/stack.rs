//! Stacks: which change of a repository each change is stacked on.

use std::collections::BTreeMap;

use crate::change::Change;
use crate::vocabulary::BranchName;

/// The parent of each change of one repository that has one, by branch.
///
/// A change is stacked on the change whose branch is its base, when that one has a base itself.
/// A change whose base is not known is a trunk as far as review can tell, as the worktree of `main` is:
/// nothing is stacked on it, or every branch of a repository would hang under its `main`.
/// A cycle is cut: of the changes whose bases name each other, the one whose branch sorts first becomes a root.
pub(crate) fn parents(changes: &BTreeMap<BranchName, Change>) -> BTreeMap<BranchName, BranchName> {
    let mut parents: BTreeMap<BranchName, BranchName> = changes
        .iter()
        .filter_map(|(branch, change)| {
            let base = change.base()?;
            changes.get(base)?.base()?;
            Some((branch.clone(), base.clone()))
        })
        .collect();
    for start in changes.keys() {
        let mut path: Vec<BranchName> = Vec::new();
        let mut at = start.clone();
        loop {
            if let Some(entered) = path.iter().position(|branch| *branch == at) {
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
