//! The worktrees of this machine, through `komrade_git`: [`GitCheckouts`] fills the contract `Checkouts` of
//! `komrade_workspaces`.
//!
//! - **It works in the clones of the user**, as the user's own git does, and fetches nothing.
//! - **It loses no work unasked**: a worktree with files that are not committed, or commits on no remote, is only
//!   removed when it is told to lose them, and a clone is never removed.
//!
//! # IO
//!
//! This crate is part of the IO edge: it reads with gitoxide and changes with the `git` command, on Tokio's blocking
//! pool.

use std::collections::{BTreeSet, HashMap};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use komrade_git::command::{self, run_git_at};
use komrade_git::{CheckoutKind, GitBackend, GitError, GitoxideBackend};
use komrade_kernel::{BranchName, Repository};
use komrade_workspaces::{
    BranchStart, Checkouts, FoundBareClone, FoundCheckouts, FoundWorktree, IfWorkIsLost,
    MakeWorktreeError, ReadTakenError, ReadWorktreeError, RemoveWorktreeError, Taken, WorkToLose,
    WorktreeKind, WorktreeToMake,
};

/// [`Checkouts`] on this machine's disk.
#[derive(Debug, Clone, Copy, Default)]
pub struct GitCheckouts;

impl Checkouts for GitCheckouts {
    async fn find(&self, directory: &Path) -> FoundCheckouts {
        let root = directory.to_path_buf();
        tokio::task::spawn_blocking(move || find(&root))
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, directory = %directory.display(), "a directory could not be searched");
                FoundCheckouts::default()
            })
    }

    async fn taken(&self, clones: &[PathBuf], folder: &Path) -> Result<Taken, ReadTakenError> {
        let (clones, directory) = (clones.to_vec(), folder.to_path_buf());
        tokio::task::spawn_blocking(move || taken(clones, &directory))
            .await
            .unwrap_or_else(|error| Err(not_read(folder, error)))
    }

    async fn make(&self, worktree: &WorktreeToMake) -> Result<(), MakeWorktreeError> {
        let wanted = worktree.clone();
        tokio::task::spawn_blocking(move || make(&wanted))
            .await
            .unwrap_or_else(|error| Err(not_made(worktree, error)))
    }

    async fn work_in(&self, path: &Path) -> Result<WorkToLose, ReadWorktreeError> {
        let worktree = path.to_path_buf();
        tokio::task::spawn_blocking(move || work_in(&worktree))
            .await
            .unwrap_or_else(|error| {
                Err(ReadWorktreeError {
                    path: path.into(),
                    reason: error.to_string(),
                })
            })
    }

    async fn remove(
        &self,
        path: &Path,
        if_work_is_lost: IfWorkIsLost,
    ) -> Result<(), RemoveWorktreeError> {
        let worktree = path.to_path_buf();
        tokio::task::spawn_blocking(move || remove(&worktree, if_work_is_lost))
            .await
            .unwrap_or_else(|error| Err(not_removed(path, error)))
    }

    async fn remove_if_empty(&self, directory: &Path) {
        // It fails on a directory that holds something, which is what is asked.
        if let Err(error) = tokio::fs::remove_dir(directory).await {
            tracing::debug!(%error, directory = %directory.display(), "the directory of a workspace stays");
        }
    }
}

fn open(path: &Path) -> Result<GitoxideBackend, GitError> {
    GitoxideBackend::open(Some(&path.to_path_buf()), HashMap::new())
}

fn find(root: &Path) -> FoundCheckouts {
    let mut found = FoundCheckouts::default();
    for checkout in komrade_git::checkouts_in(root) {
        let path = checkout.path;
        let read = match checkout.kind {
            CheckoutKind::Checkout => read(&path).map(|worktree| found.worktrees.push(worktree)),
            CheckoutKind::Bare => open(&path)
                .and_then(|git| repository_of(&git))
                .map(|named| {
                    found
                        .bare_clones
                        .extend(named.map(|repository| FoundBareClone {
                            path: path.clone(),
                            repository,
                        }));
                }),
        };
        if let Err(error) = read {
            tracing::warn!(%error, path = %path.display(), "a checkout could not be read");
        }
    }
    found
        .worktrees
        .sort_by(|one, other| one.path.cmp(&other.path));
    found
        .bare_clones
        .sort_by(|one, other| one.path.cmp(&other.path));
    found
}

/// The repository that the `origin` of `git` names, when it names one.
fn repository_of(git: &GitoxideBackend) -> Result<Option<Repository>, GitError> {
    Ok(git
        .origin_url()?
        .and_then(|url| Repository::from_remote_url(&url).ok()))
}

fn taken(clones: Vec<PathBuf>, folder: &Path) -> Result<Taken, ReadTakenError> {
    let mut taken = Taken::default();
    for clone in clones {
        let branches = branches_of(&clone).map_err(|error| not_read(&clone, error))?;
        taken.branches.insert(clone, branches);
    }
    match std::fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|error| not_read(folder, error))?;
                let name = entry.file_name();
                taken.entries.insert(name.to_string_lossy().into_owned());
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(not_read(folder, error)),
    }
    Ok(taken)
}

/// The branches of the clone at `path`, and those of its `origin` as last fetched.
fn branches_of(path: &Path) -> Result<BTreeSet<BranchName>, GitError> {
    let references = run_git_at(
        path,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes/origin",
        ],
    )?;
    Ok(references
        .lines()
        .filter_map(|reference| {
            reference
                .strip_prefix("refs/heads/")
                .or_else(|| reference.strip_prefix("refs/remotes/origin/"))
        })
        .filter(|name| *name != "HEAD")
        .filter_map(|name| BranchName::new(name).ok())
        .collect())
}

fn read(path: &Path) -> Result<FoundWorktree, GitError> {
    let git = open(path)?;
    Ok(FoundWorktree {
        path: path.into(),
        repository: repository_of(&git)?,
        branch: git
            .checked_out()?
            .and_then(|branch| BranchName::new(&branch).ok()),
        kind: if path.join(".git").is_dir() {
            WorktreeKind::Clone
        } else {
            WorktreeKind::Linked
        },
    })
}

fn make(worktree: &WorktreeToMake) -> Result<(), MakeWorktreeError> {
    let WorktreeToMake {
        clone,
        path,
        branch,
        start,
    } = worktree;
    if path.symlink_metadata().is_ok() {
        return Err(MakeWorktreeError::PathTaken { path: path.clone() });
    }
    let target = path
        .to_str()
        .ok_or_else(|| not_made(worktree, "its path is no UTF-8 text"))?;
    let in_clone = format!("refs/heads/{branch}");
    let on_origin = format!("refs/remotes/origin/{branch}");

    let base = match start {
        BranchStart::Existing => {
            if commit_of(clone, &[&in_clone, &on_origin]).is_none() {
                return Err(MakeWorktreeError::NoBranch {
                    branch: branch.clone(),
                });
            }
            // Git makes the branch from the one on `origin`, and has it follow that, when only `origin` has it.
            return run_git_at(clone, &["worktree", "add", "--", target, branch.as_str()])
                .map(|_| ())
                .map_err(|error| not_made(worktree, error));
        }
        BranchStart::DefaultBranch => open(clone)
            .and_then(|git| git.default_branch())
            .map_err(|error| not_made(worktree, error))
            .and_then(|name| BranchName::new(&name).map_err(|error| not_made(worktree, error)))?,
        BranchStart::Branch { base } => base.clone(),
    };
    if commit_of(clone, &[&in_clone]).is_some() {
        return Err(MakeWorktreeError::BranchTaken {
            branch: branch.clone(),
        });
    }
    let base_in_clone = format!("refs/heads/{base}");
    let base_on_origin = format!("refs/remotes/origin/{base}");
    let bases = match start {
        BranchStart::Branch { .. } => [&*base_in_clone, &*base_on_origin],
        BranchStart::DefaultBranch | BranchStart::Existing => [&*base_on_origin, &*base_in_clone],
    };
    // From a commit and not from a branch, so that the new branch follows none.
    let Some(commit) = commit_of(clone, &bases) else {
        return Err(MakeWorktreeError::NoBranch { branch: base });
    };
    let args = [
        "worktree",
        "add",
        "-b",
        branch.as_str(),
        "--",
        target,
        &commit,
    ];
    run_git_at(clone, &args).map(|_| ()).map_err(|error| {
        // Git makes the branch first, and leaves it when the worktree fails: a second try would find it taken.
        if !path.exists()
            && let Err(error) = run_git_at(clone, &["update-ref", "-d", &in_clone, &commit])
        {
            tracing::debug!(%error, %branch, "the branch of a worktree that was not made is not there");
        }
        not_made(worktree, error)
    })
}

/// The commit of the first of `references` that the clone at `clone` has.
fn commit_of(clone: &Path, references: &[&str]) -> Option<String> {
    references.iter().find_map(|reference| {
        let commit = format!("{reference}^{{commit}}");
        run_git_at(clone, &["rev-parse", "--verify", "--quiet", &commit]).ok()
    })
}

fn work_in(path: &Path) -> Result<WorkToLose, ReadWorktreeError> {
    if path.symlink_metadata().is_err() {
        return Ok(WorkToLose::default());
    }
    let work = command::unsaved_work(path).map_err(|error| ReadWorktreeError {
        path: path.into(),
        reason: error.to_string(),
    })?;
    Ok(WorkToLose {
        uncommitted: work.uncommitted,
        unpushed: work.unpushed,
    })
}

fn remove(path: &Path, if_work_is_lost: IfWorkIsLost) -> Result<(), RemoveWorktreeError> {
    if path.symlink_metadata().is_err() {
        return Ok(());
    }
    let git_link = path.join(".git");
    if git_link.is_dir() {
        return Err(RemoveWorktreeError::IsClone { path: path.into() });
    }
    // Without it, git would read, and change, whatever repository is above the directory.
    if !git_link.is_file() {
        return Err(not_removed(path, "it is no worktree"));
    }
    let clone = match (clone_of(path), if_work_is_lost) {
        (Ok(clone), _) => clone,
        (Err(error), IfWorkIsLost::Refuse) => return Err(not_removed(path, error)),
        // Its clone does not know it any more, so git cannot remove it.
        (Err(_), IfWorkIsLost::LoseIt) => {
            return std::fs::remove_dir_all(path).map_err(|error| not_removed(path, error));
        }
    };
    if clone.starts_with(path) {
        return Err(RemoveWorktreeError::IsClone { path: path.into() });
    }
    if if_work_is_lost == IfWorkIsLost::Refuse {
        let work = work_in(path).map_err(|error| not_removed(path, error.reason))?;
        if !work.is_none() {
            return Err(RemoveWorktreeError::WorkWouldBeLost {
                path: path.into(),
                work,
            });
        }
    }
    command::remove_worktree(&clone, path, if_work_is_lost == IfWorkIsLost::LoseIt)
        .map_err(|error| not_removed(path, error))
}

/// The git directory that the worktree at `path` shares with the others of its clone.
fn clone_of(path: &Path) -> Result<PathBuf, GitError> {
    open(path)?.common_dir()
}

fn not_read(path: &Path, reason: impl ToString) -> ReadTakenError {
    ReadTakenError {
        path: path.into(),
        reason: reason.to_string(),
    }
}

fn not_made(worktree: &WorktreeToMake, reason: impl ToString) -> MakeWorktreeError {
    MakeWorktreeError::NotMade {
        path: worktree.path.clone(),
        reason: reason.to_string(),
    }
}

fn not_removed(path: &Path, reason: impl ToString) -> RemoveWorktreeError {
    RemoveWorktreeError::NotRemoved {
        path: path.into(),
        reason: reason.to_string(),
    }
}
