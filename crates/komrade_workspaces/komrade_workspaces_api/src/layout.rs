//! How the tabs of each workspace are laid out in panes, as a subject, and the operations that change it.
//!
//! Every client shows the same layout. Which tab or pane I am in, and how wide its own window is, is each client's own,
//! and is never said here.

use std::collections::BTreeSet;

use komrade_control_api::{Operation, Revision, RunId, Subject};
use komrade_kernel::{ProjectName, SessionId, WorkspaceAddress};
use serde::{Deserialize, Serialize};

use crate::Workspaces;

/// The layouts of the panes of every workspace, as one subject of the control plane:
/// `/api/workspaces/subjects/layouts/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceLayouts;

impl Subject for WorkspaceLayouts {
    type Feature = Workspaces;
    const KIND: &'static str = "layouts";
    type Name = EveryWorkspace;
    type State = LayoutList;
    type Change = LayoutChange;
}

/// What names the layouts: nothing, because they are followed together. As a query, it is an empty one.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct EveryWorkspace {}

/// The layout of each workspace that somebody laid out, by address. A workspace that is missing has the one of
/// [`WorkspaceLayout::new`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutList {
    pub layouts: Vec<WorkspaceLayout>,
    /// Why what was kept could not be read, when it could not: no layout is known then, which is not to say that nobody
    /// laid out any. The daemon reads them again with the next change that somebody asks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
}

/// What became of the layout of one workspace.
///
/// `{ "change": "layout-changed", "layout": { … } }` or
/// `{ "change": "layout-removed", "workspace": "kp/0.19/authz" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum LayoutChange {
    /// It is this one now, whole.
    LayoutChanged { layout: WorkspaceLayout },
    /// Its workspace was removed.
    LayoutRemoved { workspace: WorkspaceAddress },
    /// What was kept [could not be read](LayoutList::not_read), and now it was: every layout, in place of what was known.
    LayoutsRead { layouts: Vec<WorkspaceLayout> },
}

/// What an operation on a layout answers: the layout as it is then, and where that is in the stream of
/// [`WorkspaceLayouts`].
///
/// `{ "run": "9f86d081884c7d65", "revision": 7, "layout": { … } }`
///
/// A client that holds this revision of this run, or a later one, has seen the change. One that changed nothing answers
/// the revision that the layouts are at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOut {
    pub run: RunId,
    pub revision: Revision,
    pub layout: WorkspaceLayout,
}

/// The tabs of one workspace, in the panes they are in.
///
/// `{ "workspace": "kp/0.19/authz", "root": { "pane": { "id": 1, "tabs": [] } }, "closed": ["e5f6a7b8"] }`
///
/// It may name a session that the client does not have, or not yet: show no tab for it, and no pane that has nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceLayout {
    pub workspace: WorkspaceAddress,
    pub root: PaneTree,
    /// The sessions whose tabs I closed. They run on.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub closed: BTreeSet<SessionId>,
}

/// A pane, or two parts next to each other that are each one of these.
///
/// `{ "split": { "id": 3, "direction": "across", "share": 500000, "first": …, "second": { "pane": … } } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PaneTree {
    Pane(Pane),
    Split(Box<Split>),
}

/// `{ "id": 1, "tabs": [{ "tab": "session", "id": "a1b2c3d4" }, { "tab": "changes" }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pane {
    pub id: PaneId,
    /// From left to right. Only a pane that is alone may have none.
    pub tabs: Vec<PaneTab>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    pub id: SplitId,
    pub direction: Direction,
    /// What `first` takes of it, in millionths.
    pub share: u32,
    /// The left one, or the upper one.
    pub first: PaneTree,
    pub second: PaneTree,
}

/// Names a pane in the layout of one workspace. No other pane or split of it ever gets the same number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PaneId(pub u64);

/// Names a split in the layout of one workspace. No other pane or split of it ever gets the same number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SplitId(pub u64);

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tab", rename_all = "kebab-case")]
pub enum PaneTab {
    Session {
        id: SessionId,
    },
    /// What the workspace changes.
    Changes,
    /// A kind of tab that a later komrade has. Show nothing for it: it keeps its place.
    #[serde(other)]
    Unknown,
}

/// How the two parts of a split are next to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    /// Side by side.
    Across,
    /// One above the other.
    Down,
}

/// On which side of something a new pane goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// Where a tab goes: `{ "in": { "pane": 1, "before": { "tab": "changes" } } }`,
/// `{ "beside": { "pane": 1, "way": "right" } }` or `{ "beside-all": { "way": "down" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TabPlace {
    /// Into a pane, in front of `before`, or last when there is none or it is not in that pane any more.
    In {
        pane: PaneId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<PaneTab>,
    },
    /// Into a new pane, which takes half of `pane`. When it is the only tab of that pane, nothing changes.
    Beside { pane: PaneId, way: Way },
    /// Into a new pane, which takes half of the workspace.
    BesideAll { way: Way },
}

/// `place-tab`: open a tab, open one again that was closed, or move one. Answered with the [`LaidOut`] of then.
///
/// `{ "operation": "place-tab", "workspace": "kp/0.19/authz", "sessions": ["a1b2c3d4"], "tab": { "tab": "changes" }, "at": { "in": { "pane": 1 } } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceTab {
    pub workspace: WorkspaceAddress,
    /// The sessions of the workspace that the client knows of, in the order in which it lists them: those that nobody
    /// placed yet get the place that it [shows them in](WorkspaceLayout::settle). One that is not among them stays as it
    /// is, so a client that is behind takes nothing away.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<SessionId>,
    pub tab: PaneTab,
    pub at: TabPlace,
}

impl Operation for PlaceTab {
    type Feature = Workspaces;
    const NAME: &'static str = "place-tab";
    type Answer = LaidOut;
    type Error = ChangeLayoutError;
}

/// `close-tab`: close a tab. A session runs on without its tab, until somebody places it again. Answered with the
/// [`WorkspaceLayout`] as it is then. A tab that is closed already is no error.
///
/// `{ "operation": "close-tab", "workspace": "kp/0.19/authz", "sessions": ["a1b2c3d4"], "tab": { "tab": "session", "id": "a1b2c3d4" } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseTab {
    pub workspace: WorkspaceAddress,
    /// As [`PlaceTab::sessions`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<SessionId>,
    pub tab: PaneTab,
}

impl Operation for CloseTab {
    type Feature = Workspaces;
    const NAME: &'static str = "close-tab";
    type Answer = LaidOut;
    type Error = ChangeLayoutError;
}

/// `share-split`: give the first part of a split another share of it. Answered with the [`LaidOut`] of then. It is
/// for when I let go of the line: until then, draw it and say nothing.
///
/// `{ "operation": "share-split", "workspace": "kp/0.19/authz", "split": 3, "share": 300000 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareSplit {
    pub workspace: WorkspaceAddress,
    pub split: SplitId,
    /// In millionths: 1 to 999,999.
    pub share: u32,
}

impl Operation for ShareSplit {
    type Feature = Workspaces;
    const NAME: &'static str = "share-split";
    type Answer = LaidOut;
    type Error = ChangeLayoutError;
}

/// Why the layout of a workspace is as it was.
///
/// With `serde`: `{ "error": "unknown-split", "split": 3 }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ChangeLayoutError {
    #[error("there is no workspace `{workspace}`")]
    UnknownWorkspace { workspace: WorkspaceAddress },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    /// Somebody closed or moved the last tab of it meanwhile.
    #[error("there is no pane {pane} any more", pane = pane.0)]
    UnknownPane { pane: PaneId },
    #[error("there is no split {split} any more", split = split.0)]
    UnknownSplit { split: SplitId },
    #[error("the session `{session}` ended")]
    SessionEnded { session: SessionId },
    /// The client is of a later komrade than the daemon.
    #[error("the daemon does not know this kind of tab")]
    UnknownTab,
    #[error("a share is from 1 to 999999 millionths, and this one is {share}")]
    BadShare { share: u32 },
    #[error("a workspace has {most} panes at most")]
    TooManyPanes { most: usize },
    /// Those that are closed count too.
    #[error("a workspace has {most} tabs at most, with those that are closed")]
    TooManyTabs { most: usize },
    #[error("the ID of a session has {longest} bytes at most, and this one has {length}")]
    SessionIdTooLong { length: usize, longest: usize },
    /// What was kept of every layout is not known, also when it was just read again, and a change would overwrite it.
    #[error("the layouts that were kept could not be read: {reason}")]
    NotRead { reason: String },
}

impl WorkspaceLayout {
    /// The layout of a workspace that nobody laid out: one pane, which names no tab.
    pub fn new(workspace: WorkspaceAddress) -> Self {
        Self {
            workspace,
            root: PaneTree::Pane(Pane {
                id: PaneId(1),
                tabs: Vec::new(),
            }),
            closed: BTreeSet::new(),
        }
    }

    /// Gives each of `sessions`, those of the workspace that are there, its tab when this neither names it nor has it
    /// closed, as [`PaneTree::settle`] does. Every client shows them there, and the daemon keeps them there with the next
    /// change.
    pub fn settle(&mut self, sessions: &[SessionId]) {
        self.root.settle(&self.closed, sessions);
    }
}

impl PaneTree {
    /// Gives each of `sessions`, those that are there, its tab when no pane names it and it is not among `closed`.
    ///
    /// They go behind the tabs of the first pane, from the top left, that has a session that is there, or else of the
    /// first pane.
    pub fn settle(&mut self, closed: &BTreeSet<SessionId>, sessions: &[SessionId]) {
        let panes = self.panes();
        let has_one = |pane: &&&Pane| {
            pane.tabs.iter().any(|tab| match tab {
                PaneTab::Session { id } => sessions.contains(id),
                PaneTab::Changes | PaneTab::Unknown => false,
            })
        };
        let home = panes.iter().find(has_one).or(panes.first());
        let Some(home) = home.map(|pane| pane.id) else {
            return;
        };
        let mut known = closed.clone();
        for tab in panes.iter().flat_map(|pane| &pane.tabs) {
            if let PaneTab::Session { id } = tab {
                known.insert(id.clone());
            }
        }
        let Some(home) = self.pane_mut(home) else {
            return;
        };
        for id in sessions {
            if known.insert(id.clone()) {
                home.tabs.push(PaneTab::Session { id: id.clone() });
            }
        }
    }

    /// Every pane, from the top left: the first part of each split before the second.
    pub fn panes(&self) -> Vec<&Pane> {
        match self {
            Self::Pane(pane) => vec![pane],
            Self::Split(split) => {
                let mut panes = split.first.panes();
                panes.extend(split.second.panes());
                panes
            }
        }
    }

    fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        match self {
            Self::Pane(pane) => (pane.id == id).then_some(pane),
            Self::Split(split) => {
                let Split { first, second, .. } = &mut **split;
                first.pane_mut(id).or_else(|| second.pane_mut(id))
            }
        }
    }
}

impl LayoutList {
    /// The layout of `workspace`, when somebody laid it out.
    pub fn of(&self, workspace: &WorkspaceAddress) -> Option<&WorkspaceLayout> {
        let at = self.position(workspace).ok()?;
        self.layouts.get(at)
    }

    /// The layouts with `change` applied, kept by address.
    pub fn apply(&mut self, change: LayoutChange) {
        match change {
            LayoutChange::LayoutChanged { layout } => match self.position(&layout.workspace) {
                Ok(at) => self.layouts[at] = layout,
                Err(at) => self.layouts.insert(at, layout),
            },
            LayoutChange::LayoutsRead { layouts } => {
                *self = Self {
                    layouts,
                    not_read: None,
                };
            }
            LayoutChange::LayoutRemoved { workspace } => {
                if let Ok(at) = self.position(&workspace) {
                    self.layouts.remove(at);
                }
            }
        }
    }

    fn position(&self, workspace: &WorkspaceAddress) -> Result<usize, usize> {
        self.layouts
            .binary_search_by(|held| held.workspace.cmp(workspace))
    }
}
