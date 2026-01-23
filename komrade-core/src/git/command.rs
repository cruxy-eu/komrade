//! Shared git command execution utilities.

use super::GitError;
use std::path::Path;
use std::process::Command;

/// Run a git command at a specific path and return the output.
pub fn run_git_at(path: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["-C", &path.display().to_string()])
        .args(args)
        .output()
        .map_err(|e| GitError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(GitError::CommandError(stderr.to_string()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Check if a worktree has uncommitted changes.
pub fn has_uncommitted_changes(worktree_path: &Path) -> Result<bool, GitError> {
    let output = run_git_at(worktree_path, &["status", "--porcelain"])?;
    Ok(!output.is_empty())
}

/// Check if a worktree has unpushed commits.
pub fn has_unpushed_commits(worktree_path: &Path) -> Result<bool, GitError> {
    // First check if there's an upstream configured
    if run_git_at(worktree_path, &["rev-parse", "--abbrev-ref", "@{u}"]).is_err() {
        return Ok(false);
    }

    // Check for commits that are ahead of upstream
    let output = run_git_at(worktree_path, &["log", "@{u}..", "--oneline"])?;
    Ok(!output.is_empty())
}

/// Remove a worktree using a git command run from a specific repo path.
pub fn remove_worktree(
    repo_path: &Path,
    worktree_path: &Path,
    force: bool,
) -> Result<(), GitError> {
    let path_str = worktree_path.display().to_string();
    let mut args = vec!["worktree", "remove", &path_str];

    if force {
        args.push("--force");
    }

    run_git_at(repo_path, &args).map_err(|e| GitError::WorktreeError(e.to_string()))?;
    Ok(())
}
