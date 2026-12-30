//! Where the clone of a repository is, and what review calls the refs it keeps in one.

use std::path::{Component, Path, PathBuf};

use komrade_kernel::Repository;
use komrade_review::{BranchName, ChangeHead, CommitId};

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

/// What the refs start with that keep the bases of the head `commit`, each as its forge had it when the head was fetched.
pub(crate) fn forge_bases(commit: &CommitId) -> String {
    format!("refs/komrade/forge-bases/{commit}/")
}

/// The ref that keeps the commit that `base` was at when the head `commit` was fetched with it from its forge.
///
/// A head can be in the clone before it is pushed, from the clone of the user, and the base that was fetched for another
/// head may be old by then. Compared with that one, a pull request would show commits of others as its own.
pub(crate) fn forge_base(commit: &CommitId, base: &BranchName) -> String {
    format!("{}{}", forge_bases(commit), segment(base))
}

/// The refs of the bases that `head`, one of the heads `which`, is compared with.
pub(crate) fn compared_with(which: ChangeHead, head: &CommitId, base: &BranchName) -> Vec<String> {
    match which {
        ChangeHead::Pushed => vec![forge_base(head, base)],
        ChangeHead::Local => bases(which, base).into_iter().map(|it| it.local).collect(),
    }
}

/// A base branch as it is where a head is fetched from, and the ref of the clone that holds it as it was last fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Base {
    pub(crate) remote: String,
    pub(crate) local: String,
}

/// Where the base branch `branch` of the heads `which` is.
///
/// The clone of the user has two of that name, and either may be missing. The one that it fetched from `origin` is where a
/// workspace starts, since the branch itself is often old. The branch itself is ahead in a stack that is not pushed yet.
pub(crate) fn bases(which: ChangeHead, branch: &BranchName) -> Vec<Base> {
    let segment = segment(branch);
    let base = |remote: String, kept_in: &str| Base {
        remote,
        local: format!("refs/komrade/{kept_in}/{segment}"),
    };
    match which {
        ChangeHead::Pushed => vec![base(branch_ref(branch), "bases")],
        ChangeHead::Local => vec![
            base(
                format!("refs/remotes/origin/{branch}"),
                "local-bases/origin",
            ),
            base(branch_ref(branch), "local-bases/heads"),
        ],
    }
}

/// The name of `branch` as one segment of a ref, so a branch `feature` and a branch `feature/one` are two refs that never
/// stand in each other's way.
fn segment(branch: &BranchName) -> String {
    branch.as_str().replace('%', "%25").replace('/', "%2F")
}

/// The ref of the branch `branch` in the repository that has it.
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
        let fetched = |which| {
            let bases = bases(which, &branch).into_iter();
            bases
                .map(|base| (base.remote, base.local))
                .collect::<Vec<_>>()
        };
        let refs = |remote: &str, local: &str| (remote.to_owned(), local.to_owned());

        assert_eq!(head_ref(&commit), format!("refs/komrade/heads/{commit}"));
        assert_eq!(head_of(&head_ref(&commit)), Some(commit.clone()));
        let base = forge_base(&commit, &branch);
        assert_eq!(
            base,
            format!("refs/komrade/forge-bases/{commit}/feature%2F50%25%2Fone")
        );
        assert!(base.starts_with(&forge_bases(&commit)));
        assert_eq!(head_of(&base), None);
        assert_eq!(
            fetched(ChangeHead::Pushed),
            [refs(
                "refs/heads/feature/50%/one",
                "refs/komrade/bases/feature%2F50%25%2Fone"
            )]
        );
        assert_eq!(
            fetched(ChangeHead::Local),
            [
                refs(
                    "refs/remotes/origin/feature/50%/one",
                    "refs/komrade/local-bases/origin/feature%2F50%25%2Fone"
                ),
                refs(
                    "refs/heads/feature/50%/one",
                    "refs/komrade/local-bases/heads/feature%2F50%25%2Fone"
                ),
            ]
        );
    }
}
