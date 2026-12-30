//! How I want the files of a change shown: the choices that the app keeps.

use komrade_hq_shell::Zoom;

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
    /// The diff of the file I am at, alone: a click in the file tree goes to another.
    #[default]
    OneFile,
    /// The diff of every file, one after the other in one scroll, each under its own head, as a forge shows a
    /// pull request: a click in the file tree scrolls to another.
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

/// Where the overview of a change opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OverviewLayout {
    /// It slides over the code, whose left side stays in sight.
    #[default]
    OverTheCode,
    /// It takes the place of the code, with its checks and its stack beside the text.
    InPlaceOfTheCode,
}

impl OverviewLayout {
    /// The other one.
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::OverTheCode => Self::InPlaceOfTheCode,
            Self::InPlaceOfTheCode => Self::OverTheCode,
        }
    }
}

/// How I want the files of every change shown. The app keeps it in `hq.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeOptions {
    pub file_tree: FileTree,
    pub scope: DiffScope,
    pub overview: OverviewLayout,
    pub zoom: Zoom,
}
