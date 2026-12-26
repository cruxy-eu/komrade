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

/// How large the code is drawn, as a percentage of the size of the mockup: one of [`CodeZoom::STEPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CodeZoom(u16);

/// Why a percentage is no zoom of the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{percent}% is not one of the sizes of the code")]
pub struct CodeZoomError {
    pub percent: u16,
}

impl CodeZoom {
    /// The sizes that zooming in and out goes through, as a browser's do.
    pub const STEPS: [u16; 9] = [70, 80, 90, 100, 110, 125, 150, 175, 200];

    /// The size of the mockup.
    pub const ACTUAL: Self = Self(100);

    pub fn percent(self) -> u16 {
        self.0
    }

    /// How many times the size of the mockup this is.
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.
    }

    /// The next size up, or this one when it is the largest.
    pub(crate) fn larger(self) -> Self {
        let next = Self::STEPS.iter().find(|step| **step > self.0);
        Self(next.copied().unwrap_or(self.0))
    }

    /// The next size up, and after the largest the smallest.
    pub(crate) fn next_round(self) -> Self {
        match self.larger() {
            larger if larger == self => Self(Self::STEPS[0]),
            larger => larger,
        }
    }

    /// The next size down, or this one when it is the smallest.
    pub(crate) fn smaller(self) -> Self {
        let next = Self::STEPS.iter().rev().find(|step| **step < self.0);
        Self(next.copied().unwrap_or(self.0))
    }
}

impl Default for CodeZoom {
    fn default() -> Self {
        Self::ACTUAL
    }
}

impl TryFrom<u16> for CodeZoom {
    type Error = CodeZoomError;

    fn try_from(percent: u16) -> Result<Self, Self::Error> {
        if Self::STEPS.contains(&percent) {
            Ok(Self(percent))
        } else {
            Err(CodeZoomError { percent })
        }
    }
}

/// How I want the files of every change shown. The app keeps it in `hq.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeOptions {
    pub file_tree: FileTree,
    pub scope: DiffScope,
    pub zoom: CodeZoom,
}
