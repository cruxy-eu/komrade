//! Taking a worktree back that was just made: nothing stays that was not there before, but whatever somebody did there
//! since. When it is not certain that something is as komrade made it, it stays.

use std::collections::BTreeSet;
use std::path::Path;

use komrade_git::command::run_git_at;
use komrade_kernel::BranchName;
use komrade_workspaces::{
    BranchOfMade, BranchStart, IfWorkIsLost, MadeWorktree, TakeBackError, WorktreeToMake,
    WorktreeToRemove,
};

use crate::checked_out::checked_out_in;
use crate::{GoesWith, clone_of, commit_of, not_removed, read, remove};

/// Removes `worktree`, which was `made`, and its branch when that was made with it.
pub(crate) fn take_back(
    worktree: &WorktreeToMake,
    made: &MadeWorktree,
    within: &Path,
) -> Result<(), TakeBackError> {
    let path = &worktree.path;
    if !is_as_it_was_made(worktree, made) {
        let error = not_removed(path, "it is not as it was made any more");
        return Err(TakeBackError::Worktree { error });
    }
    let to_remove = WorktreeToRemove {
        path: path.clone(),
        if_work_is_lost: IfWorkIsLost::Refuse,
        named: BTreeSet::new(),
        // That commit is where the branch started, or is on the one that was there: it is not lost with the worktree.
        merged_at: Some(made.commit.clone()),
    };
    remove(&to_remove, within, GoesWith::WhatGitCheckedOut)
        .map_err(|error| TakeBackError::Worktree { error })?;
    take_back_branch(worktree, made)
}

/// Whether the worktree at the path of `worktree` is of its clone, on its branch and at the commit it was `made` with.
fn is_as_it_was_made(worktree: &WorktreeToMake, made: &MadeWorktree) -> bool {
    let path = &worktree.path;
    let clone = clone_of(&worktree.clone).ok();
    read(path).is_ok_and(|it| it.branch.as_ref() == Some(&worktree.branch))
        && clone.is_some()
        && clone_of(path).ok() == clone
        && commit_of(path, &["HEAD"]).as_ref() == Some(&made.commit)
}

/// Removes the branch of `worktree`, when that was `made` with it.
pub(crate) fn take_back_branch(
    worktree: &WorktreeToMake,
    made: &MadeWorktree,
) -> Result<(), TakeBackError> {
    if made.branch == BranchOfMade::WasThere {
        return Ok(());
    }
    let branch = &worktree.branch;
    remove_branch(&worktree.clone, branch, &made.commit).map_err(|reason| {
        TakeBackError::Branch {
            branch: branch.clone(),
            reason,
        }
    })?;
    if worktree.start == BranchStart::Existing {
        forget_origin(&worktree.clone, branch);
    }
    Ok(())
}

/// Removes `branch` from `clone`, for as long as it is at `commit` and checked out nowhere, or says why it stays.
fn remove_branch(clone: &Path, branch: &BranchName, commit: &str) -> Result<(), String> {
    let reference = format!("refs/heads/{branch}");
    match commit_of(clone, &[&reference]) {
        None => return Ok(()),
        Some(now) if now != commit => {
            return Err("it has other commits than it was made with".to_owned());
        }
        Some(_) => {}
    }
    is_free(clone, branch)?;
    // Git compares the commit once more, with the branch locked.
    run_git_at(clone, &["update-ref", "-d", &reference, commit])
        .map_err(|error| error.to_string())?;
    // Git does not look at who has it checked out, so somebody may have done that since. Nobody can from here on.
    is_free(clone, branch).inspect_err(|_| {
        let never = "0".repeat(commit.len());
        let back = ["update-ref", "--create-reflog", &reference, commit, &never];
        if let Err(error) = run_git_at(clone, &back) {
            tracing::warn!(%error, %branch, "a branch that somebody checked out was not made again");
        }
    })
}

/// Says where `branch` is checked out, when it is.
fn is_free(clone: &Path, branch: &BranchName) -> Result<(), String> {
    let common = clone_of(clone).map_err(|error| error.to_string())?;
    let checked_out = checked_out_in(&common).map_err(|error| error.to_string())?;
    match checked_out.get(branch) {
        None => Ok(()),
        Some(path) => Err(format!("it is checked out at `{}`", path.display())),
    }
}

/// Has `branch`, which is gone, follow the one of `origin` no more.
fn forget_origin(clone: &Path, branch: &BranchName) {
    let merge = format!("^refs/heads/{}$", regex_of(branch.as_str()));
    for (name, value) in [("remote", "^origin$"), ("merge", merge.as_str())] {
        let key = format!("branch.{branch}.{name}");
        if let Err(error) = run_git_at(clone, &["config", "--unset", &key, value]) {
            tracing::debug!(%error, %key, "a branch that was taken back followed none");
        }
    }
}

/// What finds `text` and nothing else as an extended regular expression.
fn regex_of(text: &str) -> String {
    let is_plain = |letter: char| letter.is_alphanumeric() || "/_-".contains(letter);
    text.chars()
        .map(|letter| match is_plain(letter) {
            true => letter.to_string(),
            false => format!("[{letter}]"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use komrade_workspaces::{AtPath, MakeWorktreeError};

    use super::*;
    use crate::make_branch;

    #[test]
    fn a_branch_that_somebody_made_since_we_looked_is_theirs() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let clone = directory.path();
        let git = |args: &[&str]| run_git_at(clone, args).expect("git runs");
        git(&["init", "--quiet", "--initial-branch", "main"]);
        let user = ["-c", "user.name=test", "-c", "user.email=test@example.com"];
        let commit = ["commit", "--quiet", "--allow-empty", "-m", "first"];
        git(&[&user[..], &commit].concat());
        git(&["branch", "feat/new"]);
        let worktree = WorktreeToMake {
            clone: clone.into(),
            path: clone.join("new"),
            branch: "feat/new".parse().expect("a branch"),
            start: BranchStart::DefaultBranch,
            at_path: AtPath::Nothing,
        };

        let refused = make_branch(&worktree, &["--no-track", "feat/new", "main"]);

        let branch = worktree.branch.clone();
        assert_eq!(refused, Err(MakeWorktreeError::BranchTaken { branch }));
        assert_eq!(git(&["branch", "--list", "feat/new"]), "feat/new");
    }

    #[test]
    fn a_name_is_found_as_it_is() {
        assert_eq!(regex_of("feat/a-b_1"), "feat/a-b_1");
        assert_eq!(regex_of("release/0.19+x"), "release/0[.]19[+]x");
    }
}
