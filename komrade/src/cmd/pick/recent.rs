//! What was opened from the picker before, kept in a file so the picker can
//! list it first.

use komrade_picker::PickerRecent;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

/// Why what was opened is not remembered.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecentError {
    #[error("what was opened last could not be written: {reason}")]
    NotWritten { reason: String },
    #[error("what was opened last could not be encoded: {reason}")]
    NotEncoded { reason: String },
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RecentFile {
    #[serde(default)]
    opened: Vec<PickerRecent>,
}

/// What was opened last, most recent first, in the file at `path`.
#[derive(Debug, Clone)]
pub struct RecentlyOpened {
    path: PathBuf,
}

impl RecentlyOpened {
    /// How many are remembered: more than a picker lists, as those that are
    /// gone since are not listed.
    const KEPT: usize = 50;

    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// What was opened, most recent first. Empty when nothing was, or the
    /// file cannot be read.
    pub fn list(&self) -> Vec<PickerRecent> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| toml::from_str::<RecentFile>(&text).ok())
            .unwrap_or_default()
            .opened
    }

    /// Remember that `opened` was opened just now.
    pub fn record(&self, opened: PickerRecent) -> Result<(), RecentError> {
        let mut all = self.list();
        all.retain(|earlier| *earlier != opened);
        all.insert(0, opened);
        all.truncate(Self::KEPT);

        let text =
            toml::to_string(&RecentFile { opened: all }).map_err(|e| RecentError::NotEncoded {
                reason: e.to_string(),
            })?;
        let not_written = |e: std::io::Error| RecentError::NotWritten {
            reason: e.to_string(),
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(not_written)?;
        }
        std::fs::write(&self.path, text).map_err(not_written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worktree(path: &str) -> PickerRecent {
        PickerRecent::Worktree(PathBuf::from(path))
    }

    #[test]
    fn nothing_was_opened_before_the_file_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let recent = RecentlyOpened::new(tmp.path().join("data/recent.toml"));
        assert_eq!(recent.list(), Vec::new());
    }

    #[test]
    fn the_last_opened_comes_first_and_is_listed_once() {
        let tmp = tempfile::tempdir().unwrap();
        let recent = RecentlyOpened::new(tmp.path().join("data/recent.toml"));

        recent.record(worktree("/repos/alpha/main")).unwrap();
        recent
            .record(PickerRecent::Tmux("notes".to_string()))
            .unwrap();
        recent.record(worktree("/repos/alpha/main")).unwrap();

        assert_eq!(
            recent.list(),
            vec![
                worktree("/repos/alpha/main"),
                PickerRecent::Tmux("notes".to_string())
            ]
        );
    }

    #[test]
    fn only_the_last_fifty_are_remembered() {
        let tmp = tempfile::tempdir().unwrap();
        let recent = RecentlyOpened::new(tmp.path().join("recent.toml"));

        for index in 0..60 {
            recent.record(worktree(&format!("/repos/{index}"))).unwrap();
        }

        let all = recent.list();
        assert_eq!(all.len(), 50);
        assert_eq!(all[0], worktree("/repos/59"));
    }
}
