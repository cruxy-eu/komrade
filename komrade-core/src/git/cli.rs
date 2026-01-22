use super::command::{self, run_git_at};
use super::{GitBackend, GitError};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub struct CliBackend {
    repo_path: PathBuf,
}

impl CliBackend {
    pub fn open_current_dir() -> Result<Self, GitError> {
        let output = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|e| GitError::CommandError(e.to_string()))?;

        if !output.status.success() {
            return Err(GitError::NotARepository);
        }

        let path = String::from_utf8_lossy(&output.stdout)
            .trim()
            .to_string();

        Ok(Self {
            repo_path: PathBuf::from(path),
        })
    }

    #[allow(dead_code)]
    pub fn open(path: &PathBuf) -> Result<Self, GitError> {
        let output = Command::new("git")
            .args(["-C", &path.display().to_string(), "rev-parse", "--show-toplevel"])
            .output()
            .map_err(|e| GitError::CommandError(e.to_string()))?;

        if !output.status.success() {
            return Err(GitError::NotARepository);
        }

        let repo_path = String::from_utf8_lossy(&output.stdout)
            .trim()
            .to_string();

        Ok(Self {
            repo_path: PathBuf::from(repo_path),
        })
    }

    fn git(&self, args: &[&str]) -> Result<String, GitError> {
        run_git_at(&self.repo_path, args)
    }
}

impl GitBackend for CliBackend {
    fn repo_root(&self) -> Result<PathBuf, GitError> {
        Ok(self.repo_path.clone())
    }

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError> {
        let mut args = vec!["branch", name];
        if let Some(start) = start_point {
            args.push(start);
        }

        self.git(&args).map_err(|e| {
            if e.to_string().contains("already exists") {
                GitError::BranchExists(name.to_string())
            } else {
                GitError::BranchError(e.to_string())
            }
        })?;

        Ok(())
    }

    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        let result = self.git(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{}", name)]);
        Ok(result.is_ok())
    }

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        if path.exists() {
            return Err(GitError::WorktreeExists(path.display().to_string()));
        }

        self.git(&["worktree", "add", &path.display().to_string(), branch])
            .map_err(|e| GitError::WorktreeError(e.to_string()))?;

        Ok(())
    }

    fn current_branch(&self) -> Result<String, GitError> {
        self.git(&["rev-parse", "--abbrev-ref", "HEAD"])
            .map_err(|e| GitError::BranchError(e.to_string()))
    }

    fn default_branch(&self) -> Result<String, GitError> {
        if let Ok(output) = self.git(&["symbolic-ref", "refs/remotes/origin/HEAD"]) {
            if let Some(branch) = output.strip_prefix("refs/remotes/origin/") {
                return Ok(branch.to_string());
            }
        }

        for name in ["main", "master"] {
            if self.branch_exists(name)? {
                return Ok(name.to_string());
            }
        }

        Err(GitError::BranchError("Could not determine default branch".to_string()))
    }

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError> {
        command::has_uncommitted_changes(worktree_path)
    }

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError> {
        command::has_unpushed_commits(worktree_path)
    }

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError> {
        command::remove_worktree(&self.repo_path, worktree_path, force)
    }
}
