//! Where the clone of a repository is, and what review calls the refs it keeps in one.

use std::path::{Component, Path, PathBuf};

use komrade_kernel::Repository;
use komrade_review::{BranchName, CommitId};

/// The directory of the clone of `repository` below `directory`: `<host>/<owner>/<name>.git`.
///
/// `None` when a part of the repository's name is no name of a directory, such as `..`:
/// its clone would be somewhere else than below `directory`.
pub(crate) fn clone_path(directory: &Path, repository: &Repository) -> Option<PathBuf> {
    let below: PathBuf = [
        repository.host(),
        repository.owner(),
        &format!("{}.git", repository.name()),
    ]
    .iter()
    .collect();
    below
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        .then(|| directory.join(below))
}

/// What the ref of each head starts with.
pub(crate) const HEADS: &str = "refs/komrade/heads/";

/// The ref that keeps the head `commit`.
pub(crate) fn head_ref(commit: &CommitId) -> String {
    format!("{HEADS}{commit}")
}

/// The head that the ref `reference` keeps, when it is one of a head.
pub(crate) fn head_of(reference: &str) -> Option<CommitId> {
    CommitId::new(reference.strip_prefix(HEADS)?).ok()
}

/// The ref that holds the base branch `branch`, as it was last fetched.
///
/// The name of the branch is written as one segment, so a branch `feature` and a branch `feature/one`
/// are two refs that never stand in each other's way.
pub(crate) fn base_ref(branch: &BranchName) -> String {
    let segment = branch.as_str().replace('%', "%25").replace('/', "%2F");
    format!("refs/komrade/bases/{segment}")
}

/// The ref of the branch `branch` on its forge.
pub(crate) fn branch_ref(branch: &BranchName) -> String {
    format!("refs/heads/{branch}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(text: &str) -> Repository {
        text.parse().expect("a repository")
    }

    #[test]
    fn the_clone_of_a_repository_is_below_its_host_and_its_owner() {
        let directory = Path::new("/data/review/clones");

        assert_eq!(
            clone_path(directory, &repository("example.com/acme/widgets")),
            Some(PathBuf::from(
                "/data/review/clones/example.com/acme/widgets.git"
            ))
        );
        assert_eq!(
            clone_path(directory, &repository("example.com/acme/tools/widgets")),
            Some(PathBuf::from(
                "/data/review/clones/example.com/acme/tools/widgets.git"
            ))
        );
    }

    #[test]
    fn a_repository_whose_host_leaves_the_directory_has_no_clone() {
        let directory = Path::new("/data/review/clones");

        assert_eq!(clone_path(directory, &repository("../acme/widgets")), None);
    }

    #[test]
    fn a_head_is_kept_under_its_commit_and_a_base_under_its_branch_as_one_segment() {
        let commit = CommitId::new(&"4be1c07f".repeat(5)).expect("a commit");
        let branch = BranchName::new("feature/50%/one").expect("a branch");

        assert_eq!(head_ref(&commit), format!("refs/komrade/heads/{commit}"));
        assert_eq!(head_of(&head_ref(&commit)), Some(commit));
        assert_eq!(head_of(&base_ref(&branch)), None);
        assert_eq!(
            base_ref(&branch),
            "refs/komrade/bases/feature%2F50%25%2Fone"
        );
        assert_eq!(branch_ref(&branch), "refs/heads/feature/50%/one");
    }
}
