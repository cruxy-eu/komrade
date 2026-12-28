//! The layouts of the panes of every workspace, as a state machine of their own: a drag of a tab never waits for a
//! request of the workspaces, such as one that clones a repository.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{SessionId, WorkspaceAddress};

use crate::panes::{PaneLayout, PanesError, Share, SplitId, Tab, TabPlace};

/// The layout of the panes of each workspace that somebody laid out. Any other has the one of
/// [`PaneLayout::new`].
///
/// Each change is one that says what I did, and is carried out on the layout as it is then: of two at once, both count,
/// and one that names a pane or a split that the other took is refused.
#[derive(Debug, Default)]
pub struct Layouts {
    layouts: BTreeMap<WorkspaceAddress, PaneLayout>,
    /// The workspaces whose layout is being saved, each with what it became meanwhile, which is saved next.
    saving: BTreeMap<WorkspaceAddress, Option<PaneLayout>>,
    /// The sessions that ended while this ran, for a client that did not hear of it yet.
    ended: BTreeSet<SessionId>,
    /// The sessions that had a record as the daemon started, once that was said.
    recorded: Option<BTreeSet<SessionId>>,
    /// Why nothing that was kept could be read.
    not_read: Option<String>,
}

/// What a client asks of the layout of one workspace.
///
/// `sessions` are those of the workspace that the client sees. They are given their tabs where it shows them, before the
/// change is made. One that it does not list stays as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangePanes {
    Place {
        sessions: Vec<SessionId>,
        tab: Tab,
        at: TabPlace,
    },
    Close {
        sessions: Vec<SessionId>,
        tab: Tab,
    },
    Share {
        split: SplitId,
        share: Share,
    },
}

/// Why a layout was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangePanesError {
    #[error("{error}")]
    Refused { error: PanesError },
    #[error("the session `{session}` ended")]
    SessionEnded { session: SessionId },
    /// A change would overwrite what is there.
    #[error("the layouts that were kept could not be read: {reason}")]
    NotRead { reason: String },
}

/// What is to be done about a layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutsOutput {
    /// Tell whoever follows the layouts that this is one now.
    Changed(PaneLayout),
    /// Tell them that what was kept was read after all: every layout there is, in place of none.
    Read(Vec<PaneLayout>),
    /// Tell them that the workspace has none any more.
    Removed(WorkspaceAddress),
    /// Keep it, and say so with [`Layouts::saved`]. No other of the same workspace is saved until then.
    Save(PaneLayout),
}

impl Layouts {
    /// The layouts that were kept.
    pub fn holding(layouts: impl IntoIterator<Item = PaneLayout>) -> Self {
        let layouts = layouts.into_iter();
        Self {
            layouts: layouts
                .map(|layout| (layout.workspace().clone(), layout))
                .collect(),
            ..Self::default()
        }
    }

    /// Layouts that were not read, because of `reason`: every workspace has the default one, and none is changed.
    pub fn not_read(reason: String) -> Self {
        Self {
            not_read: Some(reason),
            ..Self::default()
        }
    }

    /// Why nothing that was kept could be read, when it could not. Until it [is](Self::read_again), none is changed.
    pub fn why_not_read(&self) -> Option<&str> {
        self.not_read.as_deref()
    }

    /// What was kept could be read after all.
    pub fn read_again(&mut self, kept: Vec<PaneLayout>) -> Vec<LayoutsOutput> {
        self.not_read = None;
        let kept = kept.into_iter();
        self.layouts = kept
            .map(|layout| (layout.workspace().clone(), layout))
            .collect();
        let mut outputs = vec![LayoutsOutput::Read(self.all().cloned().collect())];
        outputs.extend(self.forget_unrecorded());
        for id in self.ended.clone() {
            outputs.extend(self.forget(&id));
        }
        outputs
    }

    /// `recorded` are all the sessions that had a record as the daemon started, also one whose record cannot be read. A
    /// layout names no other: that one ended, and nobody heard of it. It is said before any layout is changed.
    pub fn sessions_recorded(&mut self, recorded: BTreeSet<SessionId>) -> Vec<LayoutsOutput> {
        self.recorded = Some(recorded);
        self.forget_unrecorded()
    }

    /// Every layout that somebody made, by the address of its workspace.
    pub fn all(&self) -> impl Iterator<Item = &PaneLayout> {
        self.layouts.values()
    }

    /// Changes the layout of `workspace`, which is there, and returns it as it is then.
    ///
    /// # Errors
    ///
    /// [`ChangePanesError`], and the layout is as it was.
    pub fn change(
        &mut self,
        workspace: &WorkspaceAddress,
        change: ChangePanes,
    ) -> Result<(PaneLayout, Vec<LayoutsOutput>), ChangePanesError> {
        if let Some(reason) = &self.not_read {
            return Err(ChangePanesError::NotRead {
                reason: reason.clone(),
            });
        }
        let before = self.layouts.get(workspace).cloned();
        let before = before.unwrap_or_else(|| PaneLayout::new(workspace.clone()));
        let now = match change {
            ChangePanes::Place { sessions, tab, at } => {
                if let Tab::Session { id } = &tab
                    && self.ended.contains(id)
                {
                    return Err(ChangePanesError::SessionEnded {
                        session: id.clone(),
                    });
                }
                before.placed(&self.not_ended(sessions), &tab, &at)
            }
            ChangePanes::Close { sessions, tab } => match &tab {
                Tab::Session { id } if self.ended.contains(id) => Ok(before.clone()),
                _ => before.without(&self.not_ended(sessions), &tab),
            },
            ChangePanes::Share { split, share } => before.shared(split, share),
        };
        let now = now.map_err(|error| ChangePanesError::Refused { error })?;
        let outputs = match now == before {
            true => Vec::new(),
            false => self.became(now.clone()),
        };
        Ok((now, outputs))
    }

    /// The session `id` ended: no layout names it any more, and none will.
    pub fn session_ended(&mut self, id: SessionId) -> Vec<LayoutsOutput> {
        let outputs = self.forget(&id);
        self.ended.insert(id);
        outputs
    }

    /// The record of `workspace` was removed, and its layout with it.
    pub fn workspace_removed(&mut self, workspace: &WorkspaceAddress) -> Option<LayoutsOutput> {
        if let Some(next) = self.saving.get_mut(workspace) {
            *next = None;
        }
        self.layouts.remove(workspace)?;
        Some(LayoutsOutput::Removed(workspace.clone()))
    }

    /// The layout of `workspace` that was to be saved was, or it failed. What it became meanwhile is saved next.
    pub fn saved(&mut self, workspace: &WorkspaceAddress) -> Option<LayoutsOutput> {
        let next = self.saving.remove(workspace)??;
        self.saving.insert(workspace.clone(), None);
        Some(LayoutsOutput::Save(next))
    }

    fn forget(&mut self, id: &SessionId) -> Vec<LayoutsOutput> {
        let layouts = self.layouts.values();
        let without: Vec<_> = layouts.filter_map(|layout| layout.forgetting(id)).collect();
        without
            .into_iter()
            .flat_map(|layout| self.became(layout))
            .collect()
    }

    fn forget_unrecorded(&mut self) -> Vec<LayoutsOutput> {
        let Some(recorded) = &self.recorded else {
            return Vec::new();
        };
        let named: BTreeSet<_> = self
            .layouts
            .values()
            .flat_map(PaneLayout::sessions)
            .collect();
        let gone: Vec<_> = named.difference(recorded).cloned().collect();
        gone.iter().flat_map(|id| self.forget(id)).collect()
    }

    fn not_ended(&self, mut sessions: Vec<SessionId>) -> Vec<SessionId> {
        sessions.retain(|id| !self.ended.contains(id));
        sessions
    }

    fn became(&mut self, layout: PaneLayout) -> Vec<LayoutsOutput> {
        let workspace = layout.workspace().clone();
        self.layouts.insert(workspace.clone(), layout.clone());
        let changed = LayoutsOutput::Changed(layout.clone());
        if let Some(next) = self.saving.get_mut(&workspace) {
            *next = Some(layout);
            return vec![changed];
        }
        self.saving.insert(workspace, None);
        vec![changed, LayoutsOutput::Save(layout)]
    }
}
