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

/// Gather aggregated git status for a working directory.
///
/// Uses at most 3 git subprocess calls:
/// 1. `git status --porcelain` for uncommitted count
/// 2. `git rev-list @{u}..HEAD --count` for unpushed count (skipped if no upstream)
/// 3. `git diff --numstat <base>...HEAD` for line stats (skipped if no base branch)
pub fn status(path: &Path, base_branch: Option<&str>) -> Result<super::GitStatus, GitError> {
    let porcelain = run_git_at(path, &["status", "--porcelain"])?;
    let uncommitted = porcelain.lines().filter(|l| !l.is_empty()).count() as u32;

    let unpushed = match run_git_at(path, &["rev-list", "@{u}..HEAD", "--count"]) {
        Ok(count) => count.trim().parse().unwrap_or(0),
        Err(_) => 0,
    };

    let (lines_added, lines_removed) = match base_branch {
        Some(base) => {
            let range = format!("{}...HEAD", base);
            match run_git_at(path, &["diff", "--numstat", &range]) {
                Ok(numstat) => parse_numstat(&numstat),
                Err(_) => (0, 0),
            }
        }
        None => (0, 0),
    };

    Ok(super::GitStatus {
        uncommitted,
        unpushed,
        lines_added,
        lines_removed,
    })
}

/// Parse `git diff --numstat` output into (added, removed) totals.
fn parse_numstat(output: &str) -> (u32, u32) {
    let mut added = 0u32;
    let mut removed = 0u32;
    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            // Binary files show "-" instead of numbers
            if let Ok(a) = parts[0].parse::<u32>() {
                added += a;
            }
            if let Ok(r) = parts[1].parse::<u32>() {
                removed += r;
            }
        }
    }
    (added, removed)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_numstat_counts_lines() {
        let input = "10\t5\tsrc/main.rs\n3\t0\tsrc/lib.rs";
        assert_eq!(parse_numstat(input), (13, 5));
    }

    #[test]
    fn parse_numstat_skips_binary_files() {
        let input = "-\t-\timage.png\n10\t2\tsrc/main.rs";
        assert_eq!(parse_numstat(input), (10, 2));
    }

    #[test]
    fn parse_numstat_empty_input() {
        assert_eq!(parse_numstat(""), (0, 0));
    }
}
