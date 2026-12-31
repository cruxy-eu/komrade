#![allow(clippy::collapsible_if)]

use crate::command::{self, run_git_at};
use crate::gitoxide_clone::{self, Fetching, GitoxideClone, said};
use crate::{
    Access, BranchHead, BranchHeadsError, CloneCondition, GitBackend, GitCloneError, GitError,
    Worktree,
};
use exn::ResultExt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct GitoxideBackend {
    /// The repository that it was opened in. `None` for a backend that only opens komrade's own clones.
    repo: Option<gix::ThreadSafeRepository>,
    git_options: HashMap<String, String>,
    /// Komrade's own clones that a fetch writes in now.
    fetching: Fetching,
}

impl GitoxideBackend {
    /// A backend that is in no repository: it opens komrade's own clones
    /// ([`open_clone`](GitBackend::open_clone)), and everything it is asked of a repository fails with
    /// [`GitError::NotARepository`].
    ///
    /// It is for a process that reads no repository of the user, wherever it was started.
    pub fn without_repository() -> Self {
        Self {
            repo: None,
            git_options: HashMap::new(),
            fetching: Fetching::default(),
        }
    }

    #[tracing::instrument(skip_all)]
    pub fn open(
        path: Option<&PathBuf>,
        git_options: HashMap<String, String>,
    ) -> Result<Self, GitError> {
        use gix::open::Options;
        use gix::sec::trust::Mapping;

        let overrides: Vec<String> = git_options
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect();

        let options = Options::default().cli_overrides(overrides);

        let repo = match path {
            Some(p) => gix::ThreadSafeRepository::open_opts(p, options)
                .map_err(|e| GitError::OpenError(e.to_string()))?,
            None => {
                let trust_map = Mapping {
                    full: options.clone(),
                    reduced: options,
                };
                gix::ThreadSafeRepository::discover_opts(".", Default::default(), trust_map)
                    .map_err(|e| GitError::OpenError(e.to_string()))?
            }
        };

        Ok(Self {
            repo: Some(repo),
            git_options,
            fetching: Fetching::default(),
        })
    }

    /// The repository that the backend was opened in.
    fn repo(&self) -> Result<gix::Repository, GitError> {
        self.repo
            .as_ref()
            .map(gix::ThreadSafeRepository::to_thread_local)
            .ok_or(GitError::NotARepository)
    }

    /// The repository's git directory, shared by all its worktrees.
    pub fn common_dir(&self) -> Result<PathBuf, GitError> {
        Ok(Self::canonical(self.repo()?.common_dir().to_path_buf()))
    }

    /// What is checked out where the backend was opened: `None` when HEAD is detached, and the branch that HEAD names
    /// when it has no commit yet.
    pub fn checked_out(&self) -> Result<Option<String>, GitError> {
        Ok(Self::branch_name(&self.repo()?))
    }

    /// The branch that is worked on where the backend was opened: what is [checked out](Self::checked_out), and during a
    /// rebase, for which git detaches HEAD, the branch that is rebased. That stays at its commit until the rebase ends.
    pub fn worked_on(&self) -> Result<Option<String>, GitError> {
        let repo = self.repo()?;
        Ok(Self::branch_name(&repo).or_else(|| Self::rebased(&repo)))
    }

    /// The branch that is rebased in `repo`, where git keeps its name for the end of the rebase. One that began on no
    /// branch has a text there that is no ref.
    fn rebased(repo: &gix::Repository) -> Option<String> {
        command::REBASES.iter().find_map(|way| {
            let name = std::fs::read_to_string(repo.git_dir().join(way).join("head-name")).ok()?;
            Some(name.trim_end().strip_prefix("refs/heads/")?.to_owned())
        })
    }

    /// The URL of the remote `origin`, as the configuration of the repository writes it.
    pub fn origin_url(&self) -> Result<Option<String>, GitError> {
        Ok(self
            .repo()?
            .config_snapshot()
            .string("remote.origin.url")
            .map(|url| url.to_string()))
    }

    fn canonical(path: PathBuf) -> PathBuf {
        path.canonicalize().unwrap_or(path)
    }

    fn branch_name(repo: &gix::Repository) -> Option<String> {
        match repo.head().ok()?.kind {
            gix::head::Kind::Symbolic(reference) => Some(reference.name.shorten().to_string()),
            gix::head::Kind::Unborn(name) => Some(name.shorten().to_string()),
            gix::head::Kind::Detached { .. } => None,
        }
    }

    fn repo_path(&self) -> Result<PathBuf, GitError> {
        let repo = self.repo()?;
        repo.workdir()
            .ok_or(GitError::NotARepository)?
            .canonicalize()
            .map_err(|e| GitError::OpenError(e.to_string()))
    }

    fn git(&self, args: &[&str]) -> Result<String, GitError> {
        let repo_path = self.repo_path()?;
        let config_args = self.options_to_args();

        // Prepend -c flags before other args
        let mut full_args: Vec<&str> = config_args.iter().map(|s| s.as_str()).collect();
        full_args.extend(args);

        run_git_at(&repo_path, &full_args)
    }

    /// Convert git options to `-c key=value` CLI arguments.
    fn options_to_args(&self) -> Vec<String> {
        self.git_options
            .iter()
            .flat_map(|(k, v)| vec!["-c".to_string(), format!("{}={}", k, v)])
            .collect()
    }
}

impl GitBackend for GitoxideBackend {
    type Clone = GitoxideClone;

    fn open_clone(&self, path: &Path, access: Access) -> exn::Result<GitoxideClone, GitCloneError> {
        GitoxideClone::open(path, access, self.fetching.clone())
    }

    fn clone_condition(&self, path: &Path) -> CloneCondition {
        gitoxide_clone::condition_of(path, &self.fetching)
    }

    fn put_clone_aside(&self, path: &Path) -> exn::Result<PathBuf, GitCloneError> {
        gitoxide_clone::put_aside(path)
    }

    #[tracing::instrument(skip_all)]
    fn repo_root(&self) -> Result<PathBuf, GitError> {
        self.repo_path()
    }

    #[tracing::instrument(skip_all)]
    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        let repo = self.repo()?;
        let mut worktrees = Vec::new();

        let main = repo
            .main_repo()
            .map_err(|e| GitError::OpenError(e.to_string()))?;
        if let Some(workdir) = main.workdir() {
            worktrees.push(Worktree {
                path: Self::canonical(workdir.to_path_buf()),
                branch: Self::branch_name(&main),
            });
        }

        let linked = repo
            .worktrees()
            .map_err(|e| GitError::OpenError(e.to_string()))?;
        for proxy in linked {
            let path = proxy
                .base()
                .map_err(|e| GitError::OpenError(e.to_string()))?;
            let branch = proxy
                .into_repo_with_possibly_inaccessible_worktree()
                .ok()
                .and_then(|repo| Self::branch_name(&repo));
            worktrees.push(Worktree {
                path: Self::canonical(path),
                branch,
            });
        }

        Ok(worktrees)
    }

    #[tracing::instrument(skip_all, fields(name))]
    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError> {
        let repo = self.repo()?;
        let start = match start_point {
            Some(ref_name) => {
                let mut reference = repo
                    .find_reference(ref_name)
                    .map_err(|e| GitError::BranchError(e.to_string()))?;
                reference
                    .peel_to_commit()
                    .map_err(|e| GitError::BranchError(e.to_string()))?
                    .id
            }
            None => {
                repo.head_commit()
                    .map_err(|e| GitError::BranchError(e.to_string()))?
                    .id
            }
        };

        let ref_name = format!("refs/heads/{}", name);
        repo.reference(
            ref_name,
            start,
            gix::refs::transaction::PreviousValue::MustNotExist,
            "branch: Created from komrade".to_string(),
        )
        .map_err(|e| {
            let msg = e.to_string();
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
        let repo = self.repo()?;
        let ref_name = format!("refs/heads/{}", name);
        match repo.find_reference(&ref_name) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    #[tracing::instrument(skip_all, fields(branch))]
    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        if path.exists() {
            return Err(GitError::WorktreeExists(path.display().to_string()));
        }
        let path_str = path.display().to_string();
        self.git(&["worktree", "add", &path_str, branch])
            .map_err(|e| GitError::WorktreeError(e.to_string()))?;
        Ok(())
    }

    fn current_branch(&self) -> Result<String, GitError> {
        let repo = self.repo()?;
        let head = repo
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
        let repo = self.repo()?;
        if let Some(Ok(remote)) = repo.find_default_remote(gix::remote::Direction::Fetch) {
            if let Some(name) = remote.name() {
                let name_str = name.as_bstr().to_string();
                let ref_name = format!("refs/remotes/{}/HEAD", name_str);
                if let Ok(reference) = repo.find_reference(&ref_name) {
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
            if repo.find_reference(&ref_name).is_ok() {
                return Ok(name.to_string());
            }
        }

        let clone = repo.workdir().unwrap_or_else(|| repo.git_dir());
        Err(GitError::NoDefaultBranch {
            clone: clone.to_path_buf(),
        })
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

    fn prune_worktrees(&self) -> Result<(), GitError> {
        let repo = self.repo()?;
        let worktrees = repo
            .worktrees()
            .map_err(|e| GitError::WorktreeError(e.to_string()))?;

        for proxy in worktrees {
            let base_exists = proxy.base().is_ok_and(|base| base.exists());
            if !base_exists && !proxy.is_locked() {
                std::fs::remove_dir_all(proxy.git_dir())
                    .map_err(|e| GitError::WorktreeError(e.to_string()))?;
            }
        }

        Ok(())
    }

    fn branch_heads(&self) -> exn::Result<Vec<BranchHead>, BranchHeadsError> {
        let failed = || BranchHeadsError::Failed;
        let repo = self.repo().or_raise(failed)?;
        let references = repo.references().map_err(said).or_raise(failed)?;
        let mut heads = Vec::new();
        for reference in references.local_branches().map_err(said).or_raise(failed)? {
            let mut reference = reference.map_err(said).or_raise(failed)?;
            let branch = reference.name().shorten().to_string();
            let commit = reference.peel_to_commit().map_err(said).or_raise(failed)?;
            let committer = commit.committer().map_err(said).or_raise(failed)?;
            let committed_at = committer.time().map_err(said).or_raise(failed)?.seconds;
            heads.push(BranchHead {
                branch,
                commit: commit.id.to_string(),
                committed_at,
            });
        }
        Ok(heads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn gitoxide_backend_is_send_and_sync() {
        assert_send::<GitoxideBackend>();
        assert_sync::<GitoxideBackend>();
    }

    #[test]
    fn a_clone_whose_default_branch_is_not_known_is_named_with_what_to_do() {
        let tmp = tempfile::tempdir().unwrap();
        let clone = tmp.path().canonicalize().unwrap();
        gix::init(&clone).unwrap();
        let backend = GitoxideBackend::open(Some(&clone), HashMap::new()).unwrap();

        let said = backend.default_branch().unwrap_err().to_string();
        assert!(said.contains(&clone.display().to_string()), "{said}");
        assert!(said.contains("name the branch to start from"), "{said}");
    }

    #[test]
    fn a_backend_in_no_repository_is_asked_nothing_of_one() {
        let backend = GitoxideBackend::without_repository();

        assert!(matches!(backend.repo_root(), Err(GitError::NotARepository)));
        assert!(matches!(
            backend.list_worktrees(),
            Err(GitError::NotARepository)
        ));
        assert!(matches!(
            backend.common_dir(),
            Err(GitError::NotARepository)
        ));
    }
}
