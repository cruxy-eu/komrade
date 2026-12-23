//! The repository that a directory is in.

use std::path::Path;

/// The checkout or the bare clone around `directory`, or `directory` itself: the nearest one. It need not be one that
/// git can read.
pub fn repository_around(directory: &Path) -> Option<&Path> {
    directory
        .ancestors()
        .find(|above| above.join(".git").exists() || is_bare(above))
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
}
