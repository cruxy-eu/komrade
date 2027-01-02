//! The tabs of the main area: those of each workspace that I opened, in one [pane](crate::PaneId) until I split it, and
//! which one each pane shows.
//!
//! A session has a tab until I close it, which ends one that komrade started, and Changes has one once I ask for it. What a tab shows is a feature's: here
//! are its name and its place alone.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use chrono::TimeDelta;
use komrade_control_api::StreamMessage;
use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_workspaces_api::LaidOut;

use crate::layout::{
    ComesTo, Edit, InFront, Kept, Laid, LayoutMessage, LayoutRequest, Starting, ended_between,
};
use crate::names::RowId;
use crate::panes::{
    LandsAt, LineId, LineView, Names, PaneId, PanePlace, Panes, Place, Pointer, Room, Share,
    TabPlace, Way,
};
use crate::shell::{SelectedBy, Timestamp};

impl OpenWorkspace {
    /// Whether it has what `tab` shows. A session that is `ending` it has no more.
    fn has(&self, tab: &Tab, ending: &BTreeSet<SessionId>) -> bool {
        match tab {
            Tab::Session(id) => !ending.contains(id) && self.sessions.iter().any(|it| it.id == *id),
            Tab::Changes => self.has_changes,
        }
    }
}

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tab {
    /// The terminal of this session.
    Session(SessionId),
    /// What the workspace changes.
    Changes,
}

/// What the main area is about: the selected tile of the list, with what there is to open of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWorkspace {
    /// The row that names it.
    pub row: RowId,
    /// Under which the daemon keeps how its tabs are laid out. A pull request alone and a session in no workspace have
    /// none.
    pub address: Option<WorkspaceAddress>,
    pub name: String,
    pub kind: WorkspaceKind,
    /// Its sessions, in the order of its card.
    pub sessions: Vec<SessionName>,
    /// Whether it names a branch, so that Changes has something to say.
    pub has_changes: bool,
    /// The directory that a session of it starts in, when this machine has one.
    pub directory: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceKind {
    Workspace,
    /// A pull request that no workspace has: no session starts there.
    PullRequestAlone,
}

/// A session, as its tab is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionName {
    pub id: SessionId,
    pub name: String,
    pub started_by: StartedBy,
}

/// Who started a session, as far as the daemon says it. That decides what closing its tab does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartedBy {
    /// It is one of komrade's own, which ends with its tab.
    Komrade,
    /// Nothing says that it is, so it is never ended with its tab.
    NotKnown,
}

/// What ends with a session, as the daemon says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndsWithIt {
    /// No more than a prompt.
    Nothing,
    /// An agent or another command.
    AProgram,
    /// The daemon did not say it.
    NotKnown,
}

/// What names one session that I asked for, until it is answered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartId(u64);

/// What a session that I start from its workspace runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewSession {
    /// Claude, in my shell, with the model that it takes by itself. It waits for my prompt.
    Claude,
    /// My shell alone.
    Shell,
}

/// A session to start in a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStart {
    pub id: StartId,
    pub runs: NewSession,
    /// What the workspace is called.
    pub workspace: String,
    pub directory: String,
}

/// Why something that I asked of a session did not come true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It was not done.
    NotDone { reason: String },
    /// No answer came, so it may be done, or be done still.
    NotKnown { reason: String },
}

/// What came of a session that I started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartAnswer {
    Started(SessionId),
    /// The session is there with my shell in it, and its agent did not start.
    WithoutItsAgent {
        session: SessionId,
        reason: String,
    },
    Failed(Failure),
}

/// Something I did with the tabs of the open workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabCommand {
    /// Go to this tab, which is made when it is not there.
    GoTo(Tab),
    /// Go to the tab at this place in the pane I am in, counted from one.
    GoToPlace(usize),
    /// Go to the tab after the one in front in the pane I am in, and after the last one to the first.
    Next,
    Previous,
    /// Go to the pane that way, when there is one.
    Go(Way),
    /// Move the tab in front that way: to the pane there, or into a new one when there is none and one fits.
    Move(Way),
    /// Go to this pane.
    EnterPane(PaneId),
    /// Go to the tab in front.
    Enter,
    /// Go to the session in front, or to the first one of the workspace.
    GoToSession,
    /// Close the tab in front. A session that komrade started ends with it.
    CloseFront,
    /// Close this tab.
    Close(Tab),
    /// Put the keys in the list, and show it.
    GoToTheList,
    /// Open the session in front in my terminal, or the first one of the workspace.
    OpenInMyTerminal,
    /// Start a session in the workspace, unless one that I asked for there is not answered yet. It comes to the front
    /// with the keys, unless I went elsewhere or typed meanwhile.
    Start(NewSession),
    /// The same with a plain shell, in a new pane at the right of the one I am in. With no tab in that, it comes there.
    StartShellBeside,
}

impl TabCommand {
    /// Whether it is about the tabs and the panes that are in sight. The others go to a tab, or are about none.
    pub(crate) fn is_about_what_is_in_sight(&self) -> bool {
        match self {
            Self::GoToPlace(_)
            | Self::Next
            | Self::Previous
            | Self::Go(_)
            | Self::Move(_)
            | Self::EnterPane(_)
            | Self::CloseFront
            | Self::Close(_)
            | Self::StartShellBeside => true,
            Self::GoTo(_)
            | Self::Enter
            | Self::GoToSession
            | Self::GoToTheList
            | Self::OpenInMyTerminal
            | Self::Start(_) => false,
        }
    }
}

/// What I do with the mouse held down on a tab, or on the line between two panes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragCommand {
    /// Hold this tab of the workspace at `row` at `at`, over the tabs that are drawn at `tabs`. It does nothing once
    /// another workspace is open.
    Tab {
        row: RowId,
        tab: Tab,
        at: Pointer,
        tabs: Vec<TabPlace>,
    },
    /// Let the tab or the line that I hold land where it is.
    Drop,
    /// Let go of it, and leave it where it was.
    LetGo,
    /// Hold this line at `at`.
    Line { line: LineId, at: Pointer },
    /// Make two halves of what is on both sides of this line.
    Halve(LineId),
}

/// What happened to the tabs that the features they show care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabsEvent {
    /// Other tabs are in sight, of the workspace that `row` names, or I am at another one of them.
    InSight {
        row: Option<RowId>,
        /// The one that each pane shows, from the top left on.
        tabs: Vec<Tab>,
        /// The one in front in the pane I am in.
        at: Option<Tab>,
        /// Those that I opened: I went to it, or closed the one before it. One that came in sight with its workspace,
        /// because I moved the one before it, because that is gone, or because the window got larger is not.
        opened: Vec<Tab>,
    },
    /// The tab of this session was closed, or no workspace has the session any more.
    SessionLeft(SessionId),
    /// The keys went from the list to the main area.
    KeysTaken,
    /// I want this session in my terminal.
    TerminalAsked(SessionName),
    /// I want this session.
    StartAsked(SessionStart),
    /// I closed the tab of this session. What ends with it is asked first, and the tab stays until that is answered.
    CloseAsked(SessionName),
    /// I want this session to end, and what runs in it to stop.
    EndAsked(SessionName),
    /// I changed how the tabs of a workspace are laid out. No other change of it is asked before this one is answered.
    LayoutAsked(LayoutRequest),
}

/// The panes with their tabs as the window shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabsView<'a> {
    /// What the main area is about, or none while nothing is selected.
    pub open: Option<&'a OpenWorkspace>,
    /// From the top left on. There is always one, which has no tab when none is open.
    pub panes: Vec<PaneView<'a>>,
    /// The lines between two of them.
    pub lines: Vec<LineView>,
    /// The tab that I am dragging.
    pub dragged: Option<DraggedTab<'a>>,
    /// The sessions of the workspace that have none, in the order of its card, but for those that I am ending.
    pub without_a_tab: Vec<&'a SessionName>,
    /// Whether a session can start in the workspace now: not while one that I asked for there is not answered.
    pub can_start_a_session: bool,
    pub loading: Loading,
}

/// Whether the main area waits for the daemon to say how the tabs of the workspace are laid out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Loading {
    #[default]
    Done,
    /// It does, and says nothing of it yet: it is mostly over before anybody could read it.
    Quietly,
    /// It says so.
    Aloud,
}

impl<'a> TabsView<'a> {
    /// The pane that I am in.
    pub fn mine(&self) -> Option<&PaneView<'a>> {
        self.panes.iter().find(|pane| pane.is_mine)
    }

    /// The tab in front in the pane that I am in.
    pub fn front(&self) -> Option<&'a Tab> {
        self.mine()?.front().map(|it| it.tab)
    }

    /// Whether the main area is about a workspace, and not about a pull request alone.
    pub fn is_of_a_workspace(&self) -> bool {
        let open = self.open;
        self.loading == Loading::Done
            && open.is_some_and(|open| open.kind == WorkspaceKind::Workspace)
    }

    pub fn has_changes(&self) -> bool {
        self.loading == Loading::Done && self.open.is_some_and(|open| open.has_changes)
    }
}

/// A tab that I hold with the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DraggedTab<'a> {
    pub tab: &'a Tab,
    pub name: &'a str,
    pub at: Pointer,
    /// Where it lands when I let go of it, unless that changes nothing.
    pub lands_at: Option<LandsAt>,
}

/// One pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneView<'a> {
    pub id: PaneId,
    pub tabs: Vec<TabView<'a>>,
    /// Whether I am in it: what I do with a tab is about the one in front here.
    pub is_mine: bool,
    pub place: PanePlace,
}

impl<'a> PaneView<'a> {
    /// The tab that it shows.
    pub fn front(&self) -> Option<&TabView<'a>> {
        self.tabs.iter().find(|it| it.in_front)
    }
}

/// One tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabView<'a> {
    pub tab: &'a Tab,
    pub name: &'a str,
    pub in_front: bool,
}

/// What the tab of Changes is called.
const CHANGES: &str = "Changes";

/// Where the keys go after the tabs changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeysGo {
    /// They stay where they are.
    Nowhere,
    /// To the tab in front.
    ToTheTab,
    /// To the list, when they were in the main area.
    ToTheList,
}

/// What comes to the front with the keys as soon as it can.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Coming {
    /// A session that I started, and the daemon did not answer yet.
    Asked(StartId),
    /// The same, which comes once the open workspace has it.
    Started(SessionId),
    /// The tab that I went to before the daemon said how those of the workspace at `row` are laid out.
    Chosen { row: RowId, tab: Tab },
}

/// What is in sight: the row of the open workspace, the tab that each pane shows, and the one I am at.
type InSight = (Option<RowId>, Vec<Tab>, Option<Tab>);

/// The tabs of every workspace that I opened in this window. They are kept for as long as it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AllTabs {
    open: Option<OpenWorkspace>,
    of: BTreeMap<RowId, Laid>,
    kept: Kept,
    names: Names,
    /// What was in front in the workspaces that I did not open yet in this window.
    remembered: BTreeMap<WorkspaceAddress, InFront>,
    /// How large the main area is.
    room: Room,
    /// The row that each session is at.
    sessions_at: BTreeMap<SessionId, RowId>,
    /// The sessions that I chose to end, which have no tab. One that ended stays here: no other session has its ID.
    ending: BTreeSet<SessionId>,
    /// Those of them of which the daemon says that they ended, whoever ended them. The rows may have them still.
    ended: BTreeSet<SessionId>,
    /// The sessions whose tab I closed while it is not known yet what would end with them.
    closing: BTreeMap<SessionId, Closing>,
    /// None once I did something else: what I went to stays in front.
    coming: Option<Coming>,
    last_start: StartId,
    dragged: Option<Dragged>,
}

/// A tab that I closed at `at`, until the answer comes to what ends with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Closing {
    at: Timestamp,
    stands: ClosingStands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClosingStands {
    Waits,
    /// I typed or went to another tab since, so the tab stays. It is kept until its answer came: that is no answer to a
    /// later close, which may have more to lose.
    Dropped,
}

/// Whether what the daemon says of a session holds still, whose tab I closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Holds,
    /// Something may have started since.
    MayBeOld,
}

/// The tab of the open workspace that I hold, where the mouse is, and where the tabs are drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dragged {
    tab: Tab,
    at: Pointer,
    tabs: Vec<TabPlace>,
}

impl Default for AllTabs {
    fn default() -> Self {
        Self {
            open: None,
            of: BTreeMap::new(),
            kept: Kept::default(),
            names: Names::default(),
            remembered: BTreeMap::new(),
            room: Room::UNTIL_TOLD,
            sessions_at: BTreeMap::new(),
            ending: BTreeSet::new(),
            ended: BTreeSet::new(),
            closing: BTreeMap::new(),
            coming: None,
            last_start: StartId::default(),
            dragged: None,
        }
    }
}

impl AllTabs {
    /// `fronts` are as they were when the window was closed.
    pub fn remember(&mut self, fronts: Vec<InFront>) {
        let fronts = fronts.into_iter();
        self.remembered = fronts.map(|it| (it.workspace.clone(), it)).collect();
    }

    /// The main area is about `open` from now on, or about nothing, and each session is at the row that `sessions_at`
    /// says. The tabs of every workspace go by that, also of the ones that are not open.
    pub fn open(
        &mut self,
        open: Option<OpenWorkspace>,
        sessions_at: BTreeMap<SessionId, RowId>,
    ) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        if open.as_ref().map(|it| &it.row) != before.0.as_ref() {
            self.dragged = None;
            self.drop_what_closes();
            if let Some(laid) = self.shown_mut() {
                laid.let_go_of_the_line();
            }
            self.coming
                .take_if(|coming| matches!(coming, Coming::Chosen { .. }));
        }
        self.open = open;
        let were_at = std::mem::replace(&mut self.sessions_at, sessions_at);
        let left = were_at
            .into_keys()
            .filter(|id| !self.sessions_at.contains_key(id));
        let mut events: Vec<TabsEvent> = left.map(TabsEvent::SessionLeft).collect();
        if let Some(open) = &self.open
            && !self.of.contains_key(&open.row)
        {
            let has_changes_alone =
                open.kind == WorkspaceKind::PullRequestAlone && open.has_changes;
            let tabs = has_changes_alone.then_some(Tab::Changes).into_iter();
            let address = open.address.clone();
            let remembered = address.as_ref().and_then(|it| self.remembered.remove(it));
            let laid = Laid::new(address, tabs.collect(), remembered, &mut self.names);
            self.of.insert(open.row.clone(), laid);
        }
        self.follow_the_sessions();
        let asked = self.follow_the_address();
        self.draw_every_one(&mut events);
        events.extend(asked);
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// The main area is `room` large from now on, which may fold its panes or bring them back.
    pub fn resize(&mut self, room: Room) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        self.room = room;
        let mut events = Vec::new();
        // I stay at the tab where I was.
        self.say_what_is_in_sight(before, SelectedBy::Itself, &mut events);
        (events, KeysGo::Nowhere)
    }

    /// The daemon says how the tabs of the workspaces are laid out.
    pub fn hear(&mut self, message: LayoutMessage) -> (Vec<TabsEvent>, KeysGo) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                let (list, run, revision) = (snapshot.state, snapshot.run, snapshot.revision);
                let mut ended = match &self.kept {
                    Kept::Daemon {
                        list: before,
                        run: run_before,
                        ..
                    } if *run_before == run => ended_between(before, &list),
                    _ => BTreeSet::new(),
                };
                for laid in self.of.values_mut() {
                    ended.extend(laid.heard_anew(&list, run, revision));
                }
                self.they_ended(ended);
                self.kept = Kept::Daemon {
                    list,
                    run,
                    revision,
                };
            }
            StreamMessage::Change(change) => {
                let Kept::Daemon { list, revision, .. } = &mut self.kept else {
                    return (Vec::new(), KeysGo::Nowhere);
                };
                if change.revision <= *revision {
                    return (Vec::new(), KeysGo::Nowhere);
                }
                *revision = change.revision;
                for laid in self.of.values_mut() {
                    laid.heard(change.revision);
                }
                let before = list.clone();
                list.apply(change.change);
                let ended = ended_between(&before, list);
                self.they_ended(ended);
            }
        }
        self.draw_what_changed()
    }

    /// The daemon keeps no layouts: every window has its own.
    pub fn has_its_own(&mut self) -> (Vec<TabsEvent>, KeysGo) {
        if self.kept != Kept::Loading {
            return (Vec::new(), KeysGo::Nowhere);
        }
        self.kept = Kept::Nowhere;
        self.draw_what_changed()
    }

    /// What I changed last in the layout of `workspace` made it `answer`, or was not done.
    pub fn layout_answered(
        &mut self,
        workspace: &WorkspaceAddress,
        answer: Option<LaidOut>,
    ) -> (Vec<TabsEvent>, KeysGo) {
        let (mut asked, mut ended) = (Vec::new(), BTreeSet::new());
        for laid in self
            .of
            .values_mut()
            .filter(|it| it.address() == Some(workspace))
        {
            if let Some(answer) = &answer {
                ended.extend(laid.ended_by(answer, &self.kept));
            }
            let next = laid.answered(answer.clone(), &self.kept, &mut self.names);
            asked.extend(next.map(TabsEvent::LayoutAsked));
        }
        self.they_ended(ended);
        let (mut events, keys) = self.draw_what_changed();
        events.extend(asked);
        (events, keys)
    }

    fn they_ended(&mut self, sessions: BTreeSet<SessionId>) {
        self.ending.extend(sessions.iter().cloned());
        self.ended.extend(sessions);
    }

    /// The open workspace has the address that it is said to have: a worktree that I adopt is a workspace from then on,
    /// whose layout the daemon keeps. Until that said one, it stays drawn as it is. Returns what to ask of the daemon.
    fn follow_the_address(&mut self) -> Option<TabsEvent> {
        let open = self.open.as_ref()?;
        let laid = self.of.get_mut(&open.row)?;
        let is_adopted = laid.address().is_none() && open.address.is_some();
        if laid.address() == open.address.as_ref() || (is_adopted && self.kept == Kept::Loading) {
            return None;
        }
        let ending = &self.ending;
        let is_there = |tab: &Tab| open.has(tab, ending);
        let address = open.address.clone();
        let asked = laid.moves_to(address, is_there, &self.kept, &mut self.names);
        asked.map(TabsEvent::LayoutAsked)
    }

    fn draw_what_changed(&mut self) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        let asked = self.follow_the_address();
        let mut events = Vec::new();
        self.draw_every_one(&mut events);
        events.extend(asked);
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// Goes by the sessions that each workspace has now.
    fn follow_the_sessions(&mut self) {
        for (row, laid) in &mut self.of {
            // The open one has its sessions in the order of its card.
            let open = self.open.as_ref().filter(|open| open.row == *row);
            let sessions: Vec<SessionId> = match open {
                Some(open) => open.sessions.iter().map(|it| it.id.clone()).collect(),
                None => {
                    let at = self.sessions_at.iter().filter(|(_, at)| *at == row);
                    at.map(|(id, _)| id.clone()).collect()
                }
            };
            laid.has_sessions(&sessions);
        }
    }

    /// Draws the panes of every workspace as they are now, and says which sessions have no tab any more.
    fn draw_every_one(&mut self, events: &mut Vec<TabsEvent>) {
        for (row, laid) in &mut self.of {
            let gone = laid.draw(&self.kept, &self.ending, &mut self.names);
            // One that went to another workspace has its tab there.
            let gone = gone
                .into_iter()
                .filter(|id| self.sessions_at.get(id) == Some(row));
            events.extend(gone.map(TabsEvent::SessionLeft));
        }
    }

    /// Changes the layout of the workspace at `row`, which is drawn so at once.
    fn edit(&mut self, row: &RowId, edit: Edit, events: &mut Vec<TabsEvent>) {
        let Some(laid) = self.of.get_mut(row) else {
            return;
        };
        let asked = laid.edit(edit, &self.kept);
        self.draw_every_one(events);
        events.extend(asked.map(TabsEvent::LayoutAsked));
    }

    /// The same of the open workspace.
    fn edit_the_open(&mut self, edit: Edit, events: &mut Vec<TabsEvent>) {
        if let Some(row) = self.open.as_ref().map(|open| open.row.clone()) {
            self.edit(&row, edit, events);
        }
    }

    /// Puts `tab` of the open workspace at `at`, and goes to it.
    fn place(&mut self, tab: Tab, at: Place, events: &mut Vec<TabsEvent>) {
        let edit = Edit::Place {
            tab: tab.clone(),
            at,
            new: self.names.new_pane(),
        };
        self.edit_the_open(edit, events);
        if let Some(laid) = self.shown_mut() {
            laid.go_to(&tab);
        }
    }

    /// Goes to `tab`, which the open workspace has. One without a tab gets one in the pane I am in.
    fn go_to(&mut self, tab: Tab, events: &mut Vec<TabsEvent>) {
        let Some(laid) = self.shown_mut() else {
            return;
        };
        let pane = laid.panes().at();
        match laid.panes().holder_of(&tab) {
            Some(_) => laid.go_to(&tab),
            None => self.place(tab, Place::In { pane, before: None }, events),
        }
    }

    /// Brings what comes to the front when the open workspace has it and its tabs are laid out. Says what is in sight when that is
    /// something else than `before`.
    fn show_what_comes(&mut self, before: InSight, events: &mut Vec<TabsEvent>) -> KeysGo {
        let came = match &self.coming {
            Some(Coming::Started(session)) => Some(Tab::Session(session.clone())),
            Some(Coming::Chosen { tab, .. }) => Some(tab.clone()),
            Some(Coming::Asked(_)) | None => None,
        };
        let came = came.filter(|tab| self.is_there(tab) && !self.is_loading());
        if let Some(tab) = came {
            self.coming = None;
            self.go_to(tab, events);
            self.say_what_is_in_sight(before, SelectedBy::Me, events);
            return KeysGo::ToTheTab;
        }
        let (row, _, at) = &before;
        let is_elsewhere = {
            let (row_now, _, at_now) = self.in_sight();
            (row_now, at_now) != (row.clone(), at.clone())
        };
        self.say_what_is_in_sight(before, SelectedBy::Itself, events);
        // What I type is never meant for a tab that came there by itself.
        match is_elsewhere {
            true => KeysGo::ToTheList,
            false => KeysGo::Nowhere,
        }
    }

    /// I went somewhere else, or typed: a session that I started before has a tab, and stays behind.
    pub fn stay_here(&mut self) {
        self.coming = None;
    }

    /// `session` started because I asked for it, and comes to the front once the open workspace has it.
    pub fn comes(&mut self, session: SessionId) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        self.coming = Some(Coming::Started(session));
        let mut events = Vec::new();
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// What I asked for with `start` is `session`, or did not start. It has its tab where I asked for it, also when I
    /// went elsewhere meanwhile.
    pub fn start_answered(
        &mut self,
        start: StartId,
        session: Option<SessionId>,
    ) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        let mut events = Vec::new();
        let is_it = |laid: &&mut Laid| laid.starting.as_ref().is_some_and(|it| it.id == start);
        let to = self
            .of
            .values_mut()
            .find(is_it)
            .and_then(|laid| laid.starting.take());
        let is_coming = self
            .coming
            .take_if(|it| *it == Coming::Asked(start))
            .is_some();
        if let (Some(Starting { row, to, .. }), Some(session)) = (to, &session)
            && let Some(laid) = self.of.get(&row)
        {
            let tab = Tab::Session(session.clone());
            let edit = Edit::Place {
                at: place_of(laid.panes(), &tab, to, self.room),
                tab,
                new: self.names.new_pane(),
            };
            self.edit(&row, edit, &mut events);
        } else {
            self.draw_every_one(&mut events);
        }
        self.coming = match (is_coming, session) {
            (true, Some(session)) => Some(Coming::Started(session)),
            _ => self.coming.take(),
        };
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// Takes the tab of `session` away, and asks to end it. It keeps its place until it ended.
    pub fn end(&mut self, session: &SessionId) -> (Vec<TabsEvent>, KeysGo) {
        match self.named(session) {
            Some(named) => self.end_wherever_it_is(named),
            None => (Vec::new(), KeysGo::Nowhere),
        }
    }

    /// The same, also when I went to another workspace since. The keys stay there then.
    pub fn end_wherever_it_is(&mut self, session: SessionName) -> (Vec<TabsEvent>, KeysGo) {
        let is_open = self.named(&session.id).is_some();
        self.stay_here();
        let before = self.in_sight();
        let mut events = Vec::new();
        self.ending.insert(session.id.clone());
        self.draw_every_one(&mut events);
        self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
        events.push(TabsEvent::EndAsked(session));
        let keys = match is_open {
            true => self.to_what_is_left(),
            false => KeysGo::Nowhere,
        };
        (events, keys)
    }

    /// The tab of `session` is no longer being closed: says how good an answer is that comes at `now` and holds for
    /// `holds_for`. None when the tab is not to close, or the session is gone.
    pub fn take_closing(
        &mut self,
        session: &SessionId,
        now: Timestamp,
        holds_for: TimeDelta,
    ) -> Option<Answer> {
        let closing = self.closing.remove(session)?;
        if !self.has_session(session) || self.ending.contains(session) {
            return None;
        }
        match closing.stands {
            ClosingStands::Dropped => None,
            ClosingStands::Waits if now - closing.at <= holds_for => Some(Answer::Holds),
            ClosingStands::Waits => Some(Answer::MayBeOld),
        }
    }

    /// I went on, so no tab closes that I closed before.
    pub fn drop_what_closes(&mut self) {
        for closing in self.closing.values_mut() {
            closing.stands = ClosingStands::Dropped;
        }
    }

    /// Where the keys go once I took a tab away.
    fn to_what_is_left(&self) -> KeysGo {
        match self.front() {
            Some(_) => KeysGo::ToTheTab,
            None => KeysGo::ToTheList,
        }
    }

    /// `session` did not end: it has its tab again, where it was.
    pub fn did_not_end(&mut self, session: &SessionId) -> (Vec<TabsEvent>, KeysGo) {
        if !self.ended.contains(session) {
            self.ending.remove(session);
        }
        self.draw_what_changed()
    }

    /// Whether the workspace of `start`, which is not answered, has a session that it had not when I asked for that.
    pub fn has_another_session_since(&self, start: StartId) -> bool {
        let mut starting = self.of.values().filter_map(|laid| laid.starting.as_ref());
        starting
            .find(|it| it.id == start)
            .is_some_and(|it| !self.sessions_of(&it.row).is_subset(&it.beside))
    }

    pub fn has_session(&self, id: &SessionId) -> bool {
        self.sessions_at.contains_key(id)
    }

    fn sessions_of(&self, row: &RowId) -> BTreeSet<SessionId> {
        let at = self.sessions_at.iter().filter(|(_, at)| *at == row);
        at.map(|(id, _)| id.clone()).collect()
    }

    fn can_start_a_session(&self) -> bool {
        self.open.as_ref().is_some_and(|open| {
            open.kind == WorkspaceKind::Workspace && open.directory.is_some() && !self.is_loading()
        }) && self.shown().is_some_and(|laid| laid.starting.is_none())
    }

    /// Whether the open workspace waits for the daemon to say how its tabs are laid out.
    pub fn is_loading(&self) -> bool {
        self.shown().is_some_and(|laid| laid.is_loading(&self.kept))
    }

    /// What is in front in the open workspace, once I went to a tab of it.
    pub fn is_in_front(&self) -> Option<InFront> {
        self.shown()?.in_front()
    }

    /// Whether a pane does not fit at the right of the one I am in, which has a tab.
    pub fn lacks_room_beside(&self) -> bool {
        self.panes().is_some_and(|panes| {
            panes.front().is_some() && !panes.has_room_in(panes.at(), Way::Right, self.room)
        })
    }

    fn start(&mut self, runs: NewSession, to: ComesTo) -> Option<TabsEvent> {
        let open = self.open.as_ref()?;
        let id = StartId(self.last_start.0 + 1);
        let start = SessionStart {
            id,
            runs,
            workspace: open.name.clone(),
            directory: open.directory.clone()?,
        };
        let row = open.row.clone();
        let beside = self.sessions_of(&row);
        self.shown_mut()?.starting = Some(Starting {
            id,
            row,
            beside,
            to,
        });
        self.last_start = id;
        self.coming = Some(Coming::Asked(id));
        Some(TabsEvent::StartAsked(start))
    }

    /// The session `id` of the open workspace, with its name.
    pub fn named(&self, id: &SessionId) -> Option<SessionName> {
        let mut sessions = self.open.as_ref()?.sessions.iter();
        sessions.find(|it| it.id == *id).cloned()
    }

    fn is_there(&self, tab: &Tab) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|open| open.has(tab, &self.ending))
    }

    pub fn run(&mut self, command: TabCommand, now: Timestamp) -> (Vec<TabsEvent>, KeysGo) {
        let nothing = (Vec::new(), KeysGo::Nowhere);
        let needs_no_tab = matches!(
            command,
            TabCommand::GoToTheList | TabCommand::OpenInMyTerminal
        );
        if self.is_loading() && !needs_no_tab {
            // I come to it once its place is known.
            if let (TabCommand::GoTo(tab), Some(open)) = (command, &self.open)
                && self.is_there(&tab)
            {
                let row = open.row.clone();
                self.coming = Some(Coming::Chosen { row, tab });
            }
            return nothing;
        }
        let starts = match command {
            TabCommand::Start(runs) => Some(runs),
            TabCommand::StartShellBeside => Some(NewSession::Shell),
            _ => None,
        };
        // The one that I wait for still comes to the front.
        if starts.is_some() && !self.can_start_a_session() {
            return nothing;
        }
        let room = self.room;
        let has_no_pane_there = self.panes().is_some_and(|panes| match command {
            TabCommand::Go(way) => panes.neighbour(way, room).is_none(),
            TabCommand::Move(way) => panes.goes(way, room).is_none(),
            _ => false,
        });
        if has_no_pane_there {
            return nothing;
        }
        self.stay_here();
        let before = self.in_sight();
        let mut events = Vec::new();
        let first_session = self.session();
        let front = self.front().cloned();
        if starts.is_some() {
            self.drop_what_closes();
        }
        let Some(panes) = self.panes() else {
            // The list is there also when nothing is open.
            let keys = match command {
                TabCommand::GoToTheList => KeysGo::ToTheList,
                _ => KeysGo::Nowhere,
            };
            return (events, keys);
        };
        let at = panes.at();
        let goes_to = match command {
            TabCommand::GoTo(tab) => self.is_there(&tab).then_some(tab),
            TabCommand::GoToPlace(place) => {
                let place = place.checked_sub(1);
                let row = panes.row_of(at, room);
                place
                    .and_then(|place| row.get(place))
                    .map(|tab| (*tab).clone())
            }
            TabCommand::Next => panes.beside(1, room),
            TabCommand::Previous => panes.beside(-1, room),
            TabCommand::Enter => panes.front().cloned(),
            TabCommand::Go(way) => {
                let neighbour = panes.neighbour(way, room);
                neighbour.and_then(|pane| self.enter(pane))
            }
            TabCommand::EnterPane(pane) => self.enter(pane),
            // The keys stay where they are, which is that tab when they were in the main area.
            TabCommand::Move(way) => {
                if let (Some(tab), Some(place)) = (panes.front().cloned(), panes.goes(way, room)) {
                    self.place(tab, place, &mut events);
                }
                // I am at the tab that I moved, and did not go to the one that was behind it.
                self.say_what_is_in_sight(before, SelectedBy::Itself, &mut events);
                return (events, KeysGo::Nowhere);
            }
            TabCommand::GoToSession => first_session.map(Tab::Session),
            TabCommand::Close(_) | TabCommand::CloseFront => {
                let tab = match command {
                    TabCommand::Close(tab) => Some(tab),
                    _ => panes.front().cloned(),
                };
                let Some(tab) = tab.filter(|tab| panes.holder_of(tab).is_some()) else {
                    return (events, KeysGo::Nowhere);
                };
                let session = match &tab {
                    Tab::Session(id) => self.named(id),
                    Tab::Changes => None,
                };
                if let Some(session) = session {
                    match session.started_by {
                        StartedBy::Komrade => {
                            if let Entry::Vacant(closing) = self.closing.entry(session.id.clone()) {
                                let stands = ClosingStands::Waits;
                                closing.insert(Closing { at: now, stands });
                                events.push(TabsEvent::CloseAsked(session));
                            }
                            return (events, KeysGo::Nowhere);
                        }
                        StartedBy::NotKnown => {}
                    }
                }
                self.edit_the_open(Edit::Close(tab), &mut events);
                self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
                return (events, self.to_what_is_left());
            }
            TabCommand::OpenInMyTerminal => {
                let session = first_session.and_then(|id| self.named(&id));
                events.extend(session.map(TabsEvent::TerminalAsked));
                return (events, KeysGo::Nowhere);
            }
            TabCommand::GoToTheList => return (events, KeysGo::ToTheList),
            TabCommand::Start(runs) => {
                events.extend(self.start(runs, ComesTo::Into(at)));
                return (events, KeysGo::Nowhere);
            }
            TabCommand::StartShellBeside => {
                let to = match panes.front() {
                    Some(_) => ComesTo::RightOf(at),
                    None => ComesTo::Into(at),
                };
                events.extend(self.start(NewSession::Shell, to));
                return (events, KeysGo::Nowhere);
            }
        };
        let Some(tab) = goes_to else {
            return (events, KeysGo::Nowhere);
        };
        if front.as_ref() != Some(&tab) {
            self.drop_what_closes();
        }
        self.go_to(tab, &mut events);
        self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
        (events, KeysGo::ToTheTab)
    }

    /// Goes to `pane`, and says which tab it shows.
    fn enter(&mut self, pane: PaneId) -> Option<Tab> {
        let laid = self.shown_mut()?;
        laid.enter(pane);
        laid.panes().front().cloned()
    }

    pub fn drag(&mut self, command: DragCommand) -> (Vec<TabsEvent>, KeysGo) {
        let room = self.room;
        let mut events = Vec::new();
        match command {
            DragCommand::Tab { row, tab, at, tabs } => {
                if self.open.as_ref().is_some_and(|open| open.row == row) {
                    self.dragged = Some(Dragged { tab, at, tabs });
                }
            }
            DragCommand::LetGo => {
                self.dragged = None;
                if let Some(laid) = self.shown_mut() {
                    laid.let_go_of_the_line();
                }
                self.draw_every_one(&mut events);
            }
            DragCommand::Line { line, at } => {
                let share = self
                    .panes()
                    .and_then(|panes| panes.share_at(line, at, room));
                if let (Some(share), Some(laid)) = (share, self.shown_mut()) {
                    laid.hold_the_line(line, share);
                }
            }
            DragCommand::Halve(line) => {
                if let Some(laid) = self.shown_mut() {
                    laid.let_go_of_the_line();
                }
                let share = Share::HALF;
                self.edit_the_open(Edit::Share { line, share }, &mut events);
            }
            DragCommand::Drop => {
                let line = self.shown_mut().and_then(Laid::let_go_of_the_line);
                if let Some((line, share)) = line {
                    self.edit_the_open(Edit::Share { line, share }, &mut events);
                }
                let before = self.in_sight();
                let lands = self.dragged.take().and_then(|held| {
                    let panes = self.panes()?;
                    let place = panes.lands(&held.tab, held.at, &held.tabs, room)?;
                    Some((held.tab, place))
                });
                if let Some((tab, place)) = lands {
                    self.stay_here();
                    self.place(tab, place, &mut events);
                    self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
                    return (events, KeysGo::ToTheTab);
                }
            }
        }
        (events, KeysGo::Nowhere)
    }

    /// Says what is in sight when that is something else than `before`, and which of it `by` opened.
    fn say_what_is_in_sight(&self, before: InSight, by: SelectedBy, events: &mut Vec<TabsEvent>) {
        let now = self.in_sight();
        if now == before {
            return;
        }
        let (row, tabs, at) = now;
        let (row_before, in_sight_before, at_before) = before;
        // One that another tab leaves behind in another pane is in sight too, and I did not go there.
        let is_new = |tab: &&Tab| {
            row != row_before || !in_sight_before.contains(tab) || at.as_ref() != at_before.as_ref()
        };
        let opened = match by {
            SelectedBy::Me => at.iter().filter(is_new).cloned().collect(),
            SelectedBy::Itself => Vec::new(),
        };
        events.push(TabsEvent::InSight {
            row,
            tabs,
            at,
            opened,
        });
    }

    /// Says what is in sight once nothing covers the main area any more. `by` is who took away what did.
    pub fn uncovered(&self, by: SelectedBy) -> TabsEvent {
        let (row, tabs, at) = self.in_sight();
        TabsEvent::InSight {
            row,
            tabs,
            opened: match by {
                SelectedBy::Me => at.iter().cloned().collect(),
                SelectedBy::Itself => Vec::new(),
            },
            at,
        }
    }

    /// Says that a place covers the main area, so no tab is in sight.
    pub fn covered(&self) -> TabsEvent {
        TabsEvent::InSight {
            row: self.in_sight().0,
            tabs: Vec::new(),
            at: None,
            opened: Vec::new(),
        }
    }

    fn in_sight(&self) -> InSight {
        let row = self.open.as_ref().map(|open| open.row.clone());
        let tabs = self
            .panes()
            .map_or_else(Vec::new, |panes| panes.in_sight(self.room));
        (row, tabs, self.front().cloned())
    }

    /// The tab in front of the open workspace, in the pane I am in.
    pub fn front(&self) -> Option<&Tab> {
        self.panes()?.front()
    }

    fn shown(&self) -> Option<&Laid> {
        self.of.get(&self.open.as_ref()?.row)
    }

    fn shown_mut(&mut self) -> Option<&mut Laid> {
        self.of.get_mut(&self.open.as_ref()?.row)
    }

    /// The panes of the open workspace.
    fn panes(&self) -> Option<&Panes> {
        self.shown().map(Laid::panes)
    }

    /// The session in front, or one in another pane, or the first one of the open workspace.
    pub fn session(&self) -> Option<SessionId> {
        let (open, panes) = (self.open.as_ref()?, self.panes()?);
        let in_front = panes.front().cloned();
        let in_sight = in_front.into_iter().chain(panes.in_sight(self.room));
        let mut in_sight = in_sight.filter_map(|tab| match tab {
            Tab::Session(id) => Some(id),
            Tab::Changes => None,
        });
        in_sight.next().or_else(|| {
            let mut sessions = open.sessions.iter().map(|it| &it.id);
            sessions.find(|id| !self.ending.contains(id)).cloned()
        })
    }

    pub fn sessions_at(&self) -> &BTreeMap<SessionId, RowId> {
        &self.sessions_at
    }

    pub fn has_changes(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.has_changes) && !self.is_loading()
    }

    /// Whether the pane I am in has several tabs.
    pub fn has_several(&self) -> bool {
        self.panes()
            .is_some_and(|panes| panes.row_of(panes.at(), self.room).len() > 1)
    }

    /// Whether the tab in front can go that way.
    pub fn can_move(&self, way: Way) -> bool {
        self.panes()
            .is_some_and(|panes| panes.goes(way, self.room).is_some())
    }

    /// Whether there is a pane that way from the one I am in.
    pub fn can_go(&self, way: Way) -> bool {
        self.panes()
            .is_some_and(|panes| panes.neighbour(way, self.room).is_some())
    }

    /// The pane that I am in.
    pub fn pane(&self) -> Option<PaneId> {
        self.panes().map(Panes::at)
    }

    /// What is drawn. One that is loading says nothing of it.
    pub fn view(&self) -> TabsView<'_> {
        let (Some(open), Some(laid)) = (&self.open, self.shown()) else {
            let nothing = PaneView {
                id: PaneId::default(),
                tabs: Vec::new(),
                is_mine: true,
                place: self.room.place(),
            };
            return TabsView {
                open: None,
                panes: vec![nothing],
                lines: Vec::new(),
                dragged: None,
                without_a_tab: Vec::new(),
                can_start_a_session: false,
                loading: Loading::Done,
            };
        };
        let panes = laid.panes();
        let loading = match self.is_loading() {
            true => Loading::Quietly,
            false => Loading::Done,
        };
        let drawn = panes.laid_out(self.room);
        let pane = |(id, place): (PaneId, PanePlace)| {
            let front = panes.front_of(id);
            let tabs = panes.row_of(id, self.room).into_iter();
            let tab = |tab| TabView {
                tab,
                name: name_of(open, tab),
                in_front: front == Some(tab),
            };
            PaneView {
                id,
                tabs: tabs.map(tab).collect(),
                is_mine: id == panes.at(),
                place,
            }
        };
        let has_no_tab = |session: &&SessionName| {
            let tab = Tab::Session(session.id.clone());
            let is_expected =
                self.ending.contains(&session.id) || laid.may_be_the_started(&session.id);
            loading == Loading::Done && !is_expected && panes.holder_of(&tab).is_none()
        };
        TabsView {
            open: Some(open),
            panes: drawn.panes.into_iter().map(pane).collect(),
            lines: drawn.lines,
            dragged: self
                .dragged
                .as_ref()
                .filter(|it| panes.holder_of(&it.tab).is_some())
                .map(|it| DraggedTab {
                    tab: &it.tab,
                    name: name_of(open, &it.tab),
                    at: it.at,
                    lands_at: panes.lands_at(&it.tab, it.at, &it.tabs, self.room),
                }),
            without_a_tab: open.sessions.iter().filter(has_no_tab).collect(),
            can_start_a_session: self.can_start_a_session(),
            loading,
        }
    }
}

fn name_of<'a>(open: &'a OpenWorkspace, tab: &'a Tab) -> &'a str {
    match tab {
        Tab::Session(id) => {
            let mut sessions = open.sessions.iter();
            sessions
                .find(|it| it.id == *id)
                .map_or(id.as_str(), |it| it.name.as_str())
        }
        Tab::Changes => CHANGES,
    }
}

/// Where `tab` goes that is to come `to` there, as far as that is still possible.
fn place_of(panes: &Panes, tab: &Tab, to: ComesTo, room: Room) -> Place {
    match to {
        ComesTo::RightOf(pane) if panes.may_split(tab, pane, Way::Right, room) => Place::Beside {
            pane,
            way: Way::Right,
        },
        ComesTo::Into(pane) if panes.has(pane) => Place::In { pane, before: None },
        ComesTo::RightOf(_) | ComesTo::Into(_) => Place::In {
            pane: panes.at(),
            before: None,
        },
    }
}
