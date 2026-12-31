//! The worktrees of this machine, through `komrade_git`: [`GitCheckouts`] fills the contract `Checkouts` of
//! `komrade_workspaces`.
//!
//! - **It works in the clones of the user**, as the user's own git does. It fetches nothing into them but the one
//!   branch that a workspace is started on, when the clone never had it.
//! - **It makes a clone that is not there**, with the user's own keys, and never asks for anything.
//! - **It loses no work unasked**: a worktree with files that are not committed, or commits on no remote, is only
//!   removed when it is told to lose them. A whole clone goes only when that is asked for by itself, and what is lost
//!   with it was named too.
//! - **It cleans build directories**: those that git ignores, and has no file in.
//! - **It says which files git tracks in a worktree**, from its index, which it watches while somebody holds a [`GitIndex`].
//!
//! # IO
//!
//! This crate is part of the IO edge: it reads with gitoxide and changes with the `git` command, on Tokio's blocking
//! pool. A clone is a process that Tokio waits for, so that a daemon which stops does not wait for it.

mod build_directories;
mod checked_out;
mod cloning;
mod cut_off;
mod index;
mod nested;
mod partial;
mod taking_back;
mod whole_clone;
mod worktrees_elsewhere;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use komrade_git::command::{self, run_git_at};
use komrade_git::{
    CheckoutKind, CommitsAt, GitBackend, GitError, GitoxideBackend, UnpushedCommits,
};
use komrade_kernel::{BranchName, RemoteUrl, WorkspaceAddress};
use komrade_workspaces::{
    AtPath, BranchOfMade, BranchStart, BuildDirectoriesError, BuildDirectory, Checkouts, Cleaned,
    CloneToRemove, FetchBranchError, FoundBareClone, FoundCheckouts, FoundWorktree, HeadAt,
    IfWorkIsLost, LeftBehind, MadeWorktree, MakeCloneError, MakeWorktreeError, Nested,
    ReadTakenError, ReadWorktreeError, RemoveWorktreeError, Standing, TakeBackError, Taken,
    TrackedFilesError, WorkAt, WorkToLose, WorktreeKind, WorktreeToMake, WorktreeToRemove,
};

use crate::checked_out::checked_out_in;
pub use crate::index::GitIndex;

use crate::cut_off::{AtWork, Begun, CutOff, Gone, NotAdded, real, remove_all_but_its_link};
use crate::nested::{first_not_named, places_in, read_nested, search};
use crate::worktrees_elsewhere::worktrees_elsewhere;

/// [`Checkouts`] on this machine's disk.
#[derive(Debug, Clone, Copy, Default)]
pub struct GitCheckouts;

impl Checkouts for GitCheckouts {
    type Index = GitIndex;

    async fn index(&self, path: &Path) -> Result<GitIndex, TrackedFilesError> {
        GitIndex::open(path).await
    }

    async fn find(&self, directory: &Path, projects: &[PathBuf]) -> FoundCheckouts {
        let (root, projects) = (directory.to_path_buf(), projects.to_vec());
        tokio::task::spawn_blocking(move || find(&root, &projects))
            .await
            .unwrap_or_else(|error| {
                tracing::debug!(%error, directory = %directory.display(), "a search broke off");
                // The same words each time, so that it is one failure for as long as it lasts.
                let reason = "its search broke off".to_owned();
                FoundCheckouts {
                    unreadable: BTreeMap::from([(directory.into(), reason)]),
                    ..FoundCheckouts::default()
                }
            })
    }

    async fn taken(
        &self,
        clones: &[PathBuf],
        folder: &Path,
        compare: &BTreeSet<BranchName>,
    ) -> Result<Taken, ReadTakenError> {
        let (clones, directory) = (clones.to_vec(), folder.to_path_buf());
        let compare = compare.clone();
        tokio::task::spawn_blocking(move || taken(clones, &directory, &compare))
            .await
            .unwrap_or_else(|error| Err(not_read(folder, error)))
    }

    async fn make_clone(
        &self,
        url: &RemoteUrl,
        path: &Path,
    ) -> Result<Option<BranchName>, MakeCloneError> {
        let is_there = path.symlink_metadata().is_ok();
        if !is_there {
            cloning::clone(url.as_str(), path).await?;
        }
        let clone = path.to_path_buf();
        let found = tokio::task::spawn_blocking(move || read(&clone).ok())
            .await
            .unwrap_or_default();
        let is_the_one = !is_there
            || found.as_ref().is_some_and(|found| {
                found.kind == WorktreeKind::Clone && found.repository() == Some(url.repository())
            });
        if is_the_one {
            Ok(found.and_then(|found| found.branch))
        } else {
            Err(MakeCloneError::PathTaken { path: path.into() })
        }
    }

    async fn fetch_branch(
        &self,
        clone: &Path,
        branch: &BranchName,
    ) -> Result<(), FetchBranchError> {
        cloning::fetch(clone, branch).await
    }

    async fn make(&self, worktree: &WorktreeToMake) -> Result<MadeWorktree, MakeWorktreeError> {
        let wanted = worktree.clone();
        tokio::task::spawn_blocking(move || make(&wanted))
            .await
            .unwrap_or_else(|error| Err(not_made(worktree, error)))
    }

    async fn take_back(
        &self,
        worktree: &WorktreeToMake,
        made: &MadeWorktree,
        within: &Path,
    ) -> Result<(), TakeBackError> {
        let (of, made, within) = (worktree.clone(), made.clone(), within.to_path_buf());
        tokio::task::spawn_blocking(move || taking_back::take_back(&of, &made, &within))
            .await
            .unwrap_or_else(|error| {
                let error = not_removed(&worktree.path, error);
                Err(TakeBackError::Worktree { error })
            })
    }

    async fn work_in(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        let within = within.to_path_buf();
        let (worktree, places) = (path.to_path_buf(), places.clone());
        tokio::task::spawn_blocking(move || work_in(&worktree, &within, &places))
            .await
            .unwrap_or_else(|error| {
                Err(ReadWorktreeError::NotRead {
                    path: path.into(),
                    reason: error.to_string(),
                    nested: Vec::new(),
                    worktrees: BTreeSet::new(),
                })
            })
    }

    async fn remove(
        &self,
        worktree: &WorktreeToRemove,
        within: &Path,
    ) -> Result<(), RemoveWorktreeError> {
        let within = within.to_path_buf();
        let to_remove = worktree.clone();
        tokio::task::spawn_blocking(move || remove(&to_remove, &within, GoesWith::WhatGitIgnores))
            .await
            .unwrap_or_else(|error| Err(not_removed(&worktree.path, error)))
    }

    async fn work_in_clone(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        let (clone, within) = (path.to_path_buf(), within.to_path_buf());
        let places = places.clone();
        tokio::task::spawn_blocking(move || whole_clone::work_in(&clone, &within, &places))
            .await
            .unwrap_or_else(|error| {
                Err(ReadWorktreeError::NotRead {
                    path: path.into(),
                    reason: error.to_string(),
                    nested: Vec::new(),
                    worktrees: BTreeSet::new(),
                })
            })
    }

    async fn remove_clone(
        &self,
        clone: &CloneToRemove,
        within: &Path,
    ) -> Result<Option<LeftBehind>, RemoveWorktreeError> {
        let (to_remove, within) = (clone.clone(), within.to_path_buf());
        tokio::task::spawn_blocking(move || whole_clone::remove(&to_remove, &within))
            .await
            .unwrap_or_else(|error| Err(not_removed(&clone.path, error)))
    }

    async fn resolve(&self, paths: &BTreeSet<PathBuf>) -> BTreeMap<PathBuf, PathBuf> {
        let paths = paths.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            let each = paths.into_iter().map(|path| (path.clone(), real(&path)));
            each.collect()
        });
        resolved.await.unwrap_or_else(|error| {
            tracing::error!(%error, "paths were not resolved");
            BTreeMap::new()
        })
    }

    async fn measure_build_directories(
        &self,
        path: &Path,
    ) -> Result<Vec<BuildDirectory>, BuildDirectoriesError> {
        of_build_directories(path, build_directories::measure).await
    }

    async fn clean_build_directories(&self, path: &Path) -> Result<Cleaned, BuildDirectoriesError> {
        of_build_directories(path, build_directories::clean).await
    }

    async fn is_there(&self, path: &Path) -> bool {
        let looked = tokio::fs::symlink_metadata(path).await;
        looked.map_or_else(|error| error.kind() != ErrorKind::NotFound, |_| true)
    }

    async fn remove_if_empty(&self, directory: &Path) -> Option<LeftBehind> {
        let path = directory.to_path_buf();
        let removed = tokio::task::spawn_blocking(move || {
            // It fails on a directory that holds something, which is what is asked.
            let error = std::fs::remove_dir(&path).err()?;
            let reason = match error.kind() {
                ErrorKind::NotFound => return None,
                ErrorKind::DirectoryNotEmpty => what_is_in(&path),
                _ => None,
            };
            Some(reason.unwrap_or_else(|| error.to_string()))
        });
        let reason = removed
            .await
            .unwrap_or_else(|error| Some(error.to_string()))?;
        tracing::info!(%reason, directory = %directory.display(), "the directory of a workspace stays");
        Some(LeftBehind {
            path: directory.into(),
            reason,
        })
    }
}

/// How many of the names in a directory are said.
const NAMED: usize = 3;

/// What is in `directory`, by its first names, or none when that cannot be read.
fn what_is_in(directory: &Path) -> Option<String> {
    let entries = std::fs::read_dir(directory).ok()?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| format!("`{}`", entry.file_name().to_string_lossy()))
        .collect();
    names.sort();
    let others = names.len().saturating_sub(NAMED);
    names.truncate(NAMED);
    if others > 0 {
        names.push(format!("{others} more"));
    }
    let last = names.pop()?;
    Some(match names.is_empty() {
        true => format!("it holds {last}"),
        false => format!("it holds {} and {last}", names.join(", ")),
    })
}

/// Runs `work` on the build directories of the worktree at `path`, where it may wait for the disk.
async fn of_build_directories<T: Send + 'static>(
    path: &Path,
    work: fn(&Path) -> Result<T, BuildDirectoriesError>,
) -> Result<T, BuildDirectoriesError> {
    let worktree = path.to_path_buf();
    tokio::task::spawn_blocking(move || work(&worktree))
        .await
        .unwrap_or_else(|error| {
            Err(BuildDirectoriesError {
                path: path.into(),
                reason: error.to_string(),
            })
        })
}

fn open(path: &Path) -> Result<GitoxideBackend, GitError> {
    GitoxideBackend::open(Some(&path.to_path_buf()), HashMap::new())
}

fn find(root: &Path, projects: &[PathBuf]) -> FoundCheckouts {
    let searched = komrade_git::checkouts_in(root);
    let mut found = FoundCheckouts {
        unreadable: searched.unreadable,
        ..FoundCheckouts::default()
    };
    for project in projects {
        match std::fs::read_dir(project) {
            Ok(mut entries) => {
                if entries.next().is_none() {
                    found.empty.insert(project.clone());
                }
            }
            Err(error) => {
                found
                    .unreadable
                    .entry(project.clone())
                    .or_insert_with(|| error.to_string());
            }
        }
    }
    for checkout in searched.checkouts {
        let path = checkout.path;
        let read = match checkout.kind {
            CheckoutKind::Checkout => read(&path).map(|worktree| found.worktrees.push(worktree)),
            CheckoutKind::Bare => open(&path).and_then(|git| origin_of(&git)).map(|origin| {
                found.bare_clones.push(FoundBareClone {
                    path: path.clone(),
                    origin,
                });
            }),
        };
        if let Err(error) = read {
            found.broken.insert(path, error.to_string());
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

/// The `origin` of `git`, when that is the URL of a repository.
fn origin_of(git: &GitoxideBackend) -> Result<Option<RemoteUrl>, GitError> {
    Ok(git.origin_url()?.and_then(|url| url.parse().ok()))
}

fn taken(
    clones: Vec<PathBuf>,
    folder: &Path,
    compare: &BTreeSet<BranchName>,
) -> Result<Taken, ReadTakenError> {
    let mut taken = Taken::default();
    for clone in clones {
        let branches = branches_of(&clone).map_err(|error| not_read(&clone, error))?;
        let checked_out = clone_of(&clone)
            .map_err(|error| error.to_string())
            .and_then(|common| checked_out_in(&common).map_err(|error| error.to_string()))
            .map_err(|error| not_read(&clone, error))?;
        taken.checked_out.insert(clone.clone(), checked_out);
        let mut standings = BTreeMap::new();
        for branch in branches.intersection(compare) {
            let standing = standing_of(&clone, branch).map_err(|error| not_read(&clone, error))?;
            standings.extend(standing.map(|standing| (branch.clone(), standing)));
        }
        taken.standings.insert(clone.clone(), standings);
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

/// How `branch` of the clone at `path` stands to the one of `origin`. None when neither is there.
fn standing_of(path: &Path, branch: &BranchName) -> Result<Option<Standing>, GitError> {
    let in_clone = commit_of(path, &[&format!("refs/heads/{branch}")]);
    let on_origin = commit_of(path, &[&format!("refs/remotes/origin/{branch}")]);
    let (ours, theirs) = match (in_clone, on_origin) {
        (None, None) => return Ok(None),
        (Some(_), None) => return Ok(Some(Standing::NotOnOrigin)),
        (None, Some(_)) => return Ok(Some(Standing::OnOriginAlone)),
        (Some(ours), Some(theirs)) => (ours, theirs),
    };
    let range = format!("{ours}...{theirs}");
    let counted = run_git_at(path, &["rev-list", "--left-right", "--count", &range])?;
    let mut counts = counted.split_whitespace().map(str::parse);
    match (counts.next(), counts.next()) {
        (Some(Ok(ahead)), Some(Ok(behind))) => Ok(Some(Standing::Both { ahead, behind })),
        _ => Err(GitError::CommandError(format!(
            "git counted no commits of `{branch}`: {counted}"
        ))),
    }
}

fn read(path: &Path) -> Result<FoundWorktree, GitError> {
    let git = open(path)?;
    Ok(FoundWorktree {
        path: path.into(),
        origin: origin_of(&git)?,
        branch: git
            .worked_on()?
            .and_then(|branch| BranchName::new(&branch).ok()),
        kind: if path.join(".git").is_dir() {
            WorktreeKind::Clone
        } else {
            match CutOff::at(path).map(|it| it.begun()) {
                Some(Begun::Making) => WorktreeKind::HalfMade,
                Some(Begun::Removing) => WorktreeKind::HalfRemoved,
                None => WorktreeKind::Linked,
            }
        },
    })
}

fn make(worktree: &WorktreeToMake) -> Result<MadeWorktree, MakeWorktreeError> {
    let WorktreeToMake {
        clone,
        path,
        branch,
        start,
        at_path,
    } = worktree;
    let common = clone_of(clone).map_err(|error| not_made(worktree, error))?;
    let there = is_there(path).map_err(|error| not_made(worktree, error))?;
    let at_work = match (at_path, there) {
        (_, false) => match Gone::from(&common, path).map_err(|error| not_made(worktree, error))? {
            None => AtWork::begin(&common),
            Some(gone) => {
                let at_work = if gone.was_being_made() {
                    AtWork::alone(&common)
                } else {
                    AtWork::begin(&common)
                };
                at_work.and_then(|at_work| gone.forget(clone, branch).map(|()| at_work))
            }
        },
        (AtPath::Nothing, true) => {
            return Err(MakeWorktreeError::PathTaken { path: path.clone() });
        }
        (AtPath::HalfMade { within }, true) => {
            if let Some(link) = link_to(path, within) {
                return Err(not_made(worktree, is_a_link(&link)));
            }
            let at_work = AtWork::alone(&common).map_err(|error| not_held(worktree, error))?;
            if let Some(made) = clear_for(worktree, &common)? {
                return Ok(made);
            }
            Ok(at_work)
        }
    }
    .map_err(|error| not_held(worktree, error))?;
    let in_clone = format!("refs/heads/{branch}");
    let on_origin = format!("refs/remotes/origin/{branch}");

    let base = match start {
        BranchStart::Existing => {
            if let Some(commit) = commit_of(clone, &[&in_clone]) {
                return add(worktree, at_work, commit, BranchOfMade::WasThere);
            }
            let Some(commit) = commit_of(clone, &[&on_origin]) else {
                return Err(MakeWorktreeError::NoBranch {
                    branch: branch.clone(),
                });
            };
            // By its whole name: git would guess, and take a tag or the branch of another remote for it.
            make_branch(worktree, &["--track", branch.as_str(), &on_origin])?;
            return add(worktree, at_work, commit, BranchOfMade::New);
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
    let is_of_clone = matches!(start, BranchStart::Branch { .. })
        && standing_of(clone, &base)
            .map_err(|error| not_made(worktree, error))?
            .is_some_and(|standing| !standing.starts_from_origin());
    let bases = match is_of_clone {
        true => [&*base_in_clone, &*base_on_origin],
        false => [&*base_on_origin, &*base_in_clone],
    };
    // From a commit and not from a branch, so that the new branch follows none.
    let Some(commit) = commit_of(clone, &bases) else {
        return Err(MakeWorktreeError::NoBranch { branch: base });
    };
    make_branch(worktree, &["--no-track", branch.as_str(), &commit])?;
    add(worktree, at_work, commit, BranchOfMade::New)
}

/// Makes the branch of `worktree` with `args`, by itself: git refuses when there is one, so that one that it made is
/// known to be ours.
fn make_branch(worktree: &WorktreeToMake, args: &[&str]) -> Result<(), MakeWorktreeError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(&worktree.clone)
        .arg("branch")
        .args(args)
        .env("LANGUAGE", "en")
        .output()
        .map_err(|error| not_made(worktree, error))?;
    if output.status.success() {
        return Ok(());
    }
    let branch = &worktree.branch;
    // Somebody made it since we looked.
    if commit_of(&worktree.clone, &[&format!("refs/heads/{branch}")]).is_some() {
        return Err(MakeWorktreeError::BranchTaken {
            branch: branch.clone(),
        });
    }
    let reason = format!(
        "git did not make the branch `{branch}`: {}",
        cut_off::said(&output)
    );
    Err(not_made(worktree, reason))
}

/// Has git add `worktree`, which checks out `commit`, and takes back what is there of it when that fails.
fn add(
    worktree: &WorktreeToMake,
    at_work: AtWork,
    commit: String,
    branch: BranchOfMade,
) -> Result<MadeWorktree, MakeWorktreeError> {
    let made = MadeWorktree { commit, branch };
    let path = &worktree.path;
    let added = at_work.add_worktree(&worktree.clone, path, &worktree.branch);
    drop(at_work);
    let (reason, taken_back) = match added {
        Ok(()) => return Ok(made),
        Err(NotAdded::Nothing { reason }) => {
            (reason, taking_back::take_back_branch(worktree, &made))
        }
        Err(NotAdded::Whole { reason }) => {
            let within = path.parent().unwrap_or(path);
            (reason, taking_back::take_back(worktree, &made, within))
        }
        Err(NotAdded::CutOff { reason }) => {
            let error = not_removed(path, "git did not finish it");
            (reason, Err(TakeBackError::Worktree { error }))
        }
    };
    match taken_back {
        Ok(()) => Err(not_made(worktree, reason)),
        Err(left) => Err(MakeWorktreeError::HalfMade {
            path: path.clone(),
            reason,
            error: Box::new(left),
        }),
    }
}

/// Clears the way for `worktree`, whose own try to make it, or to take it back, was cut off in the clone with the git
/// directory `common`. One that was made whole by then is returned, and stays.
///
/// Anything else at its path stays, and so does one with a file in it that git did not put there.
fn clear_for(
    worktree: &WorktreeToMake,
    common: &Path,
) -> Result<Option<MadeWorktree>, MakeWorktreeError> {
    let path = &worktree.path;
    let is_ours = |found: &FoundWorktree| {
        found.branch.as_ref() == Some(&worktree.branch)
            && clone_of(path).is_ok_and(|of_path| of_path == common)
    };
    let cut_off = CutOff::at(path)
        .filter(|_| read(path).as_ref().is_ok_and(is_ours))
        .ok_or_else(|| MakeWorktreeError::PathTaken { path: path.clone() })?;
    let not_cleared = |error| not_made(worktree, error);
    if cut_off.begun() == Begun::Removing {
        // Nobody asked to remove it but komrade, so whatever came into it stays.
        nothing_came(path).map_err(|error| not_made(worktree, error))?;
        let cleared = cut_off.clear_what_git_made(&worktree.clone);
        return cleared.map(|()| None).map_err(not_cleared);
    }
    if cut_off.is_made()
        && let Some(commit) = commit_of(path, &["HEAD"])
    {
        cut_off.unlock(&worktree.clone).map_err(not_cleared)?;
        let branch = BranchOfMade::WasThere;
        return Ok(Some(MadeWorktree { commit, branch }));
    }
    match cut_off.files_of_others() {
        Ok(0) => cut_off
            .clear(&worktree.clone)
            .map(|()| None)
            .map_err(not_cleared),
        Ok(count) => {
            let reason = format!(
                "git was cut off while making it, and did not make {count} of the files there"
            );
            Err(not_made(worktree, reason))
        }
        Err(error) => Err(not_made(worktree, error)),
    }
}

/// The commit of the first of `references` that the clone at `clone` has.
fn commit_of(clone: &Path, references: &[&str]) -> Option<String> {
    references.iter().find_map(|reference| {
        let commit = format!("{reference}^{{commit}}");
        run_git_at(clone, &["rev-parse", "--verify", "--quiet", &commit]).ok()
    })
}

/// The symbolic link at `path`, or between it and `within`: what is there is somewhere else, and may be another
/// worktree.
fn link_to(path: &Path, within: &Path) -> Option<PathBuf> {
    path.ancestors()
        .take_while(|part| *part != within)
        .chain([path])
        .find(|part| part.is_symlink())
        .map(Path::to_path_buf)
}

fn is_a_link(link: &Path) -> String {
    format!("`{}` is a symbolic link", link.display())
}

/// Whether something is at `path`. Not known when a directory around it cannot be read.
fn is_there(path: &Path) -> std::io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if [ErrorKind::NotFound, ErrorKind::NotADirectory].contains(&error.kind()) => {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// What is at the place of a worktree.
enum Place {
    /// Something with a `.git`.
    Checkout,
    /// No worktree, and there is none any more.
    Gone,
    /// No worktree, and whether there is one is not known: `reason` says why.
    Unseen { reason: String },
    /// The directory of the project is missing or cannot be read, so nothing is known of what is in it.
    NoProject { reason: String },
}

/// What is at `path`, the place of a worktree `within` the directory of a project.
///
/// Nothing there is proof only when that directory is not as empty as a place where no disk is mounted.
fn place_of(path: &Path, within: &Path) -> std::io::Result<Place> {
    let first = std::fs::read_dir(within).and_then(|mut entries| entries.next().transpose());
    let is_empty = match first {
        Ok(first) => first.is_none(),
        Err(error) => {
            let reason = format!("`{}` cannot be read: {error}", within.display());
            return Ok(Place::NoProject { reason });
        }
    };
    if is_there(&path.join(".git"))? {
        return Ok(Place::Checkout);
    }
    Ok(if is_empty {
        let reason = format!(
            "`{}` is empty, so its disk may be missing",
            within.display()
        );
        Place::Unseen { reason }
    } else {
        Place::Gone
    })
}

fn work_in(
    path: &Path,
    within: &Path,
    places: &BTreeMap<PathBuf, WorkspaceAddress>,
) -> Result<WorkAt, ReadWorktreeError> {
    let stays = |reason: String| ReadWorktreeError::Stays {
        path: path.into(),
        reason,
    };
    if let Some(link) = link_to(path, within) {
        return Err(stays(is_a_link(&link)));
    }
    // Without a `.git`, git would read whatever repository is above the directory.
    match place_of(path, within).map_err(|error| stays(error.to_string()))? {
        Place::Checkout => {}
        Place::Gone => {
            cut_off_there(path, within).map_err(|error| match error {
                RemoveWorktreeError::NothingFound { path, reason } => {
                    ReadWorktreeError::NothingFound { path, reason }
                }
                RemoveWorktreeError::WithoutGit { path } => ReadWorktreeError::WithoutGit { path },
                RemoveWorktreeError::NotRemoved { reason, .. } => stays(reason),
                other => stays(other.to_string()),
            })?;
            return Ok(WorkAt {
                path: path.into(),
                is_there: false,
                repository: None,
                branch: None,
                head: None,
                work: WorkToLose::default(),
                nested: Vec::new(),
                worktrees: BTreeSet::new(),
            });
        }
        Place::Unseen { reason } => {
            let path = path.into();
            return Err(ReadWorktreeError::NothingFound { path, reason });
        }
        Place::NoProject { reason } => return Err(stays(reason)),
    }
    if !path.join(".git").is_file() {
        return Err(stays("it is no linked worktree".into()));
    }
    if cut_off::is_locked_by_somebody(path) {
        return Err(stays("somebody locked it".into()));
    }
    let (nested, worktrees) = match search(path) {
        Ok(searched) => {
            let worktrees = worktrees_elsewhere(path, within, &searched).map_err(stays)?;
            (Ok(read_nested(searched.nested)), worktrees)
        }
        Err(error) => (Err(error), BTreeSet::new()),
    };
    let read = || {
        let found = read(path).map_err(|error| error.to_string())?;
        Ok((found, work_to_lose(path)?))
    };
    let found = nested.as_deref().unwrap_or_default();
    let of_workspaces = places_in(path, places, found);
    let with_places = |mut nested: Vec<Nested>| {
        nested.extend(of_workspaces);
        nested
    };
    match (read(), nested) {
        (Ok((found, there)), Ok(nested)) => Ok(WorkAt {
            path: path.into(),
            is_there: true,
            repository: found.repository().cloned(),
            branch: found.branch,
            head: there.head,
            work: there.work,
            nested: with_places(nested),
            worktrees,
        }),
        (Err(reason), nested) => Err(ReadWorktreeError::NotRead {
            path: path.into(),
            reason,
            nested: with_places(nested.unwrap_or_default()),
            worktrees,
        }),
        (Ok(_), Err(error)) => Err(ReadWorktreeError::NotRead {
            path: path.into(),
            reason: error.to_string(),
            nested: with_places(Vec::new()),
            worktrees,
        }),
    }
}

/// The work in a worktree, with the commit it was read at.
struct WorkThere {
    work: WorkToLose,
    head: Option<HeadAt>,
}

impl WorkThere {
    fn new(uncommitted: usize, commits: CommitsAt) -> Self {
        Self {
            work: work_of(uncommitted, commits.all()),
            head: commits.head.map(|head| HeadAt {
                commit: head.commit,
                unpushed: head.unpushed,
            }),
        }
    }

    /// What would be lost when the branch was merged at the commit `merged_at`.
    fn left_when_merged_at(self, merged_at: Option<&str>) -> WorkToLose {
        match self.head {
            Some(head) if merged_at == Some(head.commit.as_str()) => {
                self.work.without_commits_of(&head)
            }
            _ => self.work,
        }
    }
}

/// The work in the worktree at `path`, or why it could not be read.
fn work_to_lose(path: &Path) -> Result<WorkThere, String> {
    if let Some(cut_off) = CutOff::at(path) {
        // Git would call every file that is not there a change.
        let uncommitted = cut_off
            .files_of_others()
            .map_err(|error| error.to_string())?;
        let commits = command::unpushed_commits(path).map_err(|error| error.to_string())?;
        return Ok(WorkThere::new(uncommitted, commits));
    }
    work_in_whole(path)
}

/// The work in the worktree at `path`, which has all its files.
fn work_in_whole(path: &Path) -> Result<WorkThere, String> {
    let work = command::unsaved_work(path).map_err(|error| error.to_string())?;
    Ok(WorkThere::new(work.uncommitted, work.commits))
}

pub(crate) fn work_of(uncommitted: usize, commits: UnpushedCommits) -> WorkToLose {
    WorkToLose {
        uncommitted,
        unpushed: commits.unpushed,
        only_tagged: commits.only_tagged,
    }
}

/// What is known of a place where no `.git` is, and no file either.
enum NoWorktree {
    /// Its making or its removal was cut off, and the clone still knows it.
    CutOff {
        clone: PathBuf,
        gone: Gone,
    },
    /// Git lists a worktree there, whose directory is empty or gone.
    KnownToGit,
    Unknown,
}

/// What git still knows of the worktree at `path`, where no `.git` is.
///
/// Its clone is not known any more, so it is looked for `within` the directory of the project. When none there knows
/// the worktree, there is nothing, unless one could not be read: that may be the one.
///
/// # Errors
///
/// When files are left there, whoever knows of it: nobody says whose they are.
fn cut_off_there(path: &Path, within: &Path) -> Result<NoWorktree, RemoveWorktreeError> {
    let searched = komrade_git::checkouts_in(within);
    let mut unread = searched.unreadable;
    let mut clones = BTreeSet::new();
    for checkout in searched.checkouts {
        match clone_of(&checkout.path) {
            Ok(clone) => {
                clones.insert(clone);
            }
            Err(error) => {
                // A linked worktree whose clone is gone is no clone itself.
                if checkout.kind == CheckoutKind::Bare || checkout.path.join(".git").is_dir() {
                    unread.insert(checkout.path, error.to_string());
                }
            }
        }
    }
    let mut cut_off = None;
    let mut is_known = false;
    for clone in clones {
        match Gone::from(&clone, path) {
            Ok(Some(gone)) if gone.was_being_made() || gone.was_being_removed() => {
                cut_off = Some((clone, gone));
                break;
            }
            // On a disk that is not always there, which somebody locks it for, its directory is an empty one.
            Ok(Some(gone)) => is_known |= !gone.is_locked(),
            Ok(None) => {}
            Err(error) => {
                unread.insert(clone, error.to_string());
            }
        }
    }
    let first = std::fs::read_dir(path).and_then(|mut entries| entries.next().transpose());
    match first {
        Ok(None) => {}
        Ok(Some(_)) => return Err(RemoveWorktreeError::WithoutGit { path: path.into() }),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            let reason =
                format!("its `.git` is gone, and what is left there cannot be read: {error}");
            return Err(not_removed(path, reason));
        }
    }
    if let Some((clone, gone)) = cut_off {
        return Ok(NoWorktree::CutOff { clone, gone });
    }
    let Some((place, reason)) = unread.pop_first() else {
        return Ok(if is_known {
            NoWorktree::KnownToGit
        } else {
            NoWorktree::Unknown
        });
    };
    let reason = format!(
        "its clone may be in `{}`, which cannot be read: {reason}",
        place.display()
    );
    let path = path.into();
    Err(RemoveWorktreeError::NothingFound { path, reason })
}

/// Has git forget the worktree at `path`, where no `.git` is, when its making or its removal was cut off: git would
/// keep its branch checked out there for ever.
fn forget_gone(path: &Path, within: &Path) -> Result<(), RemoveWorktreeError> {
    let (clone, gone) = match cut_off_there(path, within)? {
        NoWorktree::CutOff { clone, gone } => (clone, gone),
        NoWorktree::KnownToGit => return remove_empty(path),
        NoWorktree::Unknown => return Ok(()),
    };
    let _alone = gone
        .was_being_made()
        .then(|| AtWork::alone(&clone))
        .transpose()
        .map_err(|error| not_free(path, error))?;
    remove_empty(path)?;
    gone.clear(&clone).map_err(|error| not_removed(path, error))
}

/// Removes the directory at `path`, in which nothing was found, when it is there.
fn remove_empty(path: &Path) -> Result<(), RemoveWorktreeError> {
    match std::fs::remove_dir(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            let reason = format!("files are left there, and its `.git` is gone: {error}");
            Err(not_removed(path, reason))
        }
        _ => Ok(()),
    }
}

/// Which files go with a worktree whose work is not to be lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GoesWith {
    /// Also what git ignores, as what a build leaves.
    WhatGitIgnores,
    /// What git checked out alone: nobody asked to remove anything.
    WhatGitCheckedOut,
}

/// Refuses when a file is in the worktree at `path` that git did not check out.
fn nothing_came(path: &Path) -> Result<(), RemoveWorktreeError> {
    let came = cut_off::files_that_came(path).map_err(|error| not_removed(path, error))?;
    let Some(first) = came.first() else {
        return Ok(());
    };
    let first = first.display();
    Err(not_removed(
        path,
        match came.len() {
            1 => format!("git did not check out `{first}`, which is in it"),
            count => format!("git did not check out {count} of the files in it, as `{first}`"),
        },
    ))
}

fn remove(
    worktree: &WorktreeToRemove,
    within: &Path,
    goes: GoesWith,
) -> Result<(), RemoveWorktreeError> {
    let WorktreeToRemove {
        path,
        if_work_is_lost,
        named,
        merged_at,
    } = worktree;
    let (if_work_is_lost, merged_at) = (*if_work_is_lost, merged_at.as_deref());
    if let Some(link) = link_to(path, within) {
        return Err(not_removed(path, is_a_link(&link)));
    }
    let git_link = path.join(".git");
    match place_of(path, within).map_err(|error| not_removed(path, error))? {
        Place::Checkout => {}
        Place::Gone => return forget_gone(path, within),
        Place::Unseen { reason } => {
            let path = path.into();
            return Err(RemoveWorktreeError::NothingFound { path, reason });
        }
        Place::NoProject { reason } => return Err(not_removed(path, reason)),
    }
    if git_link.is_dir() {
        return Err(RemoveWorktreeError::IsClone { path: path.into() });
    }
    if !git_link.is_file() {
        return Err(not_removed(path, "it is no worktree"));
    }
    let clone = match (clone_of(path), if_work_is_lost) {
        (Ok(clone), _) => clone,
        (Err(error), IfWorkIsLost::Refuse) => return Err(not_removed(path, error)),
        // Its clone does not know it any more, so git cannot remove it.
        (Err(_), IfWorkIsLost::LoseIt) => {
            is_all_named(path, within, named)?;
            has_its_git(path)?;
            return remove_all_but_its_link(path)
                .and_then(|()| std::fs::remove_dir_all(path))
                .map_err(|error| half_removed(path, error));
        }
    };
    if clone.starts_with(path) {
        return Err(RemoveWorktreeError::IsClone { path: path.into() });
    }
    let cut_off = CutOff::at(path);
    // Held until it is gone.
    let _alone = cut_off
        .as_ref()
        .is_some_and(|it| it.begun() == Begun::Making)
        .then(|| AtWork::alone(&clone))
        .transpose()
        .map_err(|error| not_free(path, error))?;
    if if_work_is_lost == IfWorkIsLost::Refuse {
        is_none_lost(path, work_to_lose(path), merged_at)?;
    }
    let none_came = || match goes {
        GoesWith::WhatGitIgnores => Ok(()),
        GoesWith::WhatGitCheckedOut => nothing_came(path),
    };
    none_came()?;
    let was_whole = cut_off.is_none();
    let begun = cut_off
        .map_or_else(|| CutOff::begin_removal(path), Ok)
        .map_err(|error| not_removed(path, error))?;
    let looked_again = || {
        if was_whole && if_work_is_lost == IfWorkIsLost::Refuse {
            is_none_lost(path, work_in_whole(path), merged_at)?;
        }
        none_came()?;
        is_all_named(path, within, named)?;
        has_its_git(path)
    };
    if let Err(refused) = looked_again() {
        if was_whole && let Err(error) = begun.unlock(&clone) {
            tracing::warn!(%error, path = %path.display(), "a worktree that stays is still locked");
        }
        return Err(refused);
    }
    let cleared = match goes {
        GoesWith::WhatGitIgnores => begun.clear(&clone),
        GoesWith::WhatGitCheckedOut => begun.clear_what_git_made(&clone),
    };
    cleared.map_err(|error| half_removed(path, error))
}

/// Refuses the worktree at `path` when its `.git` went since it was looked at: nobody agreed to lose the files that are
/// left then.
fn has_its_git(path: &Path) -> Result<(), RemoveWorktreeError> {
    match is_there(&path.join(".git")) {
        Ok(true) => Ok(()),
        Ok(false) => Err(RemoveWorktreeError::WithoutGit { path: path.into() }),
        Err(error) => Err(not_removed(path, error)),
    }
}

/// Whether everything that would go with the worktree or the clone at `path`, or lose its clone, is among `named`.
fn is_all_named(
    path: &Path,
    within: &Path,
    named: &BTreeSet<PathBuf>,
) -> Result<(), RemoveWorktreeError> {
    let searched = search(path).map_err(|error| not_removed(path, error))?;
    let worktrees =
        worktrees_elsewhere(path, within, &searched).map_err(|reason| not_removed(path, reason))?;
    if let Some(worktree) = worktrees.difference(named).next() {
        let worktree = worktree.display();
        let reason =
            format!("the worktree `{worktree}` would lose its clone, and nobody agreed to that");
        return Err(not_removed(path, reason));
    }
    match first_not_named(searched.nested, named).map_err(|error| not_removed(path, error))? {
        None => Ok(()),
        Some(repository) => Err(RemoveWorktreeError::HoldsRepository {
            path: path.into(),
            repository,
        }),
    }
}

/// Whether the worktree at `path`, with `work` in it, can go without losing any, when its branch was merged at the
/// commit `merged_at`.
fn is_none_lost(
    path: &Path,
    work: Result<WorkThere, String>,
    merged_at: Option<&str>,
) -> Result<(), RemoveWorktreeError> {
    let work = work.map_err(|reason| not_removed(path, reason))?;
    let work = work.left_when_merged_at(merged_at);
    if work.is_none() {
        return Ok(());
    }
    Err(RemoveWorktreeError::WorkWouldBeLost {
        path: path.into(),
        work,
    })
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

/// That `worktree` was not made, because its clone could not be held.
fn not_held(worktree: &WorktreeToMake, error: std::io::Error) -> MakeWorktreeError {
    match error.kind() {
        ErrorKind::ResourceBusy => MakeWorktreeError::GitAtWork {
            path: worktree.path.clone(),
        },
        _ => not_made(worktree, error),
    }
}

/// That the worktree at `path` was not removed, because its clone could not be held.
fn not_free(path: &Path, error: std::io::Error) -> RemoveWorktreeError {
    match error.kind() {
        ErrorKind::ResourceBusy => RemoveWorktreeError::GitAtWork { path: path.into() },
        _ => not_removed(path, error),
    }
}

fn half_removed(path: &Path, reason: impl ToString) -> RemoveWorktreeError {
    RemoveWorktreeError::HalfRemoved {
        path: path.into(),
        reason: reason.to_string(),
    }
}

fn not_removed(path: &Path, reason: impl ToString) -> RemoveWorktreeError {
    RemoveWorktreeError::NotRemoved {
        path: path.into(),
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_whose_git_went_while_it_was_to_go_is_not_emptied() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        std::fs::write(path.join("mine"), "text").unwrap();
        std::fs::write(path.join(".git"), "gitdir: /elsewhere").unwrap();
        assert_eq!(has_its_git(path), Ok(()));

        std::fs::remove_file(path.join(".git")).unwrap();

        let path = path.to_path_buf();
        assert_eq!(
            has_its_git(&path),
            Err(RemoveWorktreeError::WithoutGit { path })
        );
    }
}
