//! The repository that a directory is in.

use std::path::Path;

/// The checkout or the bare clone around `directory`, or `directory` itself: the nearest one. It need not be one that
/// git can read.
pub fn repository_around(directory: &Path) -> Option<&Path> {
    directory
        .ancestors()
        .find(|above| above.join(".git").exists() || is_bare(above))
}

/// Whether a worktree is checked out at `directory` itself. The directory around a bare clone, `.bare` with a `.git`
/// that leads to it, holds none, and neither does a bare clone.
pub fn is_checkout(directory: &Path) -> bool {
    if !directory.join(".git").exists() {
        return false;
    }
    match gix::open(directory) {
        Ok(repository) => repository.workdir().is_some(),
        // What git cannot read now may be one all the same.
        Err(_) => true,
    }
}

fn is_bare(directory: &Path) -> bool {
    directory.join("HEAD").is_file()
        && directory.join("objects").is_dir()
        && directory.join("refs").is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_checkout_or_bare_clone_is_the_one() {
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("widgets.git");
        let checkout = dir.path().join("main");
        for part in ["objects", "refs", "hooks"] {
            std::fs::create_dir_all(bare.join(part)).unwrap();
        }
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(checkout.join("src/api")).unwrap();
        std::fs::write(checkout.join(".git"), "gitdir: nowhere\n").unwrap();

        assert_eq!(
            repository_around(&checkout.join("src/api")),
            Some(&*checkout)
        );
        assert_eq!(repository_around(&bare.join("hooks")), Some(&*bare));
    }

    #[test]
    fn the_directory_around_a_bare_clone_is_no_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().join("clone");
        let around = dir.path().join("komrade");
        std::fs::create_dir_all(&clone).unwrap();
        std::fs::create_dir_all(around.join(".bare")).unwrap();
        gix::init(&clone).unwrap();
        gix::init_bare(around.join(".bare")).unwrap();
        std::fs::write(around.join(".git"), "gitdir: ./.bare\n").unwrap();

        assert!(is_checkout(&clone));
        assert!(!is_checkout(&around));
        assert_eq!(repository_around(&around), Some(&*around));
        assert!(!is_checkout(&around.join(".bare")));
    }
}
