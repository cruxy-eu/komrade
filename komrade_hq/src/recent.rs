//! The workspaces that I opened last, as the app keeps them in the data directory, and when the one that the window shows
//! counts as opened.
//!
//! ```toml
//! workspaces = ["worktree:/work/platform/0.19/fix-retry", "worktree:/work/platform/main"]
//! ```

use komrade_hq_shell::{RowId, Timestamp};
use serde::{Deserialize, Serialize};

/// How many workspaces are kept. The palette offers fewer, and one that is gone is passed over.
const KEPT: usize = 10;

/// How long the window shows a workspace before it counts as opened. One that I only pass on my way through the list
/// does not.
pub const OPENED_AFTER: chrono::TimeDelta = chrono::TimeDelta::seconds(2);

/// The workspaces that I opened last, the last one first, each by its row and each once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentlyOpened {
    workspaces: Vec<String>,
}

/// Why the workspaces that I opened last were not read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecentlyOpenedError {
    #[error("the workspaces opened last cannot be read: {reason}")]
    Unreadable { reason: String },
    #[error("the workspaces opened last cannot be written: {reason}")]
    Unwritable { reason: String },
}

impl RecentlyOpened {
    /// What `text`, the content of the file, holds. A workspace that is in it twice counts where it comes first.
    ///
    /// # Errors
    ///
    /// [`RecentlyOpenedError::Unreadable`] when the text is not what [`write`](Self::write) writes.
    pub fn read(text: &str) -> Result<Self, RecentlyOpenedError> {
        let kept: Self = toml::from_str(text).map_err(|e| RecentlyOpenedError::Unreadable {
            reason: e.to_string(),
        })?;
        let mut read = Self::default();
        for workspace in kept.workspaces.iter().rev() {
            read.put_first(workspace);
        }
        Ok(read)
    }

    /// The text of the file.
    ///
    /// # Errors
    ///
    /// [`RecentlyOpenedError::Unwritable`] when it cannot be written as TOML.
    pub fn write(&self) -> Result<String, RecentlyOpenedError> {
        toml::to_string(self).map_err(|e| RecentlyOpenedError::Unwritable {
            reason: e.to_string(),
        })
    }

    /// The rows of the workspaces, the one I opened last first.
    pub fn rows(&self) -> impl Iterator<Item = &str> {
        self.workspaces.iter().map(String::as_str)
    }

    fn put_first(&mut self, workspace: &str) {
        self.workspaces.retain(|it| it != workspace);
        self.workspaces.insert(0, workspace.to_owned());
        self.workspaces.truncate(KEPT);
    }
}

/// The workspace that the window shows, until it counts as opened.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    row: RowId,
    /// When it counts, or none when it did already.
    counts_at: Option<Timestamp>,
}

/// The workspaces that I opened last, kept current with what the window shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Opening {
    recently: RecentlyOpened,
    shown: Option<Shown>,
}

impl Opening {
    pub(crate) fn after(recently: RecentlyOpened) -> Self {
        Self {
            recently,
            shown: None,
        }
    }

    pub(crate) fn recently(&self) -> &RecentlyOpened {
        &self.recently
    }

    /// The window shows the workspace of `row` at `now`, or none.
    pub(crate) fn shows(&mut self, row: Option<&RowId>, now: Timestamp) {
        if self.shown.as_ref().map(|shown| &shown.row) != row {
            self.shown = row.map(|row| Shown {
                row: row.clone(),
                counts_at: Some(now + OPENED_AFTER),
            });
        }
    }

    /// When the workspace that the window shows counts as opened, when it does not yet.
    pub(crate) fn wakes_at(&self) -> Option<Timestamp> {
        self.shown.as_ref()?.counts_at
    }

    /// Counts the workspace that the window shows when it was shown for long enough at `now`. Returns what to keep, when
    /// that is something else than before.
    pub(crate) fn time_passed(&mut self, now: Timestamp) -> Option<RecentlyOpened> {
        self.wakes_at().filter(|at| *at <= now)?;
        self.count()
    }

    /// Counts the workspace that the window shows, which I chose by its name.
    pub(crate) fn chosen(&mut self) -> Option<RecentlyOpened> {
        self.count()
    }

    fn count(&mut self) -> Option<RecentlyOpened> {
        let shown = self.shown.as_mut()?;
        shown.counts_at = None;
        if self.recently.rows().next() == Some(shown.row.as_str()) {
            return None;
        }
        self.recently.put_first(shown.row.as_str());
        Some(self.recently.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn morning() -> Timestamp {
        "2026-01-01T09:00:00Z".parse().unwrap()
    }

    fn opened(rows: &[&str]) -> RecentlyOpened {
        let mut recently = RecentlyOpened::default();
        for row in rows {
            recently.put_first(row);
        }
        recently
    }

    #[test]
    fn a_workspace_is_in_it_once_and_the_last_one_comes_first() {
        let recently = opened(&["main", "fix", "main"]);
        assert_eq!(recently.rows().collect::<Vec<_>>(), ["main", "fix"]);

        let many: Vec<String> = (0..=KEPT).map(|at| at.to_string()).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let recently = opened(&many);
        assert_eq!(recently.rows().count(), KEPT);
        assert_eq!(recently.rows().next(), many.last().copied());
    }

    #[test]
    fn it_is_written_as_toml_and_read_back() {
        let recently = opened(&["main", "fix"]);
        let text = recently.write().unwrap();
        assert_eq!(text, "workspaces = [\"fix\", \"main\"]\n");
        assert_eq!(RecentlyOpened::read(&text).unwrap(), recently);

        let twice = RecentlyOpened::read("workspaces = [\"fix\", \"main\", \"fix\"]").unwrap();
        assert_eq!(twice, recently);
        assert!(matches!(
            RecentlyOpened::read("workspaces = 3"),
            Err(RecentlyOpenedError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_workspace_counts_once_it_was_shown_for_a_while() {
        let (main, fix) = (RowId::new("main"), RowId::new("fix"));
        let mut opening = Opening::default();
        let passing = morning() + chrono::TimeDelta::seconds(1);
        opening.shows(Some(&main), morning());
        opening.shows(Some(&fix), passing);
        assert_eq!(opening.time_passed(morning() + OPENED_AFTER), None);

        opening.shows(Some(&fix), morning() + OPENED_AFTER);
        let at = opening.wakes_at().expect("it will count");
        assert_eq!(at, passing + OPENED_AFTER);
        assert_eq!(opening.time_passed(at), Some(opened(&["fix"])));
        assert_eq!(opening.wakes_at(), None);
        assert_eq!(opening.time_passed(at), None, "it counts once");
    }

    #[test]
    fn a_workspace_that_i_choose_counts_at_once() {
        let mut opening = Opening::after(opened(&["fix", "main"]));
        opening.shows(Some(&RowId::new("fix")), morning());
        assert_eq!(opening.chosen(), Some(opened(&["main", "fix"])));
        assert_eq!(opening.chosen(), None);
    }
}
