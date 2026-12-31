//! How the tabs of each workspace are laid out in panes, as the daemon keeps it for every window, with what I changed
//! and it did not answer yet.
//!
//! What I do shows at once. It is asked of the daemon one change after another, and it is drawn over what the daemon
//! says until that has it: nothing jumps back when the answer comes, and what others change meanwhile shows too.
//! The layout of a workspace that the daemon keeps none of is this window's own.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_workspaces_api as wire;

use crate::names::RowId;
use crate::panes::{
    Direction, LineId, Names, NewPane, Node, Pane, PaneId, Panes, Place, Share, Split, Way,
};
use crate::tabs::{Failure, StartId, Tab};

/// What the daemon says of the layouts of the workspaces.
pub type LayoutMessage = StreamMessage<wire::LayoutList, wire::LayoutChange>;

/// A change of the layout of a workspace, which the daemon keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutRequest {
    Place(wire::PlaceTab),
    Close(wire::CloseTab),
    Share(wire::ShareSplit),
}

impl LayoutRequest {
    pub fn workspace(&self) -> &WorkspaceAddress {
        match self {
            Self::Place(place) => &place.workspace,
            Self::Close(close) => &close.workspace,
            Self::Share(share) => &share.workspace,
        }
    }
}

/// What came of a [`LayoutRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutAnswer {
    /// The layout with the change in it.
    Changed(wire::LaidOut),
    Refused(wire::ChangeLayoutError),
    Failed(Failure),
}

/// What was in front in a workspace, in this window alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFront {
    pub workspace: WorkspaceAddress,
    /// The tab that I was at.
    pub at: Tab,
    /// The tab that each pane showed, that one among them.
    pub shown: Vec<Tab>,
}

/// Where the layouts are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Kept {
    /// The daemon did not say them yet.
    #[default]
    Loading,
    Daemon {
        list: wire::LayoutList,
        run: RunId,
        /// The one that `list` is at.
        revision: Revision,
    },
    /// The daemon serves none: every layout is this window's own.
    Nowhere,
}

/// The tabs of a workspace in their panes, with the sessions whose tab is closed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Layout {
    root: Node,
    /// They run on. One that ended stays here: no other session has its ID.
    closed: BTreeSet<SessionId>,
}

impl Layout {
    fn has(&self, id: &SessionId) -> bool {
        let tab = Tab::Session(id.clone());
        self.closed.contains(id) || self.root.holder_of(&tab).is_some()
    }

    /// Gives each of `sessions` that this does not know a tab, where [`wire::WorkspaceLayout::settle`] says.
    fn settle(&mut self, sessions: &[SessionId]) {
        let new = sessions.iter().filter(|id| !self.has(id)).cloned();
        let new: Vec<Tab> = new.map(Tab::Session).collect();
        let has_one = |pane: &&&Pane| {
            pane.tabs
                .iter()
                .any(|tab| matches!(tab, Tab::Session(id) if sessions.contains(id)))
        };
        let panes = self.root.panes();
        let home = panes.iter().find(has_one).map(|pane| pane.id);
        let pane = home.unwrap_or(self.root.first_pane());
        let last = Place::In { pane, before: None };
        for tab in new {
            self.root.put(&tab, &last, NewPane::default());
        }
    }

    fn apply(&mut self, edit: &Edit) {
        match edit {
            Edit::Place { tab, at, new } => {
                if let Tab::Session(id) = tab {
                    self.closed.remove(id);
                }
                self.root.put(tab, at, *new);
            }
            Edit::Close(tab) => {
                if let Tab::Session(id) = tab {
                    self.closed.insert(id.clone());
                }
                self.root.close(tab);
            }
            Edit::Share { line, share } => self.root.share(*line, *share),
        }
    }
}

/// Something I change in the layout of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Edit {
    /// Open this tab, open it again, or move it.
    Place {
        tab: Tab,
        at: Place,
        /// What the pane is called that it may get for itself.
        new: NewPane,
    },
    Close(Tab),
    Share {
        line: LineId,
        share: Share,
    },
}

/// A session that I asked for, which is not answered yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Starting {
    pub id: StartId,
    /// The row of its workspace.
    pub row: RowId,
    /// The sessions that its workspace had then.
    pub beside: BTreeSet<SessionId>,
    pub to: ComesTo,
}

/// Where a session that I started comes. When that is gone or has no room any more, it comes to the pane I am in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComesTo {
    Into(PaneId),
    RightOf(PaneId),
}

/// Whose word it is which tab each pane of a workspace shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Fronts {
    /// I did not go to any of its tabs yet.
    #[default]
    AsTheyCome,
    /// They are as I left them when the window closed. A tab that is not there is passed over, and may come still.
    Remembered(InFront),
    Mine,
}

/// Whether the daemon was asked for the oldest of my edits. It is asked for one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OldestEdit {
    /// It was not, or there is none.
    NotAsked,
    /// It was, and did not answer yet.
    Asked,
}

/// The tabs of one workspace that I opened in this window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Laid {
    /// Under which the daemon keeps its layout. A pull request alone and a free session have none.
    address: Option<WorkspaceAddress>,
    /// Its sessions, in the order of its card when I opened it, and those that came since after them.
    sessions: Vec<SessionId>,
    /// Its layout while the daemon keeps none.
    own: Layout,
    names: BTreeMap<wire::PaneId, PaneId>,
    lines: BTreeMap<wire::SplitId, LineId>,
    /// What I changed and the daemon did not answer, the oldest first.
    edits: VecDeque<Edit>,
    oldest_edit: OldestEdit,
    /// What the daemon answered last, until its stream says it too. What the stream says before that is older.
    answered: Option<wire::LaidOut>,
    pub starting: Option<Starting>,
    /// The line that I drag, where it is.
    line: Option<(LineId, Share)>,
    fronts: Fronts,
    panes: Panes,
}

impl Laid {
    pub fn new(
        address: Option<WorkspaceAddress>,
        tabs: Vec<Tab>,
        remembered: Option<InFront>,
        names: &mut Names,
    ) -> Self {
        let id = names.pane();
        Self {
            address,
            sessions: Vec::new(),
            own: Layout {
                root: Node::Pane(Pane { id, tabs }),
                closed: BTreeSet::new(),
            },
            names: BTreeMap::new(),
            lines: BTreeMap::new(),
            edits: VecDeque::new(),
            oldest_edit: OldestEdit::NotAsked,
            answered: None,
            starting: None,
            line: None,
            fronts: remembered.map_or(Fronts::AsTheyCome, Fronts::Remembered),
            panes: Panes::empty(id),
        }
    }

    pub fn panes(&self) -> &Panes {
        &self.panes
    }

    pub fn address(&self) -> Option<&WorkspaceAddress> {
        self.address.as_ref()
    }

    /// It has another address from now on, because I adopted it. I stay at the tab in front, when that `is_there`: it gets
    /// a tab where the daemon has none for it. What else I laid out while it was a worktree is not kept.
    /// Returns what to ask of the daemon.
    #[must_use]
    pub fn moves_to(
        &mut self,
        address: Option<WorkspaceAddress>,
        is_there: impl Fn(&Tab) -> bool,
        kept: &Kept,
        names: &mut Names,
    ) -> Option<LayoutRequest> {
        self.address = address;
        self.names.clear();
        self.lines.clear();
        self.edits.clear();
        self.oldest_edit = OldestEdit::NotAsked;
        self.answered = None;
        self.line = None;
        let front = self.panes.front().filter(|tab| is_there(tab)).cloned()?;
        let mut layout = self.base(kept, names);
        layout.settle(&self.settled());
        if layout.root.holder_of(&front).is_some() {
            return None;
        }
        let edit = Edit::Place {
            tab: front,
            at: Place::In {
                pane: layout.root.first_pane(),
                before: None,
            },
            new: names.new_pane(),
        };
        self.edit(edit, kept)
    }

    /// Whether the daemon keeps its layout, and did not say it yet.
    pub fn is_loading(&self, kept: &Kept) -> bool {
        self.address.is_some() && *kept == Kept::Loading
    }

    /// Whether it has the session `id`, which may be the one that I started: nothing is drawn of it until that is known.
    pub fn may_be_the_started(&self, id: &SessionId) -> bool {
        let starting = self.starting.as_ref();
        starting.is_some_and(|start| !start.beside.contains(id))
    }

    /// It has `sessions` from now on. Those that are new come after the others: no tab moves because one started.
    pub fn has_sessions(&mut self, sessions: &[SessionId]) {
        self.sessions.retain(|id| sessions.contains(id));
        for id in sessions {
            if !self.sessions.contains(id) {
                self.sessions.push(id.clone());
            }
        }
    }

    /// The sessions that get a tab without being asked.
    fn settled(&self) -> Vec<SessionId> {
        let sessions = self.sessions.iter();
        let settled = sessions.filter(|id| !self.may_be_the_started(id));
        settled.cloned().collect()
    }

    /// What the daemon says of its layout, or none when this window has its own.
    fn of_the_daemon(&self, kept: &Kept) -> Option<wire::WorkspaceLayout> {
        let Kept::Daemon { list, .. } = kept else {
            return None;
        };
        let address = self.address.as_ref()?;
        let answered = self.answered.as_ref().map(|answered| &answered.layout);
        Some(match answered.or(list.of(address)) {
            Some(layout) => layout.clone(),
            None => wire::WorkspaceLayout::new(address.clone()),
        })
    }

    /// Its layout as it is kept, without what I changed since.
    fn base(&mut self, kept: &Kept, names: &mut Names) -> Layout {
        let Some(layout) = self.of_the_daemon(kept) else {
            return self.own.clone();
        };
        Layout {
            root: self.read(layout.root, names),
            closed: layout.closed,
        }
    }

    fn read(&mut self, tree: wire::PaneTree, names: &mut Names) -> Node {
        match tree {
            wire::PaneTree::Pane(pane) => {
                let id = self.names.entry(pane.id);
                Node::Pane(Pane {
                    id: *id.or_insert_with(|| names.pane()),
                    tabs: pane.tabs.into_iter().filter_map(shown).collect(),
                })
            }
            wire::PaneTree::Split(split) => {
                let line = self.lines.entry(split.id);
                Node::Split(Box::new(Split {
                    line: *line.or_insert_with(|| names.line()),
                    direction: match split.direction {
                        wire::Direction::Across => Direction::Across,
                        wire::Direction::Down => Direction::Down,
                    },
                    share: Share::of_millionths(split.share),
                    first: self.read(split.first, names),
                    second: self.read(split.second, names),
                }))
            }
        }
    }

    /// Draws its layout as it is now, with the sessions that it has but for those that are `ending`. Returns the ones that
    /// have no tab any more.
    pub fn draw(
        &mut self,
        kept: &Kept,
        ending: &BTreeSet<SessionId>,
        names: &mut Names,
    ) -> Vec<SessionId> {
        if self.is_loading(kept) {
            return Vec::new();
        }
        let mut layout = self.base(kept, names);
        layout.settle(&self.settled());
        for edit in &self.edits {
            layout.apply(edit);
        }
        if let Some((line, share)) = self.line {
            layout.root.share(line, share);
        }
        let had: Vec<Tab> = self.panes.tabs().into_iter().cloned().collect();
        let is_there = |tab: &Tab| match tab {
            Tab::Session(id) => self.sessions.contains(id) && !ending.contains(id),
            Tab::Changes => true,
        };
        self.panes.draw(layout.root, is_there);
        if let Fronts::Remembered(fronts) = &self.fronts {
            for tab in &fronts.shown {
                self.panes.show(tab);
            }
            self.panes.go_to(&fronts.at);
        }
        let gone = had.into_iter().filter_map(|tab| match tab {
            Tab::Session(id) => Some(id),
            Tab::Changes => None,
        });
        gone.filter(|id| self.panes.holder_of(&Tab::Session(id.clone())).is_none())
            .collect()
    }

    /// Goes to `tab`, when a pane has it.
    pub fn go_to(&mut self, tab: &Tab) {
        self.fronts = Fronts::Mine;
        self.panes.go_to(tab);
    }

    pub fn enter(&mut self, pane: PaneId) {
        self.fronts = Fronts::Mine;
        self.panes.enter(pane);
    }

    /// What is in front, once I went to a tab of it.
    pub fn in_front(&self) -> Option<InFront> {
        if self.fronts != Fronts::Mine {
            return None;
        }
        Some(InFront {
            workspace: self.address.clone()?,
            at: self.panes.front()?.clone(),
            shown: self.panes.fronts(),
        })
    }

    /// Holds the line `line` where it gives this share.
    pub fn hold_the_line(&mut self, line: LineId, share: Share) {
        self.line = Some((line, share));
        self.panes.draw_the_line(line, share);
    }

    /// Lets go of the line that I hold, and says which one and where it was.
    pub fn let_go_of_the_line(&mut self) -> Option<(LineId, Share)> {
        self.line.take()
    }

    /// Changes its layout. Returns what to ask of the daemon, when it keeps it and nothing else is asked.
    #[must_use]
    pub fn edit(&mut self, edit: Edit, kept: &Kept) -> Option<LayoutRequest> {
        if self.of_the_daemon(kept).is_none() {
            self.own.settle(&self.settled());
            self.own.apply(&edit);
            return None;
        }
        self.edits.push_back(edit);
        match self.oldest_edit {
            OldestEdit::Asked => None,
            OldestEdit::NotAsked => self.next_request(kept),
        }
    }

    /// Asks for the oldest change that is not answered. One of a pane or a line that is gone is over.
    fn next_request(&mut self, kept: &Kept) -> Option<LayoutRequest> {
        let layout = self.of_the_daemon(kept)?;
        while let Some(edit) = self.edits.front() {
            if let Some(request) = self.request(edit, &layout) {
                self.oldest_edit = OldestEdit::Asked;
                return Some(request);
            }
            self.edits.pop_front();
        }
        None
    }

    fn request(&self, edit: &Edit, layout: &wire::WorkspaceLayout) -> Option<LayoutRequest> {
        let workspace = layout.workspace.clone();
        let sessions = self.settled();
        Some(match edit {
            Edit::Place { tab, at, .. } => LayoutRequest::Place(wire::PlaceTab {
                workspace,
                sessions,
                tab: kept_tab(tab),
                at: self.kept_place(at, layout)?,
            }),
            Edit::Close(tab) => LayoutRequest::Close(wire::CloseTab {
                workspace,
                sessions,
                tab: kept_tab(tab),
            }),
            Edit::Share { line, share } => {
                let mut splits = splits_of(&layout.root).into_iter();
                let named = |split: &&wire::Split| self.lines.get(&split.id) == Some(line);
                LayoutRequest::Share(wire::ShareSplit {
                    workspace,
                    split: splits.find(named)?.id,
                    share: share.millionths(),
                })
            }
        })
    }

    fn kept_place(&self, place: &Place, layout: &wire::WorkspaceLayout) -> Option<wire::TabPlace> {
        let kept = |pane: &PaneId| {
            let mut panes = layout.root.panes().into_iter();
            let it = panes.find(|it| self.names.get(&it.id) == Some(pane))?;
            Some(it.id)
        };
        Some(match place {
            Place::In { pane, before } => wire::TabPlace::In {
                pane: kept(pane)?,
                before: before.as_ref().map(kept_tab),
            },
            Place::Beside { pane, way } => wire::TabPlace::Beside {
                pane: kept(pane)?,
                way: kept_way(*way),
            },
            Place::BesideAll { way } => wire::TabPlace::BesideAll {
                way: kept_way(*way),
            },
        })
    }

    /// The stream says every change up to `revision` now.
    pub fn heard(&mut self, revision: Revision) {
        self.answered
            .take_if(|answered| answered.revision <= revision);
    }

    /// The daemon says anew what every layout is, as `run` has it at `revision`. What it answered later than that stays.
    /// Returns the sessions that ended since its answer, as [`dropped`] says, with `list` as what it says.
    pub fn heard_anew(
        &mut self,
        list: &wire::LayoutList,
        run: RunId,
        revision: Revision,
    ) -> BTreeSet<SessionId> {
        let is_over =
            |answered: &mut wire::LaidOut| answered.run != run || answered.revision <= revision;
        let over = self.answered.take_if(is_over);
        let of_this_run = over.filter(|answered| answered.run == run);
        of_this_run.map_or_else(BTreeSet::new, |answered| {
            let now = list.of(&answered.layout.workspace);
            now.map_or_else(BTreeSet::new, |now| dropped(&answered.layout, now))
        })
    }

    /// The sessions that ended, as `answer` says.
    pub fn ended_by(&self, answer: &wire::LaidOut, kept: &Kept) -> BTreeSet<SessionId> {
        let Kept::Daemon { list, run, .. } = kept else {
            return BTreeSet::new();
        };
        if *run != answer.run || is_said(answer, kept) {
            return BTreeSet::new();
        }
        let answered = self.answered.as_ref().map(|it| &it.layout);
        let before = answered.or(list.of(&answer.layout.workspace));
        before.map_or_else(BTreeSet::new, |before| dropped(before, &answer.layout))
    }

    /// The change that is asked came to `answer`. Returns the next one to ask for.
    #[must_use]
    pub fn answered(
        &mut self,
        answer: Option<wire::LaidOut>,
        kept: &Kept,
        names: &mut Names,
    ) -> Option<LayoutRequest> {
        if self.oldest_edit == OldestEdit::NotAsked {
            return None;
        }
        self.oldest_edit = OldestEdit::NotAsked;
        if let Some(answer) = answer {
            let edit = self.edits.front().cloned();
            if let Some(edit @ Edit::Place { tab, new, .. }) = &edit {
                let mut drawn = self.base(kept, names);
                drawn.settle(&self.settled());
                drawn.apply(edit);
                if drawn.root.has(new.pane) {
                    self.name_the_new(&answer.layout.root, &kept_tab(tab), *new);
                }
            }
            if !is_said(&answer, kept) {
                self.answered = Some(answer);
            }
        }
        self.edits.pop_front();
        self.next_request(kept)
    }

    /// The pane that the daemon made for `tab` is the one that is drawn as `new` already.
    fn name_the_new(&mut self, tree: &wire::PaneTree, tab: &wire::PaneTab, new: NewPane) {
        let wire::PaneTree::Split(split) = tree else {
            return;
        };
        for side in [&split.first, &split.second] {
            match side {
                wire::PaneTree::Pane(pane) if pane.tabs.contains(tab) => {
                    self.names.insert(pane.id, new.pane);
                    self.lines.insert(split.id, new.line);
                }
                wire::PaneTree::Pane(_) => {}
                wire::PaneTree::Split(_) => self.name_the_new(side, tab, new),
            }
        }
    }
}

/// Whether the stream says already what `answer` does.
fn is_said(answer: &wire::LaidOut, kept: &Kept) -> bool {
    matches!(kept, Kept::Daemon { run, revision, .. }
        if *run == answer.run && *revision >= answer.revision)
}

/// The sessions that `before` names or has closed and `after`, a later layout of the same run, does not. They ended: the
/// daemon lets go of a session for nothing else.
fn dropped(before: &wire::WorkspaceLayout, after: &wire::WorkspaceLayout) -> BTreeSet<SessionId> {
    let sessions = |layout: &wire::WorkspaceLayout| {
        let mut sessions = layout.closed.clone();
        let panes = layout.root.panes().into_iter();
        for tab in panes.flat_map(|pane| &pane.tabs) {
            if let wire::PaneTab::Session { id } = tab {
                sessions.insert(id.clone());
            }
        }
        sessions
    };
    &sessions(before) - &sessions(after)
}

/// The sessions that ended between two lists of the same run, each as [`dropped`] says. A layout that was removed with its
/// workspace says nothing of them.
pub(crate) fn ended_between(
    before: &wire::LayoutList,
    after: &wire::LayoutList,
) -> BTreeSet<SessionId> {
    let both = before.layouts.iter().filter_map(|layout| {
        let after = after.of(&layout.workspace)?;
        Some(dropped(layout, after))
    });
    both.flatten().collect()
}

fn splits_of(tree: &wire::PaneTree) -> Vec<&wire::Split> {
    match tree {
        wire::PaneTree::Pane(_) => Vec::new(),
        wire::PaneTree::Split(split) => {
            let mut splits = vec![&**split];
            splits.extend(splits_of(&split.first));
            splits.extend(splits_of(&split.second));
            splits
        }
    }
}

/// The tab that shows `tab`, unless a later komrade has it.
fn shown(tab: wire::PaneTab) -> Option<Tab> {
    match tab {
        wire::PaneTab::Session { id } => Some(Tab::Session(id)),
        wire::PaneTab::Changes => Some(Tab::Changes),
        wire::PaneTab::Unknown => None,
    }
}

fn kept_tab(tab: &Tab) -> wire::PaneTab {
    match tab {
        Tab::Session(id) => wire::PaneTab::Session { id: id.clone() },
        Tab::Changes => wire::PaneTab::Changes,
    }
}

fn kept_way(way: Way) -> wire::Way {
    match way {
        Way::Left => wire::Way::Left,
        Way::Right => wire::Way::Right,
        Way::Up => wire::Way::Up,
        Way::Down => wire::Way::Down,
    }
}
