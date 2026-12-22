//! The directories of the factories on this machine: made, and searched for clones.

use std::collections::BTreeSet;
use std::path::Path;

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
        tokio::task::spawn_blocking(move || clones_in(&path))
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

/// Every clone and worktree in `root`, itself among them, whose `origin` names a repository.
fn clones_in(root: &Path) -> BTreeSet<FoundClone> {
    let searched = komrade_git::checkouts_in(root);
    for (path, reason) in &searched.unreadable {
        tracing::warn!(path = %path.display(), reason, "no clones are known in a directory that cannot be read");
    }
    searched
        .checkouts
        .into_iter()
        .filter_map(|found| {
            Some(FoundClone {
                repository: repository_of(&found.path)?,
                path: found.path,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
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
            clones_in(&root),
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
            clones_in(&root),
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
