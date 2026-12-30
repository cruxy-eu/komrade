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

/// What a change opens on when I come to its row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OpensOn {
    /// Its files, those alone that are new since my last look.
    #[default]
    SinceMyLastLook,
    /// Its files, every one.
    AllFiles,
    /// What its pull request says. The files under it are those since my last look.
    Overview,
}

impl OpensOn {
    /// The next one, and the first one after the last.
    pub(crate) fn next(self) -> Self {
        match self {
            Self::SinceMyLastLook => Self::AllFiles,
            Self::AllFiles => Self::Overview,
            Self::Overview => Self::SinceMyLastLook,
        }
    }
}

/// How I want the files of every change shown. The app keeps it in `hq.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeOptions {
    pub opens_on: OpensOn,
    pub file_tree: FileTree,
    pub scope: DiffScope,
    pub overview: OverviewLayout,
    pub zoom: Zoom,
}
