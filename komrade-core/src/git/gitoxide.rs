use super::command::{self, run_git_at};
use super::{GitBackend, GitError};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct GitoxideBackend {
    repo: gix::Repository,
}

impl GitoxideBackend {
    #[tracing::instrument]
    pub fn open_current_dir() -> Result<Self, GitError> {
        let repo = gix::discover(".").map_err(|e| GitError::OpenError(e.to_string()))?;
        Ok(Self { repo })
    }

    #[allow(dead_code)]
    #[tracing::instrument(skip_all)]
    pub fn open(path: &PathBuf) -> Result<Self, GitError> {
        let repo = gix::discover(path).map_err(|e| GitError::OpenError(e.to_string()))?;
        Ok(Self { repo })
    }

    fn repo_path(&self) -> Result<PathBuf, GitError> {
        self.repo
            .workdir()
            .ok_or(GitError::NotARepository)?
            .canonicalize()
            .map_err(|e| GitError::OpenError(e.to_string()))
    }

    fn git(&self, args: &[&str]) -> Result<String, GitError> {
        let repo_path = self.repo_path()?;
        run_git_at(&repo_path, args)
    }
}

impl GitBackend for GitoxideBackend {
    #[tracing::instrument(skip_all)]
    fn repo_root(&self) -> Result<PathBuf, GitError> {
        self.repo_path()
    }

    #[tracing::instrument(skip_all, fields(name))]
    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError> {
        let start = match start_point {
            Some(ref_name) => {
                let mut reference = self
                    .repo
                    .find_reference(ref_name)
                    .map_err(|e| GitError::BranchError(e.to_string()))?;
                reference
                    .peel_to_commit()
                    .map_err(|e| GitError::BranchError(e.to_string()))?
                    .id
            }
            None => {
                self.repo
                    .head_commit()
                    .map_err(|e| GitError::BranchError(e.to_string()))?
                    .id
            }
        };

        let ref_name = format!("refs/heads/{}", name);
        self.repo
            .reference(
                ref_name,
                start,
                gix::refs::transaction::PreviousValue::MustNotExist,
                format!("branch: Created from komrade"),
            )
            .map_err(|e| {
                let msg = e.to_string();
                // gix returns various error messages when branch already exists with MustNotExist constraint
                if msg.contains("reflog could not be created")
                    || msg.contains("An IO error occurred while applying an edit")
                {
                    GitError::BranchExists(name.to_string())
                } else {
                    GitError::BranchError(msg)
                }
            })?;

        Ok(())
    }

    #[tracing::instrument(skip_all, fields(name))]
    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        let ref_name = format!("refs/heads/{}", name);
        match self.repo.find_reference(&ref_name) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    #[tracing::instrument(skip_all, fields(branch))]
    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        if path.exists() {
            return Err(GitError::WorktreeExists(path.display().to_string()));
        }

        self.git(&["worktree", "add", &path.display().to_string(), branch])
            .map_err(|e| GitError::WorktreeError(e.to_string()))?;

        Ok(())
    }

    fn current_branch(&self) -> Result<String, GitError> {
        let head = self
            .repo
            .head()
            .map_err(|e| GitError::OpenError(e.to_string()))?;

        match &head.kind {
            gix::head::Kind::Symbolic(reference) => {
                let name = reference.name.shorten().to_string();
                Ok(name)
            }
            gix::head::Kind::Detached { .. } | gix::head::Kind::Unborn(_) => Err(
                GitError::BranchError("HEAD is detached or unborn".to_string()),
            ),
        }
    }

    fn default_branch(&self) -> Result<String, GitError> {
        if let Some(Ok(remote)) = self.repo.find_default_remote(gix::remote::Direction::Fetch) {
            if let Some(name) = remote.name() {
                let name_str = name.as_bstr().to_string();
                let ref_name = format!("refs/remotes/{}/HEAD", name_str);
                if let Ok(reference) = self.repo.find_reference(&ref_name) {
                    if let Some(target) = reference.target().try_name() {
                        let full = target.as_bstr().to_string();
                        if let Some(branch) =
                            full.strip_prefix(&format!("refs/remotes/{}/", name_str))
                        {
                            return Ok(branch.to_string());
                        }
                    }
                }
            }
        }

        for name in ["main", "master"] {
            let ref_name = format!("refs/heads/{}", name);
            if self.repo.find_reference(&ref_name).is_ok() {
                return Ok(name.to_string());
            }
        }

        Err(GitError::BranchError(
            "Could not determine default branch".to_string(),
        ))
    }

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError> {
        command::has_uncommitted_changes(worktree_path)
    }

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError> {
        command::has_unpushed_commits(worktree_path)
    }

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError> {
        let repo_path = self.repo_path()?;
        command::remove_worktree(&repo_path, worktree_path, force)
    }
}
