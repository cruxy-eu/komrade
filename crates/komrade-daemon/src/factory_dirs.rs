//! The directories of the factories on this machine: made, and searched for clones.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use komrade_fleet::{FactoryDir, FactoryDirs, FactoryDirsError, FoundClone};

use crate::checkouts::repository_of;

/// [`FactoryDirs`] on this machine's disk. It works on Tokio's blocking pool.
#[derive(Debug, Clone, Copy, Default)]
pub struct MachineFactoryDirs;

impl FactoryDirs for MachineFactoryDirs {
    async fn make(&self, directory: &FactoryDir) -> Result<FactoryDir, FactoryDirsError> {
        let path = directory.as_path().to_path_buf();
        tokio::task::spawn_blocking(move || make(&path))
            .await
            .unwrap_or_else(|error| Err(failed(error)))
    }

    async fn clones_in(&self, directory: &FactoryDir) -> BTreeSet<FoundClone> {
        let path = directory.as_path().to_path_buf();
        tokio::task::spawn_blocking(move || clones_in(path))
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, %directory, "the directory of a factory could not be searched");
                BTreeSet::new()
            })
    }
}

fn failed(reason: impl ToString) -> FactoryDirsError {
    FactoryDirsError {
        reason: reason.to_string(),
    }
}

/// Makes the directory at `path` when it is not there, and returns it with every symbolic link in it followed.
fn make(path: &Path) -> Result<FactoryDir, FactoryDirsError> {
    std::fs::create_dir_all(path).map_err(failed)?;
    let path = path.canonicalize().map_err(failed)?;
    let text = path
        .to_str()
        .ok_or_else(|| failed("its path is no UTF-8 text"))?;
    FactoryDir::new(text).map_err(failed)
}

/// What a directory is to the search.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    /// A checkout or a bare clone: a clone, with nothing to look for in it.
    Checkout,
    /// A directory that has a clone hidden in it and its worktrees next to that, as `.bare` with a `.git` file
    /// that names it: a clone, and a directory to look into.
    AroundClone,
    /// Any other directory, to look into.
    Plain,
}

fn kind_of(directory: &Path) -> Kind {
    let git = directory.join(".git");
    if git.is_dir() {
        return Kind::Checkout;
    }
    if let Ok(text) = std::fs::read_to_string(&git) {
        let named = text.trim().trim_start_matches("gitdir:").trim();
        let within = directory
            .join(named)
            .canonicalize()
            .is_ok_and(|git_directory| git_directory.starts_with(directory));
        return if within {
            Kind::AroundClone
        } else {
            Kind::Checkout
        };
    }
    let bare = directory.join("HEAD").is_file()
        && directory.join("objects").is_dir()
        && directory.join("refs").is_dir();
    if bare { Kind::Checkout } else { Kind::Plain }
}

/// Every clone and worktree in `root`, itself among them, whose `origin` names a repository.
///
/// It looks into no hidden directory, into no checkout and through no symbolic link. What it cannot read has none.
fn clones_in(root: PathBuf) -> BTreeSet<FoundClone> {
    let mut found = BTreeSet::new();
    let mut to_search = vec![root];
    while let Some(directory) = to_search.pop() {
        let kind = kind_of(&directory);
        if kind != Kind::Checkout {
            to_search.extend(visible_directories(&directory));
        }
        if kind != Kind::Plain
            && let Some(repository) = repository_of(&directory)
        {
            found.insert(FoundClone {
                path: directory,
                repository,
            });
        }
    }
    found
}

/// The directories in `directory` whose names do not start with a dot.
fn visible_directories(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn git(directory: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(directory)
            .args(args)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    }

    /// A clone at `directory`, whose `origin` is `origin` when there is one, made by `git init` with `args`.
    fn clone_at(directory: &Path, args: &[&str], origin: Option<&str>) {
        fs::create_dir_all(directory).expect("a directory");
        git(directory, &[&["init", "--quiet"], args].concat());
        if let Some(origin) = origin {
            git(directory, &["remote", "add", "origin", origin]);
        }
    }

    fn found(path: PathBuf, repository: &str) -> FoundClone {
        FoundClone {
            path,
            repository: repository.parse().expect("a repository"),
        }
    }

    #[test]
    fn the_clones_in_a_directory_are_found_at_any_depth_and_never_in_a_checkout() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path().canonicalize().expect("a path");
        clone_at(&root.join("api"), &[], Some("git@github.com:acme/api.git"));
        clone_at(
            &root.join("api/vendor/lib"),
            &[],
            Some("git@github.com:acme/lib.git"),
        );
        clone_at(&root.join("scratch"), &[], None);
        clone_at(
            &root.join(".hidden"),
            &[],
            Some("git@github.com:acme/hidden.git"),
        );
        clone_at(
            &root.join("more/web.git"),
            &["--bare"],
            Some("https://github.com/acme/web"),
        );

        assert_eq!(
            clones_in(root.clone()),
            BTreeSet::from([
                found(root.join("api"), "github.com/acme/api"),
                found(root.join("more/web.git"), "github.com/acme/web"),
            ])
        );
    }

    #[test]
    fn a_directory_around_its_own_clone_is_a_clone_and_is_looked_into() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path().canonicalize().expect("a path");
        clone_at(
            &root.join(".bare"),
            &["--bare"],
            Some("git@github.com:acme/kp.git"),
        );
        fs::write(root.join(".git"), "gitdir: ./.bare\n").expect("written");
        clone_at(
            &root.join("0.19/docs"),
            &[],
            Some("git@github.com:acme/docs.git"),
        );

        assert_eq!(
            clones_in(root.clone()),
            BTreeSet::from([
                found(root.clone(), "github.com/acme/kp"),
                found(root.join("0.19/docs"), "github.com/acme/docs"),
            ])
        );
    }

    #[tokio::test]
    async fn a_directory_is_made_with_those_above_it_and_a_link_is_followed() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path().canonicalize().expect("a path");
        let dir = |path: PathBuf| FactoryDir::new(&path.to_string_lossy()).expect("a directory");
        std::os::unix::fs::symlink(&root, root.join("link")).expect("a link");
        fs::write(root.join("file"), "text").expect("written");

        let made = MachineFactoryDirs
            .make(&dir(root.join("link/work/kp")))
            .await;
        let again = MachineFactoryDirs.make(&dir(root.join("work/kp"))).await;
        let file = MachineFactoryDirs.make(&dir(root.join("file"))).await;

        assert_eq!(made, Ok(dir(root.join("work/kp"))));
        assert_eq!(again, made);
        assert!(root.join("work/kp").is_dir());
        assert!(file.is_err(), "{file:?}");
    }
}
