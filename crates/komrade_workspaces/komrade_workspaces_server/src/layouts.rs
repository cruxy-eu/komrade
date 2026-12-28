//! How the panes of the workspaces are laid out, as it travels. Sans-IO.

use std::collections::BTreeSet;

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_workspaces::{self as core, LayoutStoreError, Layouts, LayoutsOutput, PaneLayout};
use komrade_workspaces_api::{
    self as api, ChangeLayoutError, CloseTab, LaidOut, LayoutChange, LayoutList, PlaceTab,
    ShareSplit, WorkspaceLayout,
};

/// One change of the layout of a workspace, as a client asks for it.
pub(crate) enum ChangeLayout {
    Place(PlaceTab),
    Close(CloseTab),
    Share(ShareSplit),
}

impl ChangeLayout {
    pub(crate) fn workspace(&self) -> &WorkspaceAddress {
        match self {
            Self::Place(place) => &place.workspace,
            Self::Close(close) => &close.workspace,
            Self::Share(share) => &share.workspace,
        }
    }

    fn into_change(self) -> Result<core::ChangePanes, ChangeLayoutError> {
        Ok(match self {
            Self::Place(PlaceTab {
                workspace: _,
                sessions,
                tab,
                at,
            }) => core::ChangePanes::Place {
                sessions,
                tab: tab_from(tab)?,
                at: place_from(at)?,
            },
            Self::Close(CloseTab {
                workspace: _,
                sessions,
                tab,
            }) => core::ChangePanes::Close {
                sessions,
                tab: tab_from(tab)?,
            },
            Self::Share(ShareSplit {
                workspace: _,
                split,
                share,
            }) => core::ChangePanes::Share {
                split: core::SplitId(split.0),
                share: core::Share::new(share)
                    .map_err(|_| ChangeLayoutError::BadShare { share })?,
            },
        })
    }
}

/// What to do about a layout.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LayoutStep {
    Publish(Revision, LayoutChange),
    Save(PaneLayout),
}

/// The layouts, with the revision they are at.
pub(crate) struct ServedLayouts {
    layouts: Layouts,
    revision: Revision,
}

impl ServedLayouts {
    /// The layouts as they were `kept`. When none could be read, each is the default one, and none is changed.
    pub(crate) fn read(kept: Result<Vec<PaneLayout>, LayoutStoreError>) -> Self {
        Self {
            layouts: match kept {
                Ok(layouts) => Layouts::holding(layouts),
                Err(error) => Layouts::not_read(error.reason),
            },
            revision: Revision::INITIAL,
        }
    }

    pub(crate) fn snapshot(&self, run: RunId) -> Snapshot<LayoutList> {
        Snapshot {
            run,
            revision: self.revision,
            state: LayoutList {
                layouts: self.layouts.all().map(layout).collect(),
                not_read: self.layouts.why_not_read().map(ToOwned::to_owned),
            },
        }
    }

    pub(crate) fn is_read(&self) -> bool {
        self.layouts.why_not_read().is_none()
    }

    pub(crate) fn read_again(&mut self, kept: Vec<PaneLayout>) -> Vec<LayoutStep> {
        let outputs = self.layouts.read_again(kept);
        self.steps(outputs)
    }

    pub(crate) fn sessions_recorded(&mut self, recorded: BTreeSet<SessionId>) -> Vec<LayoutStep> {
        let outputs = self.layouts.sessions_recorded(recorded);
        self.steps(outputs)
    }

    /// Carries out `change`. The answer says the revision that it left, or the one that stays when nothing changed.
    pub(crate) fn change(
        &mut self,
        change: ChangeLayout,
        run: RunId,
    ) -> (Result<LaidOut, ChangeLayoutError>, Vec<LayoutStep>) {
        let workspace = change.workspace().clone();
        let changed = change.into_change().and_then(|change| {
            self.layouts
                .change(&workspace, change)
                .map_err(change_error)
        });
        match changed {
            Ok((now, outputs)) => {
                let steps = self.steps(outputs);
                let answer = LaidOut {
                    run,
                    revision: self.revision,
                    layout: layout(&now),
                };
                (Ok(answer), steps)
            }
            Err(error) => (Err(error), Vec::new()),
        }
    }

    pub(crate) fn session_ended(&mut self, id: SessionId) -> Vec<LayoutStep> {
        let outputs = self.layouts.session_ended(id);
        self.steps(outputs)
    }

    pub(crate) fn workspace_removed(&mut self, workspace: &WorkspaceAddress) -> Vec<LayoutStep> {
        let output = self.layouts.workspace_removed(workspace);
        self.steps(output)
    }

    pub(crate) fn saved(&mut self, workspace: &WorkspaceAddress) -> Vec<LayoutStep> {
        let output = self.layouts.saved(workspace);
        self.steps(output)
    }

    fn steps(&mut self, outputs: impl IntoIterator<Item = LayoutsOutput>) -> Vec<LayoutStep> {
        let mut publish = |change| {
            self.revision = self.revision.next();
            LayoutStep::Publish(self.revision, change)
        };
        outputs
            .into_iter()
            .map(|output| match output {
                LayoutsOutput::Changed(now) => publish(LayoutChange::LayoutChanged {
                    layout: layout(&now),
                }),
                LayoutsOutput::Read(layouts) => publish(LayoutChange::LayoutsRead {
                    layouts: layouts.iter().map(layout).collect(),
                }),
                LayoutsOutput::Removed(workspace) => {
                    publish(LayoutChange::LayoutRemoved { workspace })
                }
                LayoutsOutput::Save(layout) => LayoutStep::Save(layout),
            })
            .collect()
    }
}

pub(crate) fn no_such_workspace(error: core::NoSuchWorkspace) -> ChangeLayoutError {
    match error {
        core::NoSuchWorkspace::Unknown { workspace } => {
            ChangeLayoutError::UnknownWorkspace { workspace }
        }
        core::NoSuchWorkspace::NotLoaded { project } => ChangeLayoutError::NotLoaded { project },
        core::NoSuchWorkspace::Unavailable { project, error } => ChangeLayoutError::Unavailable {
            project,
            reason: error.reason,
        },
    }
}

fn change_error(error: core::ChangePanesError) -> ChangeLayoutError {
    let refused = match error {
        core::ChangePanesError::Refused { error } => error,
        core::ChangePanesError::SessionEnded { session } => {
            return ChangeLayoutError::SessionEnded { session };
        }
        core::ChangePanesError::NotRead { reason } => return ChangeLayoutError::NotRead { reason },
    };
    match refused {
        core::PanesError::UnknownPane { pane } => ChangeLayoutError::UnknownPane {
            pane: api::PaneId(pane.0),
        },
        core::PanesError::UnknownSplit { split } => ChangeLayoutError::UnknownSplit {
            split: api::SplitId(split.0),
        },
        core::PanesError::TooManyPanes { most } => ChangeLayoutError::TooManyPanes { most },
        core::PanesError::TooManyTabs { most } => ChangeLayoutError::TooManyTabs { most },
        core::PanesError::SessionIdTooLong { length, longest } => {
            ChangeLayoutError::SessionIdTooLong { length, longest }
        }
    }
}

fn tab_from(tab: api::PaneTab) -> Result<core::Tab, ChangeLayoutError> {
    match tab {
        api::PaneTab::Session { id } => Ok(core::Tab::Session { id }),
        api::PaneTab::Changes => Ok(core::Tab::Changes),
        api::PaneTab::Unknown => Err(ChangeLayoutError::UnknownTab),
    }
}

fn place_from(at: api::TabPlace) -> Result<core::TabPlace, ChangeLayoutError> {
    let way_from = |way| match way {
        api::Way::Left => core::Way::Left,
        api::Way::Right => core::Way::Right,
        api::Way::Up => core::Way::Up,
        api::Way::Down => core::Way::Down,
    };
    Ok(match at {
        api::TabPlace::In { pane, before } => core::TabPlace::In {
            pane: core::PaneId(pane.0),
            before: before.map(tab_from).transpose()?,
        },
        api::TabPlace::Beside { pane, way } => core::TabPlace::Beside {
            pane: core::PaneId(pane.0),
            way: way_from(way),
        },
        api::TabPlace::BesideAll { way } => core::TabPlace::BesideAll { way: way_from(way) },
    })
}

fn layout(layout: &PaneLayout) -> WorkspaceLayout {
    WorkspaceLayout {
        workspace: layout.workspace().clone(),
        root: tree(layout.root()),
        closed: layout.closed().clone(),
    }
}

fn tree(tree: &core::PaneTree) -> api::PaneTree {
    match tree {
        core::PaneTree::Pane(pane) => api::PaneTree::Pane(api::Pane {
            id: api::PaneId(pane.id.0),
            tabs: pane
                .tabs
                .iter()
                .map(|tab| match tab {
                    core::Tab::Session { id } => api::PaneTab::Session { id: id.clone() },
                    core::Tab::Changes => api::PaneTab::Changes,
                })
                .collect(),
        }),
        core::PaneTree::Split(split) => api::PaneTree::Split(Box::new(api::Split {
            id: api::SplitId(split.id.0),
            direction: match split.direction {
                core::Direction::Across => api::Direction::Across,
                core::Direction::Down => api::Direction::Down,
            },
            share: split.share.millionths(),
            first: self::tree(&split.first),
            second: self::tree(&split.second),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> core::Tab {
        core::Tab::Session { id: id.into() }
    }

    fn pane(id: u64, tabs: Vec<core::Tab>) -> core::PaneTree {
        core::PaneTree::Pane(core::Pane {
            id: core::PaneId(id),
            tabs,
        })
    }

    fn split(id: u64, first: core::PaneTree, second: core::PaneTree) -> core::PaneTree {
        core::PaneTree::Split(Box::new(core::Split {
            id: core::SplitId(id),
            direction: core::Direction::Across,
            share: core::Share::new(250_000).expect("a share"),
            first,
            second,
        }))
    }

    /// The daemon and its clients each have the rule, on their own types.
    #[test]
    fn a_client_shows_a_session_that_nobody_placed_where_the_daemon_keeps_it() {
        let trees = [
            pane(1, vec![]),
            pane(1, vec![core::Tab::Changes, session("a")]),
            split(3, pane(1, vec![session("a")]), pane(2, vec![session("b")])),
            split(
                3,
                pane(1, vec![core::Tab::Changes]),
                pane(2, vec![session("b")]),
            ),
            split(
                5,
                split(
                    3,
                    pane(1, vec![session("gone")]),
                    pane(2, vec![session("c")]),
                ),
                pane(4, vec![core::Tab::Changes, session("a")]),
            ),
        ];
        let seen: [&[&str]; 5] = [
            &[],
            &["a"],
            &["b", "a"],
            &["d", "closed", "b", "d"],
            &["d", "c"],
        ];
        for root in trees {
            for seen in seen {
                let sessions: Vec<SessionId> = seen.iter().map(|id| (*id).into()).collect();
                let mut kept = PaneLayout::from_parts(core::PaneLayoutParts {
                    workspace: "kp/main".parse().expect("an address"),
                    root: root.clone(),
                    closed: ["closed".into()].into(),
                    next: 9,
                })
                .expect("a layout");
                let mut shown = layout(&kept);

                kept.settle(&sessions);
                shown.settle(&sessions);

                assert_eq!(shown, layout(&kept), "{root:?} with {seen:?}");
            }
        }
    }
}
