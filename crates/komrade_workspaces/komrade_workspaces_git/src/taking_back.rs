//! Taking a worktree back that was just made, or of which git made a part: nothing stays that was not there before, but
//! what somebody did in it since.

use std::collections::BTreeSet;
use std::path::Path;

use komrade_git::command::run_git_at;
use komrade_kernel::BranchName;
use komrade_workspaces::{
    BranchOfMade, IfWorkIsLost, MadeWorktree, TakeBackError, WorktreeToMake, WorktreeToRemove,
};

use crate::{clone_of, commit_of, is_there, not_removed, read, remove};

/// Removes `worktree`, which was `made`, and its branch when that was made with it.
pub(crate) fn take_back(
    worktree: &WorktreeToMake,
    made: &MadeWorktree,
    within: &Path,
) -> Result<(), TakeBackError> {
    let to_remove = WorktreeToRemove {
        path: worktree.path.clone(),
        if_work_is_lost: IfWorkIsLost::Refuse,
        named: BTreeSet::new(),
        // That commit is where the branch started, or is on the one that was there: it is not lost with the worktree.
        merged_at: Some(made.commit.clone()),
    };
    remove(&to_remove, within).map_err(|error| TakeBackError::Worktree { error })?;
    match made.branch {
        BranchOfMade::New => remove_branch(&worktree.clone, &worktree.branch, &made.commit),
        BranchOfMade::WasThere => Ok(()),
    }
}

/// Clears away what git left of `worktree`, which it failed to make as `made` says it would be.
pub(crate) fn clear_failed(
    worktree: &WorktreeToMake,
    made: &MadeWorktree,
) -> Result<(), TakeBackError> {
    let path = &worktree.path;
    let left = |reason: &dyn ToString| TakeBackError::Worktree {
        error: not_removed(path, reason.to_string()),
    };
    if is_there(path).map_err(|error| left(&error))? {
        let common = clone_of(&worktree.clone).map_err(|error| left(&error))?;
        let is_ours = read(path).is_ok_and(|it| it.branch.as_ref() == Some(&worktree.branch))
            && clone_of(path).is_ok_and(|of_path| of_path == common);
        if !is_ours {
            return Err(left(&"what is there is not that worktree"));
        }
        let within = path.parent().unwrap_or(path);
        return take_back(worktree, made, within);
    }
    match made.branch {
        BranchOfMade::New => remove_branch(&worktree.clone, &worktree.branch, &made.commit),
        BranchOfMade::WasThere => Ok(()),
    }
}

/// Removes `branch` from `clone`, with what git keeps of the one it follows, for as long as it is at `commit`.
fn remove_branch(clone: &Path, branch: &BranchName, commit: &str) -> Result<(), TakeBackError> {
    let reference = format!("refs/heads/{branch}");
    let stays = |reason: String| TakeBackError::Branch {
        branch: branch.clone(),
        reason,
    };
    match commit_of(clone, &[&reference]) {
        None => return Ok(()),
        Some(now) if now != commit => {
            return Err(stays(
                "it has other commits than it was made with".to_owned(),
            ));
        }
        Some(_) => {}
    }
    run_git_at(clone, &["update-ref", "-d", &reference, commit])
        .map_err(|error| stays(error.to_string()))?;
    let section = format!("branch.{branch}");
    if let Err(error) = run_git_at(clone, &["config", "--remove-section", &section]) {
        tracing::debug!(%error, %branch, "a branch that was taken back followed none");
    }
    Ok(())
}
