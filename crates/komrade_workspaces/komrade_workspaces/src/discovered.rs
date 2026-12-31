//! The worktrees that a machine found, and the address that komrade proposes for one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{
    BranchName, FolderName, ProjectName, RemoteUrl, Repository, WorkspaceAddress, WorkspaceName,
};

/// A worktree on this machine: one checkout of one repository, as git says it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundWorktree {
    pub path: PathBuf,
    /// The `origin` of its clone, when that is the URL of a repository.
    pub origin: Option<RemoteUrl>,
    /// What it has checked out, or the branch that is rebased in it. None when HEAD is detached for anything else.
    pub branch: Option<BranchName>,
    pub kind: WorktreeKind,
}

impl FoundWorktree {
    /// The repository that the `origin` of its clone names, when it names one.
    pub fn repository(&self) -> Option<&Repository> {
        self.origin.as_ref().map(RemoteUrl::repository)
    }
}

/// A worktree below the directory of no project. It is listed, removed and cleaned as one in a project, and is never a
/// workspace.
///
/// It leaves with `[projects]` of the user's config, which is where such worktrees are looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideWorktree {
    pub worktree: FoundWorktree,
    /// The project of `[projects]` it is in, when it is in one.
    pub configured_project: Option<InConfiguredProject>,
}

impl OutsideWorktree {
    /// The directory that holds it: that of its configured project, or else the one it is in.
    pub(crate) fn within(&self) -> PathBuf {
        let of_the_project = self
            .configured_project
            .as_ref()
            .map(|it| it.directory.as_path());
        of_the_project
            .or(self.worktree.path.parent())
            .unwrap_or(&self.worktree.path)
            .to_path_buf()
    }
}

/// The directory of a configured project, one of `[projects]`, that a worktree is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InConfiguredProject {
    /// What the directory is called: `gmq`, or `cruxy/komrade` where a `*` matched `komrade`.
    pub name: String,
    /// What it is called under each alias of the configured project.
    pub aliases: Vec<String>,
    pub directory: PathBuf,
}

/// What a search of this machine found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundCheckouts {
    pub worktrees: Vec<FoundWorktree>,
    pub bare_clones: Vec<FoundBareClone>,
    /// Each directory that could not be read, or not whole, with why: what else is in it is not known.
    pub unreadable: BTreeMap<PathBuf, String>,
    /// The directories of projects that hold nothing at all, as one does where no disk is mounted.
    pub empty: BTreeSet<PathBuf>,
    /// Each checkout that git cannot read, with why. A search has it in none of the others, and what an earlier one knew
    /// of a clone there [stays](Self::renew).
    pub broken: BTreeMap<PathBuf, String>,
}

impl FoundCheckouts {
    /// Keeps what is at a path that `is_kept`.
    pub(crate) fn retain(&mut self, is_kept: impl Fn(&Path) -> bool) {
        self.worktrees.retain(|it| is_kept(&it.path));
        self.bare_clones.retain(|it| is_kept(&it.path));
        self.unreadable.retain(|path, _| is_kept(path));
        self.empty.retain(|path| is_kept(path));
        self.broken.retain(|path, _| is_kept(path));
    }

    /// Where a clone is, bare or not.
    fn clones(&self) -> impl Iterator<Item = &Path> {
        let whole = self.worktrees.iter();
        let whole = whole.filter(|it| it.kind == WorktreeKind::Clone);
        let bare = self.bare_clones.iter().map(|it| it.path.as_path());
        whole.map(|it| it.path.as_path()).chain(bare)
    }

    /// Whether something was found at `path`.
    fn has(&self, path: &Path) -> bool {
        self.worktrees.iter().any(|it| it.path == path)
            || self.bare_clones.iter().any(|it| it.path == path)
            || self.broken.contains_key(path)
    }

    /// Takes what a search of `directory` found in place of what was known there, but for what that could not read,
    /// what was in a project that is empty now, and a clone that git cannot read now: these stay as they were known. A
    /// worktree that git cannot read goes: its clone may have been deleted.
    pub(crate) fn renew(&mut self, directory: &Path, found: Self) {
        let broken_clones: BTreeSet<PathBuf> = self
            .clones()
            .filter(|path| found.broken.contains_key(*path))
            .map(Path::to_path_buf)
            .collect();
        self.unreadable
            .retain(|path, _| !path.starts_with(directory));
        self.empty.retain(|path| !path.starts_with(directory));
        self.retain(|path| {
            let is_out_of_sight = found.unreadable_at(path).is_some()
                || path.ancestors().any(|part| found.empty.contains(part));
            !path.starts_with(directory)
                || (is_out_of_sight && !found.has(path))
                || broken_clones.contains(path)
        });
        self.worktrees.extend(found.worktrees);
        self.bare_clones.extend(found.bare_clones);
        self.unreadable.extend(found.unreadable);
        self.empty.extend(found.empty);
        self.broken.extend(found.broken);
    }

    /// The directory at `path`, or around it, that could not be read, and why.
    pub(crate) fn unreadable_at(&self, path: &Path) -> Option<(&Path, &str)> {
        path.ancestors()
            .find_map(|part| self.unreadable.get_key_value(part))
            .map(|(directory, reason)| (directory.as_path(), reason.as_str()))
    }
}

/// A clone with no checkout of its own: a bare one, or the directory around one that is hidden in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBareClone {
    pub path: PathBuf,
    /// None when no `origin` names a repository.
    pub origin: Option<RemoteUrl>,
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
    /// A linked worktree whose removal began and was cut off: some of its files may be gone. It can be removed.
    HalfRemoved,
}

/// A worktree below the directory of a project that is no workspace: I may adopt it, and nothing of it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovered {
    pub worktree: FoundWorktree,
    pub project: ProjectName,
    /// The address it would get with no name set. None when its directories give no names.
    /// It may be taken, and is then refused.
    pub proposed: Option<WorkspaceAddress>,
}

/// The folders that the directories above `directory` are, which is a path below the directory of a project.
///
/// # Errors
///
/// The first directory that gives no name of a folder.
pub(crate) fn folders_of(directory: &Path) -> Result<Vec<FolderName>, String> {
    directory.parent().map_or(Ok(Vec::new()), folder_names)
}

/// The folders that `directories` are, a path below the directory of a project.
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
/// None when it has no letter and no digit of those.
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
            ("104-control", "104-control"),
        ] {
            assert_eq!(
                proposed_name(directory).expect("a name"),
                name,
                "{directory}"
            );
        }
        for directory in ["___", "", "日本"] {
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
