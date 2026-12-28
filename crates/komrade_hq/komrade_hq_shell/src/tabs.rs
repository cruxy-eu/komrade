//! The tabs of the main area: those of each workspace that I opened, in one [pane](crate::PaneId) until I split it, and
//! which one each pane shows.
//!
//! A session has a tab until I close it, and Changes has one once I ask for it. What a tab shows is a feature's: here
//! are its name and its place alone.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::SessionId;

use crate::names::RowId;
use crate::panes::{
    LandsAt, LineId, LineView, PaneId, PanePlace, Panes, Pointer, Room, TabPlace, Way,
};
use crate::shell::SelectedBy;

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
    /// Close the tab in front. Its session runs on.
    CloseFront,
    /// Close this tab.
    Close(Tab),
    /// Put the keys in the list, and show it.
    GoToTheList,
    /// Open the session in front in my terminal, or the first one of the workspace.
    OpenInMyTerminal,
    /// Start a session in the workspace, unless one that I asked for there is not answered yet. It comes to the front
    /// with the keys, unless I went elsewhere or typed in a session meanwhile.
    Start(NewSession),
    /// The same with a plain shell, in a new pane at the right of the one I am in. With no tab in that, it comes there.
    StartShellBeside,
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
    /// Let the tab that I hold land where it is.
    Drop,
    /// Let go of it, and leave it where it was.
    LetGo,
    /// Draw this line at `at`.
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
    /// I want this session to end, and what runs in it to stop.
    EndAsked(SessionName),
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
        open.is_some_and(|open| open.kind == WorkspaceKind::Workspace)
    }

    pub fn has_changes(&self) -> bool {
        self.open.is_some_and(|open| open.has_changes)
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

/// The session that I started and that comes to the front with the keys once its workspace has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Coming {
    session: Awaited,
    to: ComesTo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Awaited {
    /// The daemon did not answer yet.
    Asked(StartId),
    Started(SessionId),
}

/// Where that session comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComesTo {
    ThePaneIAmIn,
    /// Into a new pane at the right of this one. When that is gone or has no room any more, it comes to the one I am in.
    RightOf(PaneId),
}

/// What is in sight: the row of the open workspace, the tab that each pane shows, and the one I am at.
type InSight = (Option<RowId>, Vec<Tab>, Option<Tab>);

/// The tabs of every workspace that I opened in this window. They are kept for as long as it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AllTabs {
    open: Option<OpenWorkspace>,
    of: BTreeMap<RowId, Panes>,
    last_pane: PaneId,
    /// How large the main area is.
    room: Room,
    /// The row that each session is at.
    sessions_at: BTreeMap<SessionId, RowId>,
    /// The sessions whose tab I closed, wherever they are. Any other one has a tab. One that ended stays here: no other
    /// session has its ID, and one that is only missing for a moment is still closed when it is back.
    closed: BTreeSet<SessionId>,
    /// The sessions that I chose to end. One that ended stays here, as a closed one does.
    ending: BTreeSet<SessionId>,
    /// None once I did something else: what I went to stays in front.
    coming: Option<Coming>,
    last_start: StartId,
    /// The sessions that I asked for and that are not answered yet, by the row of their workspace.
    starting: BTreeMap<RowId, Starting>,
    dragged: Option<Dragged>,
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
            last_pane: PaneId::default(),
            room: Room::UNTIL_TOLD,
            sessions_at: BTreeMap::new(),
            closed: BTreeSet::new(),
            ending: BTreeSet::new(),
            coming: None,
            last_start: StartId::default(),
            starting: BTreeMap::new(),
            dragged: None,
        }
    }
}

/// A session that I asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Starting {
    id: StartId,
    /// The sessions that its workspace had then.
    beside: BTreeSet<SessionId>,
}

impl AllTabs {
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
            self.last_pane = self.last_pane.next();
            let panes = Panes::of(self.last_pane, tabs.collect());
            self.of.insert(open.row.clone(), panes);
        }
        self.follow_the_sessions();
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

    /// Goes by the sessions that each workspace has now.
    fn follow_the_sessions(&mut self) {
        for (row, panes) in &mut self.of {
            // The open one has its sessions in the order of its card.
            let open = self.open.as_ref().filter(|open| open.row == *row);
            let sessions: Vec<&SessionId> = match open {
                Some(open) => open.sessions.iter().map(|it| &it.id).collect(),
                None => {
                    let at = self.sessions_at.iter().filter(|(_, at)| *at == row);
                    at.map(|(id, _)| id).collect()
                }
            };
            panes.follow(&sessions, &self.closed);
        }
    }

    /// Brings the session that comes to the front when the open workspace has it. Says what is in sight when that is
    /// something else than `before`.
    fn show_what_comes(&mut self, before: InSight, events: &mut Vec<TabsEvent>) -> KeysGo {
        let came = match &self.coming {
            Some(Coming {
                session: Awaited::Started(session),
                to,
            }) => Some((session.clone(), *to)),
            Some(_) | None => None,
        };
        let is_there =
            |(session, _): &(SessionId, ComesTo)| self.is_there(&Tab::Session(session.clone()));
        if let Some((session, to)) = came.filter(is_there) {
            self.coming = None;
            self.bring(session, to);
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

    /// Brings the session that I started to the front, which the open workspace has.
    fn bring(&mut self, session: SessionId, to: ComesTo) {
        self.closed.remove(&session);
        let (room, new) = (self.room, self.last_pane.next());
        let Some((_, panes)) = self.shown_mut() else {
            return;
        };
        let tab = Tab::Session(session);
        let is_beside = match to {
            ComesTo::RightOf(pane) => panes.split_off(tab.clone(), pane, Way::Right, room, new),
            ComesTo::ThePaneIAmIn => false,
        };
        match is_beside {
            true => self.last_pane = new,
            false => panes.go_to(tab),
        }
    }

    /// I went somewhere else, or typed in the session in front: a session that I started before has a tab, and stays behind.
    pub fn stay_here(&mut self) {
        self.coming = None;
    }

    /// `session` started because I asked for it, and comes to the front once the open workspace has it.
    pub fn comes(&mut self, session: SessionId) -> (Vec<TabsEvent>, KeysGo) {
        self.comes_to(session, ComesTo::ThePaneIAmIn)
    }

    fn comes_to(&mut self, session: SessionId, to: ComesTo) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        let session = Awaited::Started(session);
        self.coming = Some(Coming { session, to });
        let mut events = Vec::new();
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// What I asked for with `start` is `session`, or did not start.
    pub fn start_answered(
        &mut self,
        start: StartId,
        session: Option<SessionId>,
    ) -> (Vec<TabsEvent>, KeysGo) {
        self.starting.retain(|_, it| it.id != start);
        let is_this_one = |it: &mut Coming| it.session == Awaited::Asked(start);
        let coming = self.coming.take_if(is_this_one);
        match (coming, session) {
            (Some(coming), Some(session)) => self.comes_to(session, coming.to),
            (Some(_), None) | (None, _) => (Vec::new(), KeysGo::Nowhere),
        }
    }

    /// Closes the tab of `session`, and asks to end it.
    pub fn end(&mut self, session: &SessionId) -> (Vec<TabsEvent>, KeysGo) {
        let Some(named) = self.named(session) else {
            return (Vec::new(), KeysGo::Nowhere);
        };
        let (mut events, keys) = self.run(TabCommand::Close(Tab::Session(session.clone())));
        self.ending.insert(session.clone());
        self.closed.insert(session.clone());
        events.push(TabsEvent::EndAsked(named));
        (events, keys)
    }

    /// `session` did not end: it has its tab again, behind the one in front.
    pub fn did_not_end(&mut self, session: &SessionId) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_sight();
        self.ending.remove(session);
        self.closed.remove(session);
        self.follow_the_sessions();
        let mut events = Vec::new();
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// Whether the workspace of `start`, which is not answered, has a session that it had not when I asked for that.
    pub fn has_another_session_since(&self, start: StartId) -> bool {
        let mut starting = self.starting.iter();
        starting
            .find(|(_, it)| it.id == start)
            .is_some_and(|(row, it)| !self.sessions_of(row).is_subset(&it.beside))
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
            open.kind == WorkspaceKind::Workspace
                && open.directory.is_some()
                && !self.starting.contains_key(&open.row)
        })
    }

    /// Whether a pane does not fit at the right of the one I am in, which has a tab.
    pub fn lacks_room_beside(&self) -> bool {
        self.shown().is_some_and(|(_, panes)| {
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
        self.starting.insert(row, Starting { id, beside });
        self.last_start = id;
        let session = Awaited::Asked(id);
        self.coming = Some(Coming { session, to });
        Some(TabsEvent::StartAsked(start))
    }

    /// The session `id` of the open workspace, with its name.
    pub fn named(&self, id: &SessionId) -> Option<SessionName> {
        let mut sessions = self.open.as_ref()?.sessions.iter();
        sessions.find(|it| it.id == *id).cloned()
    }

    fn is_there(&self, tab: &Tab) -> bool {
        self.open.as_ref().is_some_and(|open| match tab {
            Tab::Session(id) => {
                !self.ending.contains(id) && open.sessions.iter().any(|it| it.id == *id)
            }
            Tab::Changes => open.has_changes,
        })
    }

    /// Puts `tab` in front, which the open workspace has.
    fn go_to(&mut self, tab: Tab) {
        if let Tab::Session(id) = &tab {
            self.closed.remove(id);
        }
        if let Some((_, panes)) = self.shown_mut() {
            panes.go_to(tab);
        }
    }

    pub fn run(&mut self, command: TabCommand) -> (Vec<TabsEvent>, KeysGo) {
        let starts = match command {
            TabCommand::Start(runs) => Some(runs),
            TabCommand::StartShellBeside => Some(NewSession::Shell),
            _ => None,
        };
        // The one that I wait for still comes to the front.
        if starts.is_some() && !self.can_start_a_session() {
            return (Vec::new(), KeysGo::Nowhere);
        }
        let has_no_pane_there = self.shown().is_some_and(|(_, panes)| match command {
            TabCommand::Go(way) => panes.neighbour(way, self.room).is_none(),
            TabCommand::Move(way) => !panes.can_move(way, self.room),
            _ => false,
        });
        if has_no_pane_there {
            return (Vec::new(), KeysGo::Nowhere);
        }
        self.stay_here();
        let before = self.in_sight();
        let mut events = Vec::new();
        let first_session = self.session();
        let is_there = match &command {
            TabCommand::GoTo(tab) => self.is_there(tab),
            _ => false,
        };
        if let Some(runs) = starts {
            let beside = self.shown().filter(|(_, panes)| {
                command == TabCommand::StartShellBeside && panes.front().is_some()
            });
            let to = beside.map_or(ComesTo::ThePaneIAmIn, |(_, panes)| {
                ComesTo::RightOf(panes.at())
            });
            events.extend(self.start(runs, to));
            return (events, KeysGo::Nowhere);
        }
        let (room, new) = (self.room, self.last_pane.next());
        let Some((_, tabs)) = self.shown_mut() else {
            return (events, KeysGo::Nowhere);
        };
        let goes_to = match command {
            TabCommand::GoTo(tab) => is_there.then_some(tab),
            TabCommand::GoToPlace(place) => {
                let at = place.checked_sub(1);
                let row = tabs.row_of(tabs.at(), room);
                at.and_then(|at| row.get(at)).map(|tab| (*tab).clone())
            }
            TabCommand::Next => tabs.beside(1, room),
            TabCommand::Previous => tabs.beside(-1, room),
            TabCommand::Enter => tabs.front().cloned(),
            TabCommand::Go(way) => {
                let Some(pane) = tabs.neighbour(way, room) else {
                    return (events, KeysGo::Nowhere);
                };
                tabs.enter(pane);
                tabs.front().cloned()
            }
            TabCommand::EnterPane(pane) => {
                tabs.enter(pane);
                tabs.front().cloned()
            }
            // The keys stay where they are, which is that tab when they were in the main area.
            TabCommand::Move(way) => {
                tabs.move_the_front(way, room, new);
                self.last_pane = new;
                // I am at the tab that I moved, and did not go to the one that was behind it.
                self.say_what_is_in_sight(before, SelectedBy::Itself, &mut events);
                return (events, KeysGo::Nowhere);
            }
            TabCommand::GoToSession => first_session.map(Tab::Session),
            TabCommand::Close(_) | TabCommand::CloseFront => {
                let tab = match command {
                    TabCommand::Close(tab) => Some(tab),
                    _ => tabs.front().cloned(),
                };
                let Some(tab) = tab.filter(|tab| tabs.holder_of(tab).is_some()) else {
                    return (events, KeysGo::Nowhere);
                };
                tabs.remove(&tab);
                let keys = match tabs.front() {
                    Some(_) => KeysGo::ToTheTab,
                    None => KeysGo::ToTheList,
                };
                if let Tab::Session(id) = tab {
                    self.closed.insert(id.clone());
                    events.push(TabsEvent::SessionLeft(id));
                }
                self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
                return (events, keys);
            }
            TabCommand::OpenInMyTerminal => {
                let session = first_session.and_then(|id| self.named(&id));
                events.extend(session.map(TabsEvent::TerminalAsked));
                return (events, KeysGo::Nowhere);
            }
            TabCommand::GoToTheList => return (events, KeysGo::ToTheList),
            TabCommand::Start(_) | TabCommand::StartShellBeside => {
                return (events, KeysGo::Nowhere);
            }
        };
        let Some(tab) = goes_to else {
            return (events, KeysGo::Nowhere);
        };
        self.go_to(tab);
        self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
        (events, KeysGo::ToTheTab)
    }

    pub fn drag(&mut self, command: DragCommand) -> (Vec<TabsEvent>, KeysGo) {
        let nothing = (Vec::new(), KeysGo::Nowhere);
        let room = self.room;
        match command {
            DragCommand::Tab { row, tab, at, tabs } => {
                if self.open.as_ref().is_some_and(|open| open.row == row) {
                    self.dragged = Some(Dragged { tab, at, tabs });
                }
            }
            DragCommand::LetGo => self.dragged = None,
            DragCommand::Line { line, at } => {
                if let Some((_, panes)) = self.shown_mut() {
                    panes.drag_the_line(line, at, room);
                }
            }
            DragCommand::Halve(line) => {
                if let Some((_, panes)) = self.shown_mut() {
                    panes.halve(line, room);
                }
            }
            DragCommand::Drop => {
                let before = self.in_sight();
                let new = self.last_pane.next();
                let Some(Dragged { tab, at, tabs }) = self.dragged.take() else {
                    return nothing;
                };
                let panes = self.shown_mut().map(|(_, panes)| panes);
                if !panes.is_some_and(|panes| panes.land(tab, at, &tabs, room, new)) {
                    return nothing;
                }
                self.last_pane = new;
                self.stay_here();
                let mut events = Vec::new();
                self.say_what_is_in_sight(before, SelectedBy::Me, &mut events);
                return (events, KeysGo::ToTheTab);
            }
        }
        nothing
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

    fn in_sight(&self) -> InSight {
        let row = self.open.as_ref().map(|open| open.row.clone());
        let tabs = self
            .shown()
            .map_or_else(Vec::new, |(_, panes)| panes.in_sight(self.room));
        (row, tabs, self.front().cloned())
    }

    /// The tab in front of the open workspace, in the pane I am in.
    pub fn front(&self) -> Option<&Tab> {
        self.shown()?.1.front()
    }

    fn shown(&self) -> Option<(&OpenWorkspace, &Panes)> {
        let open = self.open.as_ref()?;
        Some((open, self.of.get(&open.row)?))
    }

    fn shown_mut(&mut self) -> Option<(&OpenWorkspace, &mut Panes)> {
        let open = self.open.as_ref()?;
        Some((open, self.of.get_mut(&open.row)?))
    }

    /// The session in front, or one in another pane, or the first one of the open workspace.
    pub fn session(&self) -> Option<SessionId> {
        let (open, panes) = self.shown()?;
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
        self.open.as_ref().is_some_and(|open| open.has_changes)
    }

    /// Whether the pane I am in has several tabs.
    pub fn has_several(&self) -> bool {
        self.shown()
            .is_some_and(|(_, panes)| panes.row_of(panes.at(), self.room).len() > 1)
    }

    /// Whether the tab in front can go that way.
    pub fn can_move(&self, way: Way) -> bool {
        self.shown()
            .is_some_and(|(_, panes)| panes.can_move(way, self.room))
    }

    /// Whether there is a pane that way from the one I am in.
    pub fn can_go(&self, way: Way) -> bool {
        self.shown()
            .is_some_and(|(_, panes)| panes.neighbour(way, self.room).is_some())
    }

    /// The pane that I am in.
    pub fn pane(&self) -> Option<PaneId> {
        self.shown().map(|(_, panes)| panes.at())
    }

    pub fn view(&self) -> TabsView<'_> {
        let Some((open, panes)) = self.shown() else {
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
            };
        };
        let laid = panes.laid_out(self.room);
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
            panes.holder_of(&tab).is_none() && !self.ending.contains(&session.id)
        };
        TabsView {
            open: Some(open),
            panes: laid.panes.into_iter().map(pane).collect(),
            lines: laid.lines,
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
