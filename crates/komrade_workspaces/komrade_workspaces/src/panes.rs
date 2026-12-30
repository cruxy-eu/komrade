//! How the tabs of a workspace are laid out in panes: which tabs it has, in which order, and how its panes are split.
//!
//! Every window on the same daemon shows the same one. Which tab or pane I am in is no part of it.

use std::collections::BTreeSet;

use komrade_kernel::{SessionId, WorkspaceAddress};

/// The panes that one workspace may have. A split nests at most one level less, so the layout stays shallow enough for
/// whoever reads it as JSON.
pub const MOST_PANES: usize = 32;

/// The tabs that one workspace may name, with the sessions whose tabs are closed.
pub const MOST_TABS: usize = 500;

/// The bytes that the ID of a session may have in a layout. komrade's own have eight.
pub const LONGEST_SESSION_ID: usize = 64;

/// The panes of one workspace: the aggregate root, under the address of its workspace.
///
/// A session of the workspace that it neither names nor has closed is shown behind the tabs of the pane that
/// [`settle`](Self::settle) says. A session that it names and that is not there keeps its tab, until the sessions say
/// that it ended.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneLayout {
    workspace: WorkspaceAddress,
    root: PaneTree,
    closed: BTreeSet<SessionId>,
    next: u64,
}

/// What a [`PaneLayout`] is made of, for whoever keeps one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneLayoutParts {
    pub workspace: WorkspaceAddress,
    pub root: PaneTree,
    /// The sessions whose tabs I closed. They run on.
    pub closed: BTreeSet<SessionId>,
    /// The number that the next pane or split gets. No number is given twice, so a change that names one that is gone
    /// never meets another.
    pub next: u64,
}

/// A pane, or two parts next to each other that are each one of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneTree {
    Pane(Pane),
    Split(Box<Split>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pane {
    pub id: PaneId,
    /// From left to right. Only a pane that is alone may have none.
    pub tabs: Vec<Tab>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    pub id: SplitId,
    pub direction: Direction,
    /// What `first` takes of it.
    pub share: Share,
    /// The left one, or the upper one.
    pub first: PaneTree,
    pub second: PaneTree,
}

/// Names a pane in the layout of one workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaneId(pub u64);

/// Names a split in the layout of one workspace. Panes and splits are numbered from one count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SplitId(pub u64);

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tab {
    Session { id: SessionId },
    Changes,
}

/// How the two parts of a split are next to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Side by side.
    Across,
    /// One above the other.
    Down,
}

/// On which side of something a new pane goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// A part of a whole, in millionths: more than nothing, and less than all of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share(u32);

/// A share that is nothing, or all of it, or more.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a share is from 1 to {most} millionths, and this one is {millionths}", most = Share::WHOLE - 1)]
pub struct ShareError {
    pub millionths: u32,
}

impl Share {
    const WHOLE: u32 = 1_000_000;
    const HALF: Self = Self(Self::WHOLE / 2);

    pub fn new(millionths: u32) -> Result<Self, ShareError> {
        match millionths {
            1..Self::WHOLE => Ok(Self(millionths)),
            _ => Err(ShareError { millionths }),
        }
    }

    pub fn millionths(self) -> u32 {
        self.0
    }
}

/// Where a tab goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabPlace {
    /// Into a pane, in front of `before`, or last when there is none or it is not in that pane.
    In { pane: PaneId, before: Option<Tab> },
    /// Into a new pane, which takes half of `pane`.
    Beside { pane: PaneId, way: Way },
    /// Into a new pane, which takes half of the workspace.
    BesideAll { way: Way },
}

/// Why the layout of a workspace is as it was.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PanesError {
    #[error("there is no pane {pane} any more", pane = pane.0)]
    UnknownPane { pane: PaneId },
    #[error("there is no split {split} any more", split = split.0)]
    UnknownSplit { split: SplitId },
    #[error("a workspace has {most} panes at most")]
    TooManyPanes { most: usize },
    #[error("a workspace has {most} tabs at most, with those that are closed")]
    TooManyTabs { most: usize },
    #[error("the ID of a session has {longest} bytes at most, and this one has {length}")]
    SessionIdTooLong { length: usize, longest: usize },
}

/// What was kept is no layout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PaneLayoutError {
    #[error("two panes or splits have the number {id}")]
    NumberTwice { id: u64 },
    #[error("the next number is {next}, and {id} is given already")]
    NumberNotGivenYet { id: u64, next: u64 },
    #[error("pane {pane} has no tab, and is not alone", pane = pane.0)]
    EmptyPane { pane: PaneId },
    #[error("a tab is there twice")]
    TabTwice,
    #[error("{error}")]
    TooLarge { error: PanesError },
}

impl PaneLayout {
    /// The layout of a workspace that nobody laid out: one pane, which names no tab.
    pub fn new(workspace: WorkspaceAddress) -> Self {
        Self {
            workspace,
            root: PaneTree::Pane(Pane {
                id: PaneId(1),
                tabs: Vec::new(),
            }),
            closed: BTreeSet::new(),
            next: 2,
        }
    }

    /// The layout that `parts` were taken from.
    ///
    /// # Errors
    ///
    /// [`PaneLayoutError`] when they are none that a layout can become.
    pub fn from_parts(parts: PaneLayoutParts) -> Result<Self, PaneLayoutError> {
        let PaneLayoutParts {
            workspace,
            root,
            closed,
            next,
        } = parts;
        let mut numbers = BTreeSet::new();
        for id in root.numbers() {
            if id >= next {
                return Err(PaneLayoutError::NumberNotGivenYet { id, next });
            }
            if !numbers.insert(id) {
                return Err(PaneLayoutError::NumberTwice { id });
            }
        }
        let panes = root.panes();
        if let ([_, _, ..], Some(empty)) =
            (&panes[..], panes.iter().find(|pane| pane.tabs.is_empty()))
        {
            return Err(PaneLayoutError::EmptyPane { pane: empty.id });
        }
        let mut sessions = closed.clone();
        let mut has_changes = false;
        for tab in panes.iter().flat_map(|pane| &pane.tabs) {
            let is_new = match tab {
                Tab::Session { id } => sessions.insert(id.clone()),
                Tab::Changes => !std::mem::replace(&mut has_changes, true),
            };
            if !is_new {
                return Err(PaneLayoutError::TabTwice);
            }
        }
        let layout = Self {
            workspace,
            root,
            closed,
            next,
        };
        layout
            .check_size()
            .and_then(|()| check_ids(&sessions))
            .map_err(|error| PaneLayoutError::TooLarge { error })?;
        Ok(layout)
    }

    pub fn into_parts(self) -> PaneLayoutParts {
        let Self {
            workspace,
            root,
            closed,
            next,
        } = self;
        PaneLayoutParts {
            workspace,
            root,
            closed,
            next,
        }
    }

    pub fn workspace(&self) -> &WorkspaceAddress {
        &self.workspace
    }

    pub fn root(&self) -> &PaneTree {
        &self.root
    }

    pub fn closed(&self) -> &BTreeSet<SessionId> {
        &self.closed
    }

    /// Names each of `sessions`, those that are there, that this neither names nor has closed: where every window shows
    /// them. That is behind the tabs of the first pane, from the top left, that has a session that is there, or else of
    /// the first pane.
    pub fn settle(&mut self, sessions: &[SessionId]) {
        let panes = self.root.panes();
        let has_one = |pane: &&&Pane| {
            pane.tabs.iter().any(|tab| match tab {
                Tab::Session { id } => sessions.contains(id),
                Tab::Changes => false,
            })
        };
        let home = panes.iter().find(has_one).or(panes.first());
        let Some(home) = home.map(|pane| pane.id) else {
            return;
        };
        let mut known = self.closed.clone();
        known.extend(panes.iter().flat_map(|pane| &pane.tabs).filter_map(session));
        let Some(home) = self.root.pane_mut(home) else {
            return;
        };
        for id in sessions {
            if known.insert(id.clone()) {
                home.tabs.push(Tab::Session { id: id.clone() });
            }
        }
    }

    /// The layout once `tab` is at `at`, where whoever asks sees `sessions`. It opens the tab, opens it again, or moves
    /// it.
    ///
    /// A pane keeps its place when the tab that is to go beside it is its only one.
    pub(crate) fn placed(
        &self,
        sessions: &[SessionId],
        tab: &Tab,
        at: &TabPlace,
    ) -> Result<Self, PanesError> {
        let mut seen = check_sessions(sessions)?;
        let mut now = self.clone();
        if let Tab::Session { id } = tab {
            check_id(id)?;
            now.closed.remove(id);
            if !seen.contains(id) {
                seen.push(id.clone());
            }
        }
        now.settle(&seen);
        match at {
            TabPlace::In { pane, before } => {
                let target = now.known_pane(*pane)?;
                if before.as_ref() == Some(tab) && target.tabs.contains(tab) {
                    return now.checked();
                }
                now.root.detach(tab);
                now.put_in(*pane, tab, before.as_ref());
                now.prune();
            }
            TabPlace::Beside { pane, way } => {
                let target = now.known_pane(*pane)?;
                if holds_no_other(target, tab) {
                    now.root.detach(tab);
                    now.put_in(*pane, tab, None);
                    now.prune();
                } else {
                    now.root.detach(tab);
                    now.prune();
                    let new = now.new_pane(tab);
                    let split = SplitId(now.next_number());
                    if let Some(node) = now.root.node_mut(*pane) {
                        node.split(split, new, *way);
                    }
                }
            }
            TabPlace::BesideAll { way } => match &now.root {
                PaneTree::Pane(pane) if holds_no_other(pane, tab) => {
                    let pane = pane.id;
                    now.root.detach(tab);
                    now.put_in(pane, tab, None);
                }
                _ => {
                    now.root.detach(tab);
                    now.prune();
                    let new = now.new_pane(tab);
                    let split = SplitId(now.next_number());
                    now.root.split(split, new, *way);
                }
            },
        }
        now.checked()
    }

    /// The layout once `tab` is closed, where whoever asks sees `sessions`. A session runs on without one.
    pub(crate) fn without(&self, sessions: &[SessionId], tab: &Tab) -> Result<Self, PanesError> {
        let seen = check_sessions(sessions)?;
        let mut now = self.clone();
        if let Tab::Session { id } = tab {
            check_id(id)?;
            now.closed.insert(id.clone());
        }
        now.settle(&seen);
        now.root.detach(tab);
        now.prune();
        now.checked()
    }

    /// The layout once the first part of `split` takes `share` of it.
    pub(crate) fn shared(&self, split: SplitId, share: Share) -> Result<Self, PanesError> {
        let mut now = self.clone();
        let found = now.root.split_mut(split);
        found.ok_or(PanesError::UnknownSplit { split })?.share = share;
        Ok(now)
    }

    /// The layout without the session `id`, which ended. None when it says nothing of it.
    pub(crate) fn forgetting(&self, id: &SessionId) -> Option<Self> {
        let mut now = self.clone();
        let was_closed = now.closed.remove(id);
        let had_a_tab = now.root.detach(&Tab::Session { id: id.clone() });
        now.prune();
        (was_closed || had_a_tab).then_some(now)
    }

    /// Every session that it names, or has closed.
    pub(crate) fn sessions(&self) -> BTreeSet<SessionId> {
        let panes = self.root.panes();
        let named = panes.iter().flat_map(|pane| &pane.tabs).filter_map(session);
        named.chain(self.closed.iter().cloned()).collect()
    }

    fn known_pane(&self, pane: PaneId) -> Result<&Pane, PanesError> {
        let found = self.root.panes().into_iter().find(|it| it.id == pane);
        found.ok_or(PanesError::UnknownPane { pane })
    }

    fn put_in(&mut self, pane: PaneId, tab: &Tab, before: Option<&Tab>) {
        if let Some(pane) = self.root.pane_mut(pane) {
            let at = pane.tabs.iter().position(|it| Some(it) == before);
            let at = at.unwrap_or(pane.tabs.len());
            pane.tabs.insert(at, tab.clone());
        }
    }

    fn new_pane(&mut self, tab: &Tab) -> Pane {
        Pane {
            id: PaneId(self.next_number()),
            tabs: vec![tab.clone()],
        }
    }

    fn next_number(&mut self) -> u64 {
        let number = self.next;
        self.next += 1;
        number
    }

    fn prune(&mut self) {
        let root = std::mem::replace(&mut self.root, PaneTree::empty(PaneId(0)));
        self.root = root.without_empty_panes();
    }

    fn checked(self) -> Result<Self, PanesError> {
        self.check_size()?;
        Ok(self)
    }

    fn check_size(&self) -> Result<(), PanesError> {
        let panes = self.root.panes();
        if panes.len() > MOST_PANES {
            return Err(PanesError::TooManyPanes { most: MOST_PANES });
        }
        let tabs: usize = panes.iter().map(|pane| pane.tabs.len()).sum();
        if tabs + self.closed.len() > MOST_TABS {
            return Err(PanesError::TooManyTabs { most: MOST_TABS });
        }
        Ok(())
    }
}

fn session(tab: &Tab) -> Option<SessionId> {
    match tab {
        Tab::Session { id } => Some(id.clone()),
        Tab::Changes => None,
    }
}

fn holds_no_other(pane: &Pane, tab: &Tab) -> bool {
    pane.tabs.iter().all(|it| it == tab)
}

fn check_sessions(sessions: &[SessionId]) -> Result<Vec<SessionId>, PanesError> {
    if sessions.len() > MOST_TABS {
        return Err(PanesError::TooManyTabs { most: MOST_TABS });
    }
    check_ids(sessions)?;
    Ok(sessions.to_vec())
}

fn check_ids<'a>(ids: impl IntoIterator<Item = &'a SessionId>) -> Result<(), PanesError> {
    ids.into_iter().try_for_each(check_id)
}

fn check_id(id: &SessionId) -> Result<(), PanesError> {
    let length = id.as_str().len();
    if length > LONGEST_SESSION_ID {
        return Err(PanesError::SessionIdTooLong {
            length,
            longest: LONGEST_SESSION_ID,
        });
    }
    Ok(())
}

impl PaneTree {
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

    /// Without the panes that have no tab, but for the first when none has any.
    #[must_use]
    pub fn without_empty_panes(self) -> Self {
        let first = self.panes().first().map_or(PaneId(1), |pane| pane.id);
        self.pruned().unwrap_or_else(|| Self::empty(first))
    }

    fn empty(id: PaneId) -> Self {
        Self::Pane(Pane {
            id,
            tabs: Vec::new(),
        })
    }

    /// The numbers of its panes and its splits.
    fn numbers(&self) -> Vec<u64> {
        match self {
            Self::Pane(pane) => vec![pane.id.0],
            Self::Split(split) => {
                let mut numbers = split.first.numbers();
                numbers.push(split.id.0);
                numbers.extend(split.second.numbers());
                numbers
            }
        }
    }

    fn node_mut(&mut self, id: PaneId) -> Option<&mut Self> {
        let is_it = matches!(self, Self::Pane(pane) if pane.id == id);
        if is_it {
            return Some(self);
        }
        match self {
            Self::Pane(_) => None,
            Self::Split(split) => {
                let Split { first, second, .. } = &mut **split;
                first.node_mut(id).or_else(|| second.node_mut(id))
            }
        }
    }

    fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        match self.node_mut(id)? {
            Self::Pane(pane) => Some(pane),
            Self::Split(_) => None,
        }
    }

    fn split_mut(&mut self, id: SplitId) -> Option<&mut Split> {
        match self {
            Self::Pane(_) => None,
            Self::Split(split) => {
                if split.id == id {
                    return Some(split);
                }
                let Split { first, second, .. } = &mut **split;
                first.split_mut(id).or_else(|| second.split_mut(id))
            }
        }
    }

    /// Takes `tab` out of whichever pane has it, and says whether one had.
    fn detach(&mut self, tab: &Tab) -> bool {
        match self {
            Self::Pane(pane) => {
                let before = pane.tabs.len();
                pane.tabs.retain(|it| it != tab);
                pane.tabs.len() < before
            }
            Self::Split(split) => split.first.detach(tab) || split.second.detach(tab),
        }
    }

    /// Without the panes that have no tab, and without the splits of which one part is left.
    fn pruned(self) -> Option<Self> {
        match self {
            Self::Pane(pane) => (!pane.tabs.is_empty()).then_some(Self::Pane(pane)),
            Self::Split(split) => {
                let Split {
                    id,
                    direction,
                    share,
                    first,
                    second,
                } = *split;
                match (first.pruned(), second.pruned()) {
                    (Some(first), Some(second)) => Some(Self::Split(Box::new(Split {
                        id,
                        direction,
                        share,
                        first,
                        second,
                    }))),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    /// Puts `new` on that side of this, and halves what both take.
    fn split(&mut self, id: SplitId, new: Pane, way: Way) {
        let before = std::mem::replace(
            self,
            Self::Pane(Pane {
                id: new.id,
                tabs: Vec::new(),
            }),
        );
        let new = Self::Pane(new);
        let (direction, first, second) = match way {
            Way::Left => (Direction::Across, new, before),
            Way::Right => (Direction::Across, before, new),
            Way::Up => (Direction::Down, new, before),
            Way::Down => (Direction::Down, before, new),
        };
        *self = Self::Split(Box::new(Split {
            id,
            direction,
            share: Share::HALF,
            first,
            second,
        }));
    }
}
