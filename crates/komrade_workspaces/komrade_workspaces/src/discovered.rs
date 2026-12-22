//! The worktrees that a machine found, and the address that komrade proposes for one.

use std::path::{Path, PathBuf};

use komrade_kernel::{
    BranchName, FactoryName, FolderName, RemoteUrl, Repository, WorkspaceAddress, WorkspaceName,
};

/// A worktree on this machine: one checkout of one repository, as git says it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundWorktree {
    pub path: PathBuf,
    /// The `origin` of its clone, when that is the URL of a repository.
    pub origin: Option<RemoteUrl>,
    /// What it has checked out. None when HEAD is detached.
    pub branch: Option<BranchName>,
    pub kind: WorktreeKind,
}

impl FoundWorktree {
    /// The repository that the `origin` of its clone names, when it names one.
    pub fn repository(&self) -> Option<&Repository> {
        self.origin.as_ref().map(RemoteUrl::repository)
    }
}

/// What a search of this machine found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundCheckouts {
    pub worktrees: Vec<FoundWorktree>,
    pub bare_clones: Vec<FoundBareClone>,
}

/// A clone with no checkout of its own: a bare one, or the directory around one that is hidden in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBareClone {
    pub path: PathBuf,
    pub origin: RemoteUrl,
}

/// What goes with a worktree when it is removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeKind {
    /// The main checkout of a clone: every branch of the clone, `.git` included.
    Clone,
    /// A linked worktree: its files alone, and its branch stays in the clone.
    Linked,
    /// A linked worktree that git began and did not finish: it still works on it, or was cut off.
    HalfMade,
}

/// A worktree below the directory of a factory that is no workspace: I may adopt it, and nothing of it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovered {
    pub worktree: FoundWorktree,
    pub factory: FactoryName,
    /// The address it would get with no name set. None when its directories give no names.
    /// It may be taken, and is then refused.
    pub proposed: Option<WorkspaceAddress>,
}

/// The folders that the directories above `directory` are, which is a path below the directory of a factory.
///
/// # Errors
///
/// The first directory that gives no name of a folder.
pub(crate) fn folders_of(directory: &Path) -> Result<Vec<FolderName>, String> {
    directory.parent().map_or(Ok(Vec::new()), folder_names)
}

/// The folders that `directories` are, a path below the directory of a factory.
///
/// # Errors
///
/// The first directory that gives no name of a folder.
pub(crate) fn folder_names(directories: &Path) -> Result<Vec<FolderName>, String> {
    directories
        .components()
        .map(|part| {
            let text = part.as_os_str().to_string_lossy();
            FolderName::new(&in_grammar(&text, |c| c == '.')).map_err(|_| text.into_owned())
        })
        .collect()
}

/// The name that komrade proposes for a workspace in the directory called `directory`: `api_v2` gives `api-v2`.
/// None when it does not start with a letter.
pub(crate) fn proposed_name(directory: &str) -> Option<WorkspaceName> {
    WorkspaceName::new(&in_grammar(directory, |_| false)).ok()
}

/// `text` in lowercase, with one `-` for what stands between its letters and digits, but for what `keeps`, and no
/// longer than a name may be.
fn in_grammar(text: &str, keeps: impl Fn(char) -> bool) -> String {
    let mut name = String::new();
    for c in text.chars().map(|c| c.to_ascii_lowercase()) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || keeps(c) {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.truncate(WorkspaceName::LONGEST);
    name.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_proposed_from_a_directory_in_the_grammar_of_names() {
        for (directory, name) in [
            ("fix-inbox", "fix-inbox"),
            ("api_v2", "api-v2"),
            ("Feat: Login!", "feat-login"),
            ("v0.13", "v0-13"),
        ] {
            assert_eq!(
                proposed_name(directory).expect("a name"),
                name,
                "{directory}"
            );
        }
        for directory in ["104-control", "___", "", "日本"] {
            assert_eq!(proposed_name(directory), None, "{directory}");
        }
        let long = proposed_name(&"a".repeat(80)).expect("a name");
        assert_eq!(long.as_str().len(), WorkspaceName::LONGEST);
    }

    #[test]
    fn the_directories_above_a_worktree_are_its_folders() {
        let folders = |path: &str| {
            folders_of(Path::new(path))
                .map(|folders| folders.iter().map(ToString::to_string).collect::<Vec<_>>())
        };

        assert_eq!(folders(""), Ok(vec![]));
        assert_eq!(folders("main"), Ok(vec![]));
        assert_eq!(
            folders("My_Releases/0.19/main"),
            Ok(vec!["my-releases".into(), "0.19".into()])
        );
        assert_eq!(folders("日本/main"), Err("日本".into()));
    }
}
