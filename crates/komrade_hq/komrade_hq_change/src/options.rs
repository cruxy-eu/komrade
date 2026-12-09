//! How I want the files of a change shown: the choices that the app keeps.

/// Whether the file tree is drawn beside the code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FileTree {
    #[default]
    Shown,
    /// The code takes its width.
    Hidden,
}

impl FileTree {
    /// The other one.
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

/// Which files the code shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffScope {
    /// The diff of the file I am at, alone: `N` and `P` go to another.
    #[default]
    OneFile,
    /// The diff of every file, one after the other in one scroll, each under its own head, as a forge shows a
    /// pull request: `N` and `P` scroll to another.
    AllFiles,
}

impl DiffScope {
    /// The other one.
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::OneFile => Self::AllFiles,
            Self::AllFiles => Self::OneFile,
        }
    }
}

/// How I want the files of every change shown. The app keeps it in `hq.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeOptions {
    pub file_tree: FileTree,
    pub scope: DiffScope,
}
