//! The files of a worktree, as git tracks them.

use std::path::PathBuf;

/// How many files of one worktree are listed at most.
pub const FILES_LISTED: usize = 100_000;

/// How many bytes their paths take together at most.
pub const BYTES_LISTED: usize = 8 * 1024 * 1024;

/// The files of one worktree that git tracks, by path, up to [`FILES_LISTED`] and [`BYTES_LISTED`].
///
/// A symbolic link is one file, wherever it leads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackedFiles {
    /// Below the worktree: `api/src/lib.rs`. In the order of their bytes, each once.
    pub paths: Vec<String>,
    /// How many more there are: those past the limits, and those whose path is no text.
    pub left_out: u64,
}

impl TrackedFiles {
    /// The files at `paths`, which are in any order.
    pub fn at(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut tracked = Self::default();
        let mut texts = Vec::new();
        for path in paths {
            match path.into_os_string().into_string() {
                Ok(text) => texts.push(text),
                Err(_) => tracked.left_out += 1,
            }
        }
        texts.sort_unstable();
        texts.dedup();
        let mut bytes = 0;
        let fit = texts.iter().take(FILES_LISTED).take_while(|path| {
            bytes += path.len();
            bytes <= BYTES_LISTED
        });
        let fit = fit.count();
        tracked.left_out += (texts.len() - fit) as u64;
        texts.truncate(fit);
        tracked.paths = texts;
        tracked
    }
}

/// Why it is not known which files a worktree has.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the files of the worktree are not known: {reason}")]
pub struct TrackedFilesError {
    pub reason: String,
}

/// The index of one worktree, in which git keeps which files it tracks. It is watched until this is dropped.
pub trait WorktreeIndex: Send {
    /// The files that are in it now.
    fn files(&mut self) -> impl Future<Output = Result<TrackedFiles, TrackedFilesError>> + Send;

    /// Waits until git wrote it after the index was opened, or after this last returned. The files may be the same.
    fn changed(&mut self) -> impl Future<Output = ()> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_listed_once_by_path_and_no_more_than_fit() {
        let few = TrackedFiles::at(["b", "a/c", "b"].map(PathBuf::from));
        assert_eq!(few.paths, ["a/c", "b"]);
        assert_eq!(few.left_out, 0);

        let many = TrackedFiles::at((0..FILES_LISTED + 2).map(|it| it.to_string().into()));
        assert_eq!(many.paths.len(), FILES_LISTED);
        assert_eq!(many.left_out, 2);

        let long = "x".repeat(BYTES_LISTED / 2);
        let paths = ["a", "b", "c"].map(|name| format!("{name}/{long}").into());
        assert_eq!(TrackedFiles::at(paths).left_out, 2);
    }
}
