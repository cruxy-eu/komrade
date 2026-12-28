//! The tabs of the main area: one row of them for each workspace that I opened, and which one is in front.
//!
//! A session has a tab until I close it, and Changes has one once I ask for it. What a tab shows is a feature's: here
//! are its name and its place alone.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::SessionId;

use crate::names::RowId;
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

/// What names one shell that I asked for, until it is answered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartId(u64);

/// A plain shell to start in a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellStart {
    pub id: StartId,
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

/// Something I did with the tabs of the open workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabCommand {
    /// Go to this tab, which is made when it is not there.
    GoTo(Tab),
    /// Go to the tab at this place, counted from one.
    GoToPlace(usize),
    /// Go to the tab after the one in front, and after the last one to the first.
    Next,
    Previous,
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
    /// Start a plain shell in the workspace, unless one that I asked for there is not answered yet. It comes to the front with the keys, unless I went elsewhere meanwhile.
    StartShell,
}

/// What happened to the tabs that the features they show care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabsEvent {
    /// Another tab is in front, of the workspace that `row` names, or none is.
    InFront {
        row: Option<RowId>,
        tab: Option<Tab>,
        /// Whether I went to it, or it came there with its workspace or because the one before it is gone.
        by: SelectedBy,
    },
    /// The tab of this session was closed, or no workspace has the session any more.
    SessionLeft(SessionId),
    /// The keys went from the list to the main area.
    KeysTaken,
    /// I want this session in my terminal.
    TerminalAsked(SessionName),
    /// I want this shell.
    ShellAsked(ShellStart),
    /// I want this session to end, and what runs in it to stop.
    EndAsked(SessionName),
}

/// The row of tabs as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabsView<'a> {
    /// What the main area is about, or none while nothing is selected.
    pub open: Option<&'a OpenWorkspace>,
    pub tabs: Vec<TabView<'a>>,
    /// The sessions of the workspace that have none, in the order of its card, but for those that I am ending.
    pub without_a_tab: Vec<&'a SessionName>,
    /// Whether a plain shell can start in the workspace now: not while one that I asked for there is not answered.
    pub can_start_a_shell: bool,
}

impl TabsView<'_> {
    pub fn front(&self) -> Option<&Tab> {
        let mut tabs = self.tabs.iter();
        tabs.find(|it| it.in_front).map(|it| it.tab)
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

/// The tabs of one workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Tabs {
    tabs: Vec<Tab>,
    front: Option<Tab>,
}

impl Tabs {
    /// The tabs of a workspace that I open for the first time.
    fn of(open: &OpenWorkspace) -> Self {
        let mut tabs = Self::default();
        if open.kind == WorkspaceKind::PullRequestAlone && open.has_changes {
            tabs.tabs.push(Tab::Changes);
        }
        tabs
    }

    fn place_of(&self, tab: &Tab) -> Option<usize> {
        self.tabs.iter().position(|it| it == tab)
    }

    /// Goes by the sessions that the workspace has: one that is new has a tab unless I `closed` it, and one that is not
    /// there any more has none.
    fn follow(&mut self, sessions: &[&SessionId], closed: &BTreeSet<SessionId>) {
        let is_gone = |tab: &&Tab| match tab {
            Tab::Session(id) => !sessions.contains(&id),
            Tab::Changes => false,
        };
        let gone: Vec<Tab> = self.tabs.iter().filter(is_gone).cloned().collect();
        for tab in &gone {
            self.remove(tab);
        }
        for id in sessions {
            let tab = Tab::Session((*id).clone());
            if !closed.contains(*id) && self.place_of(&tab).is_none() {
                self.tabs.push(tab);
            }
        }
        if self.front.is_none() {
            self.front = self.tabs.first().cloned();
        }
    }

    /// Takes `tab` out. When it was in front, the one that comes to its place is, or the last one.
    fn remove(&mut self, tab: &Tab) {
        let Some(at) = self.place_of(tab) else {
            return;
        };
        self.tabs.remove(at);
        if self.front.as_ref() == Some(tab) {
            self.front = self.tabs.get(at).or(self.tabs.last()).cloned();
        }
    }

    fn go_to(&mut self, tab: Tab) {
        if self.place_of(&tab).is_none() {
            self.tabs.push(tab.clone());
        }
        self.front = Some(tab);
    }

    /// The tab `by` places after the one in front, around the ends.
    fn beside(&self, by: isize) -> Option<Tab> {
        let at = self.place_of(self.front.as_ref()?)?;
        let next = at.checked_add_signed(by).unwrap_or(self.tabs.len() - 1);
        self.tabs.get(next).or(self.tabs.first()).cloned()
    }
}

/// The session that I started and that comes to the front with the keys once its workspace has it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Coming {
    /// The daemon did not answer yet.
    Asked(StartId),
    Started(SessionId),
}

/// The tabs of every workspace that I opened in this window. They are kept for as long as it is open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AllTabs {
    open: Option<OpenWorkspace>,
    of: BTreeMap<RowId, Tabs>,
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
    /// The shells that are not answered yet, by the row of their workspace.
    starting: BTreeMap<RowId, Starting>,
}

/// A shell that I asked for.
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
        let before = self.in_front();
        self.open = open;
        let were_at = std::mem::replace(&mut self.sessions_at, sessions_at);
        let left = were_at
            .into_keys()
            .filter(|id| !self.sessions_at.contains_key(id));
        let mut events: Vec<TabsEvent> = left.map(TabsEvent::SessionLeft).collect();
        if let Some(open) = &self.open {
            let tabs = self.of.entry(open.row.clone());
            tabs.or_insert_with(|| Tabs::of(open));
        }
        self.follow_the_sessions();
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// Goes by the sessions that each workspace has now.
    fn follow_the_sessions(&mut self) {
        for (row, tabs) in &mut self.of {
            // The open one has its sessions in the order of its card.
            let open = self.open.as_ref().filter(|open| open.row == *row);
            let sessions: Vec<&SessionId> = match open {
                Some(open) => open.sessions.iter().map(|it| &it.id).collect(),
                None => {
                    let at = self.sessions_at.iter().filter(|(_, at)| *at == row);
                    at.map(|(id, _)| id).collect()
                }
            };
            tabs.follow(&sessions, &self.closed);
        }
    }

    /// Brings the session that comes to the front when the open workspace has it. Says what is in front when that is
    /// another tab than `before`.
    fn show_what_comes(
        &mut self,
        before: (Option<RowId>, Option<Tab>),
        events: &mut Vec<TabsEvent>,
    ) -> KeysGo {
        let came = match &self.coming {
            Some(Coming::Started(session)) => Some(Tab::Session(session.clone())),
            Some(Coming::Asked(_)) | None => None,
        };
        if let Some(tab) = came.filter(|tab| self.is_there(tab)) {
            self.coming = None;
            self.go_to(tab);
            self.say_what_is_in_front(before, SelectedBy::Me, events);
            return KeysGo::ToTheTab;
        }
        // What I type is never meant for a tab that came there by itself.
        match self.say_what_is_in_front(before, SelectedBy::Itself, events) {
            true => KeysGo::ToTheList,
            false => KeysGo::Nowhere,
        }
    }

    /// I went somewhere else: a session that I started before has a tab, and stays behind.
    pub fn stay_here(&mut self) {
        self.coming = None;
    }

    /// `session` started because I asked for it, and comes to the front once the open workspace has it.
    pub fn comes(&mut self, session: SessionId) -> (Vec<TabsEvent>, KeysGo) {
        let before = self.in_front();
        self.coming = Some(Coming::Started(session));
        let mut events = Vec::new();
        let keys = self.show_what_comes(before, &mut events);
        (events, keys)
    }

    /// The shell of `start` is `session`, or did not start.
    pub fn shell_answered(
        &mut self,
        start: StartId,
        session: Option<SessionId>,
    ) -> (Vec<TabsEvent>, KeysGo) {
        self.starting.retain(|_, it| it.id != start);
        if self.coming != Some(Coming::Asked(start)) {
            return (Vec::new(), KeysGo::Nowhere);
        }
        self.coming = None;
        match session {
            Some(session) => self.comes(session),
            None => (Vec::new(), KeysGo::Nowhere),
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
        let before = self.in_front();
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

    fn can_start_a_shell(&self) -> bool {
        self.open.as_ref().is_some_and(|open| {
            open.kind == WorkspaceKind::Workspace
                && open.directory.is_some()
                && !self.starting.contains_key(&open.row)
        })
    }

    fn start_a_shell(&mut self) -> Option<TabsEvent> {
        let open = self.open.as_ref()?;
        let id = StartId(self.last_start.0 + 1);
        let start = ShellStart {
            id,
            workspace: open.name.clone(),
            directory: open.directory.clone()?,
        };
        let row = open.row.clone();
        let beside = self.sessions_of(&row);
        self.starting.insert(row, Starting { id, beside });
        self.last_start = id;
        self.coming = Some(Coming::Asked(id));
        Some(TabsEvent::ShellAsked(start))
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
        if let Some((_, tabs)) = self.shown_mut() {
            tabs.go_to(tab);
        }
    }

    pub fn run(&mut self, command: TabCommand) -> (Vec<TabsEvent>, KeysGo) {
        // The one that I wait for still comes to the front.
        if command == TabCommand::StartShell && !self.can_start_a_shell() {
            return (Vec::new(), KeysGo::Nowhere);
        }
        self.stay_here();
        let before = self.in_front();
        let mut events = Vec::new();
        let first_session = self.session();
        let is_there = match &command {
            TabCommand::GoTo(tab) => self.is_there(tab),
            _ => false,
        };
        if command == TabCommand::StartShell {
            events.extend(self.start_a_shell());
            return (events, KeysGo::Nowhere);
        }
        let Some((_, tabs)) = self.shown_mut() else {
            return (events, KeysGo::Nowhere);
        };
        let goes_to = match command {
            TabCommand::GoTo(tab) => is_there.then_some(tab),
            TabCommand::GoToPlace(place) => {
                let at = place.checked_sub(1);
                at.and_then(|at| tabs.tabs.get(at)).cloned()
            }
            TabCommand::Next => tabs.beside(1),
            TabCommand::Previous => tabs.beside(-1),
            TabCommand::Enter => tabs.front.clone(),
            TabCommand::GoToSession => first_session.map(Tab::Session),
            TabCommand::Close(_) | TabCommand::CloseFront => {
                let tab = match command {
                    TabCommand::Close(tab) => Some(tab),
                    _ => tabs.front.clone(),
                };
                let Some(tab) = tab.filter(|tab| tabs.place_of(tab).is_some()) else {
                    return (events, KeysGo::Nowhere);
                };
                tabs.remove(&tab);
                let keys = match tabs.front {
                    Some(_) => KeysGo::ToTheTab,
                    None => KeysGo::ToTheList,
                };
                if let Tab::Session(id) = tab {
                    self.closed.insert(id.clone());
                    events.push(TabsEvent::SessionLeft(id));
                }
                self.say_what_is_in_front(before, SelectedBy::Me, &mut events);
                return (events, keys);
            }
            TabCommand::OpenInMyTerminal => {
                let session = first_session.and_then(|id| self.named(&id));
                events.extend(session.map(TabsEvent::TerminalAsked));
                return (events, KeysGo::Nowhere);
            }
            TabCommand::GoToTheList => return (events, KeysGo::ToTheList),
            TabCommand::StartShell => return (events, KeysGo::Nowhere),
        };
        let Some(tab) = goes_to else {
            return (events, KeysGo::Nowhere);
        };
        self.go_to(tab);
        self.say_what_is_in_front(before, SelectedBy::Me, &mut events);
        (events, KeysGo::ToTheTab)
    }

    /// Says which tab is in front when that is another one than `before`, and whether it is.
    fn say_what_is_in_front(
        &self,
        before: (Option<RowId>, Option<Tab>),
        by: SelectedBy,
        events: &mut Vec<TabsEvent>,
    ) -> bool {
        let now = self.in_front();
        let is_another = now != before;
        if is_another {
            let (row, tab) = now;
            events.push(TabsEvent::InFront { row, tab, by });
        }
        is_another
    }

    fn in_front(&self) -> (Option<RowId>, Option<Tab>) {
        let row = self.open.as_ref().map(|open| open.row.clone());
        (row, self.front().cloned())
    }

    /// The tab in front of the open workspace.
    pub fn front(&self) -> Option<&Tab> {
        self.shown()?.1.front.as_ref()
    }

    fn shown(&self) -> Option<(&OpenWorkspace, &Tabs)> {
        let open = self.open.as_ref()?;
        Some((open, self.of.get(&open.row)?))
    }

    fn shown_mut(&mut self) -> Option<(&OpenWorkspace, &mut Tabs)> {
        let open = self.open.as_ref()?;
        Some((open, self.of.get_mut(&open.row)?))
    }

    /// The session in front, or the first one of the open workspace.
    pub fn session(&self) -> Option<SessionId> {
        let (open, tabs) = self.shown()?;
        match &tabs.front {
            Some(Tab::Session(id)) => Some(id.clone()),
            Some(Tab::Changes) | None => {
                let mut sessions = open.sessions.iter().map(|it| &it.id);
                sessions.find(|id| !self.ending.contains(id)).cloned()
            }
        }
    }

    pub fn sessions_at(&self) -> &BTreeMap<SessionId, RowId> {
        &self.sessions_at
    }

    pub fn has_changes(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.has_changes)
    }

    pub fn has_several(&self) -> bool {
        self.shown().is_some_and(|(_, tabs)| tabs.tabs.len() > 1)
    }

    pub fn view(&self) -> TabsView<'_> {
        let Some((open, tabs)) = self.shown() else {
            return TabsView {
                open: None,
                tabs: Vec::new(),
                without_a_tab: Vec::new(),
                can_start_a_shell: false,
            };
        };
        let view = |tab| TabView {
            tab,
            name: name_of(open, tab),
            in_front: tabs.front.as_ref() == Some(tab),
        };
        let has_no_tab = |session: &&SessionName| {
            let tab = Tab::Session(session.id.clone());
            tabs.place_of(&tab).is_none() && !self.ending.contains(&session.id)
        };
        TabsView {
            open: Some(open),
            tabs: tabs.tabs.iter().map(view).collect(),
            without_a_tab: open.sessions.iter().filter(has_no_tab).collect(),
            can_start_a_shell: self.can_start_a_shell(),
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
