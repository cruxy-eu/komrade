//! What I left in front in each workspace: the tab that each of its panes showed, and the one that I was at. The app keeps
//! it in the data directory, for its own window alone. How the tabs are laid out is the daemon's.
//!
//! ```toml
//! [[workspaces]]
//! workspace = "platform/0.19/fix-retry"
//! at = "session:a1b2c3d4"
//! shown = ["session:a1b2c3d4", "changes"]
//! ```

use komrade_hq_shell::{InFront, Tab, Timestamp};
use komrade_kernel::{SessionId, WorkspaceAddress};
use serde::{Deserialize, Serialize};

/// How many workspaces are kept: those that I was in last. One that is gone goes when that many others came after it.
const KEPT: usize = 100;

/// How long what is in front stays so before it is kept. What I only pass is not.
pub const KEPT_AFTER: chrono::TimeDelta = chrono::TimeDelta::seconds(2);

/// What I left in front in each workspace, the one I was in last first, and each once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftInFront {
    #[serde(default)]
    workspaces: Vec<Left>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Left {
    workspace: WorkspaceAddress,
    at: String,
    shown: Vec<String>,
}

/// Why what I left in front was not read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LeftInFrontError {
    #[error("what was in front in each workspace cannot be read: {reason}")]
    Unreadable { reason: String },
    #[error("what was in front in each workspace cannot be written: {reason}")]
    Unwritable { reason: String },
}

const CHANGES: &str = "changes";
const SESSION: &str = "session:";

fn written(tab: &Tab) -> String {
    match tab {
        Tab::Changes => CHANGES.to_owned(),
        Tab::Session(id) => format!("{SESSION}{id}"),
    }
}

/// The tab that `text` names, unless another version of the app wrote it.
fn read(text: &str) -> Option<Tab> {
    match text.strip_prefix(SESSION) {
        Some(id) => Some(Tab::Session(SessionId::from(id))),
        None => (text == CHANGES).then_some(Tab::Changes),
    }
}

impl LeftInFront {
    /// What `text`, the content of the file, holds.
    ///
    /// # Errors
    ///
    /// [`LeftInFrontError::Unreadable`] when the text is not what [`write`](Self::write) writes.
    pub fn read(text: &str) -> Result<Self, LeftInFrontError> {
        toml::from_str(text).map_err(|e| LeftInFrontError::Unreadable {
            reason: e.to_string(),
        })
    }

    /// The text of the file.
    ///
    /// # Errors
    ///
    /// [`LeftInFrontError::Unwritable`] when it cannot be written as TOML.
    pub fn write(&self) -> Result<String, LeftInFrontError> {
        toml::to_string(self).map_err(|e| LeftInFrontError::Unwritable {
            reason: e.to_string(),
        })
    }

    /// What was in front in each workspace.
    pub(crate) fn all(&self) -> Vec<InFront> {
        let workspaces = self.workspaces.iter();
        let in_front = workspaces.filter_map(|left| {
            Some(InFront {
                workspace: left.workspace.clone(),
                at: read(&left.at)?,
                shown: left.shown.iter().filter_map(|tab| read(tab)).collect(),
            })
        });
        in_front.collect()
    }

    /// The same with `newer` in front of it, in the place of what this has of those workspaces. Another window may have
    /// kept something since this one read it.
    #[must_use]
    pub fn with(self, newer: Self) -> Self {
        let mut workspaces = newer.workspaces;
        for left in self.workspaces {
            if workspaces.iter().all(|it| it.workspace != left.workspace) {
                workspaces.push(left);
            }
        }
        workspaces.truncate(KEPT);
        Self { workspaces }
    }
}

/// What I left in front, kept current with what the window shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Fronts {
    /// What this window kept last, or found first.
    last: Option<Left>,
    /// What is in front now and is not kept yet, and when it is.
    now: Option<(Left, Timestamp)>,
}

impl Fronts {
    pub(crate) fn after(left: LeftInFront) -> Self {
        Self {
            last: left.workspaces.into_iter().next(),
            now: None,
        }
    }

    /// The window has `in_front` in front at `now`, or nothing that I went to.
    pub(crate) fn shows(&mut self, in_front: Option<InFront>, now: Timestamp) {
        let shown = in_front.map(|it| Left {
            workspace: it.workspace,
            at: written(&it.at),
            shown: it.shown.iter().map(written).collect(),
        });
        let is_kept = shown.as_ref() == self.last.as_ref();
        let waiting = self.now.take();
        self.now = shown.filter(|_| !is_kept).map(|shown| match waiting {
            Some((waits, at)) if waits == shown => (shown, at),
            _ => (shown, now + KEPT_AFTER),
        });
    }

    pub(crate) fn wakes_at(&self) -> Option<Timestamp> {
        self.now.as_ref().map(|(_, at)| *at)
    }

    /// What to keep at `now` [with](LeftInFront::with) what is kept, when that is something else than before.
    pub(crate) fn time_passed(&mut self, now: Timestamp) -> Option<LeftInFront> {
        self.wakes_at().filter(|at| *at <= now)?;
        self.closes()
    }

    /// The same when the window closes.
    pub(crate) fn closes(&mut self) -> Option<LeftInFront> {
        let (shown, _) = self.now.take()?;
        self.last = Some(shown.clone());
        Some(LeftInFront {
            workspaces: vec![shown],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn morning() -> Timestamp {
        "2026-01-01T09:00:00Z".parse().unwrap()
    }

    fn session(id: &str) -> Tab {
        Tab::Session(SessionId::from(id))
    }

    fn in_front(workspace: &str, at: Tab) -> InFront {
        InFront {
            workspace: format!("platform/{workspace}").parse().unwrap(),
            shown: vec![at.clone(), Tab::Changes],
            at,
        }
    }

    #[test]
    fn it_is_written_as_toml_and_read_back_without_the_tabs_of_another_version() {
        let mut fronts = Fronts::default();
        fronts.shows(Some(in_front("main", session("a1"))), morning());
        let left = fronts.closes().unwrap();
        let text = left.write().unwrap();
        assert_eq!(
            text,
            "[[workspaces]]\nworkspace = \"platform/main\"\nat = \"session:a1\"\n\
             shown = [\"session:a1\", \"changes\"]\n"
        );
        let read = LeftInFront::read(&text).unwrap();
        assert_eq!(read.all(), [in_front("main", session("a1"))]);

        let newer = LeftInFront::read(&text.replace("changes", "notes")).unwrap();
        assert_eq!(newer.all()[0].shown, [session("a1")]);
        assert!(matches!(
            LeftInFront::read("workspaces = 3"),
            Err(LeftInFrontError::Unreadable { .. })
        ));
    }

    #[test]
    fn what_is_in_front_is_kept_once_it_rests() {
        let mut fronts = Fronts::default();
        let later = morning() + chrono::TimeDelta::seconds(1);
        fronts.shows(Some(in_front("main", session("a1"))), morning());
        fronts.shows(Some(in_front("main", session("b2"))), later);
        fronts.shows(
            Some(in_front("main", session("b2"))),
            later + KEPT_AFTER / 2,
        );
        assert_eq!(fronts.wakes_at(), Some(later + KEPT_AFTER));
        assert_eq!(fronts.time_passed(morning() + KEPT_AFTER), None);

        let left = fronts.time_passed(later + KEPT_AFTER).unwrap();
        assert_eq!(left.all(), [in_front("main", session("b2"))]);
        fronts.shows(Some(in_front("main", session("b2"))), later + KEPT_AFTER);
        assert_eq!((fronts.wakes_at(), fronts.closes()), (None, None));

        // Another workspace that I only pass is not kept, unless the window closes on it.
        fronts.shows(Some(in_front("fix", Tab::Changes)), later);
        fronts.shows(None, later);
        assert_eq!(fronts.closes(), None);
    }

    #[test]
    fn two_windows_keep_what_each_left_in_front() {
        let (mut one, mut other) = (Fronts::default(), Fronts::default());
        one.shows(Some(in_front("main", session("a1"))), morning());
        other.shows(Some(in_front("fix", session("b2"))), morning());
        let kept = LeftInFront::default().with(one.closes().unwrap());
        let kept = kept.with(other.closes().unwrap());
        one.shows(Some(in_front("main", Tab::Changes)), morning());
        let kept = kept.with(one.closes().unwrap());
        let (main, fix) = (
            in_front("main", Tab::Changes),
            in_front("fix", session("b2")),
        );
        assert_eq!(kept.all(), [main, fix]);
    }

    #[test]
    fn the_workspaces_that_i_was_in_longest_ago_go() {
        let mut fronts = Fronts::default();
        let mut left = LeftInFront::default();
        for number in 0..=KEPT {
            let workspace = format!("w{number}");
            fronts.shows(Some(in_front(&workspace, Tab::Changes)), morning());
            left = left.with(fronts.closes().unwrap());
        }
        let left = left.all();
        assert_eq!(left.len(), KEPT);
        assert_eq!(left[0], in_front(&format!("w{KEPT}"), Tab::Changes));
        assert!(!left.contains(&in_front("w0", Tab::Changes)));
    }
}
