//! The state of the list: what review and the sessions said, where the selection is, and what is listed.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::TimeDelta;
use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_hq_shell::{
    ChangeRef, Focus, MenuAt, Offer, OpenWorkspace, Page, RESTS_AFTER, RowId, SESSIONS_HOLD_FOR,
    SelectedBy, ShownWorktree, Symbol, Timestamp, Toast, ToastSubject, ToastTone, UnreadCounts,
    Within, WorkspaceLayout, bound_to, offered,
};
use komrade_kernel::{
    FolderName, ProjectName, Repository, RepositoryCode, SessionId, SessionName, WorkspaceAddress,
};
use komrade_review_api::{Group, Inbox, InboxChange, Row};
use komrade_sessions_api::{SessionList, SessionListChange};
use komrade_workspaces_api::Consent;

use crate::adding::{self, AdditionOutcome, Additions};
use crate::adopting::{AdoptionOutcome, Adoptions, Answered};
use crate::apart::{Apart, Worktree};
use crate::arrange::{
    self, Attached, ChangedIn, DisplayOptions, Filter, Folding, HeadingId, Listing, Show,
};
use crate::asked::{Asked, asked, is_answer, why_github_is_not_asked};
use crate::commands::{self, COMMANDS};
use crate::ending::{
    self, EndOutcome, Endings, QUESTION_KEYS, QuestionCommand, QuestionView, Toward, WorkspaceEnd,
};
use crate::homes::{ChangesThere, Homes, Settling};
use crate::offers;
use crate::sessions::Sessions;
use crate::signs::RollUps;
use crate::tiles;
use crate::view::{self, GroupView, HeadingView, InboxView, LineView};

/// A message of the live stream of review.
pub type InboxMessage = StreamMessage<Inbox, InboxChange>;

/// A message of the live stream of the sessions.
pub type SessionsMessage = StreamMessage<SessionList, SessionListChange>;

/// A session that something from before is about, which may be gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionOfThen {
    Known(SessionId),
    /// Only how it was called then is known.
    Called(SessionName),
}

/// What reaches the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxInput {
    /// The stream of review brought a message.
    Review(InboxMessage),
    /// The stream of the sessions brought a message: what each session of a tile is about, and how it stands.
    Sessions(SessionsMessage),
    /// The stream of the sessions ended: nobody says how a session stands until it brings its next snapshot.
    SessionsEnded,
    /// The daemon that answers does not serve the sessions: what they did before is not known any more.
    SessionsNotServed,
    /// This many wait for my answer, one by one.
    HotlineWaits(usize),
    /// Something I did, by a key or a click.
    Command(InboxCommand),
    /// What came of adopting the worktree of `row`, which [`InboxEvent::WorktreeChosen`] said I chose.
    Adoption {
        row: RowId,
        outcome: AdoptionOutcome,
    },
    /// What came of adding `repository` to `workspace`, which [`InboxEvent::RepositoryChosen`] said I chose.
    Addition {
        workspace: WorkspaceAddress,
        repository: Repository,
        outcome: AdditionOutcome,
    },
    /// What came of ending `workspace`, which [`InboxEvent::EndChosen`] said I chose.
    WorkspaceEnded {
        workspace: WorkspaceAddress,
        outcome: EndOutcome,
    },
    /// `workspace` is made, or was chosen elsewhere. The selection goes to it as soon as it is in the inbox, unless I
    /// select something else or type before.
    WorkspaceMade { workspace: WorkspaceAddress },
    /// Go to `workspace`, which the mail that I was at is about.
    GoToWorkspace { workspace: WorkspaceAddress },
    /// Go to `session` of `workspace`, which asks something of me on another screen.
    GoToSession {
        workspace: WorkspaceAddress,
        session: SessionId,
    },
    /// Go to a session that was in `workspace` once. When it is gone I am told so, at the workspace.
    GoToSessionOfThen {
        workspace: WorkspaceAddress,
        session: SessionOfThen,
    },
    /// I am ending this session, so its card has no line for it any more.
    SessionEnds { session: SessionId },
    /// It did not end, so its card has one again.
    SessionStays { session: SessionId },
    /// I asked for what GitHub says now, on another screen. When a refresh asks it nothing, I am told why.
    GitHubWanted,
    /// I typed, in a session or in a field, or a field opened: the selection stays at its workspace, whatever I
    /// asked for before.
    Typed,
    /// The window came to `change`, of another repository of the selected tile. The selection goes with it, and stays
    /// whose it is.
    CameTo { change: ChangeRef },
    /// The moment came that [`InboxState::wakes_at`] named.
    TimePassed,
    /// The keys left the list for the main area: they are at no heading any more, a search with no word ends, and the row
    /// that they were passing is the one I chose.
    KeysLeft,
    /// List what is within this alone. When the selected tile is not, the selection goes to the first workspace that is.
    ListWithin(Within),
}

/// Something I did in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxCommand {
    /// Go to the line after the one that the keys are at: a heading or a tile.
    NextRow,
    /// Go to the line before the one that the keys are at.
    PreviousRow,
    /// Go to the next tile of the list, past the headings.
    NextWorkspace,
    /// Go to the tile before the line that the keys are at.
    PreviousWorkspace,
    /// Go to the tile that `row` names, wherever it is. What keeps it out of the list gives way: a search ends, every
    /// workspace is listed, also of the other projects, and its heading is expanded.
    GoTo { row: RowId },
    /// Go to the changes of the row that names `change`, wherever it is, as [`GoTo`](Self::GoTo) does.
    GoToChange { change: ChangeRef },
    /// Select the tile that `row` names, or the tile that has the repository that `row` names, at that repository.
    /// The tile that is selected already stays at the repository it is at.
    SelectRow { row: RowId },
    /// Show the next repository of the selected tile, and after its last one the first.
    NextRepository,
    /// Put the keys in the search field.
    OpenSearch,
    /// List the rows that have every word of `query`.
    Search { query: String },
    /// Put the keys back in the list, and keep what the search lists.
    KeepSearch,
    /// End the search, and list every row again.
    CloseSearch,
    /// List the items that `filter` keeps.
    Show { filter: Filter },
    /// List what needs me alone, and every item again after that.
    ToggleInbox,
    /// Work out the read state of each item against this head.
    CountUnread { counts: UnreadCounts },
    /// List the items that `show` keeps, whatever the filter.
    ShowItems { show: Show },
    /// List the items that changed in this window of time.
    ChangeIn { changed_in: ChangedIn },
    /// Go to the tile of `row`, and to `session` of it.
    GoToSession { row: RowId, session: SessionId },
    /// The same, and open its menu at `at`.
    OpenSessionMenu {
        row: RowId,
        session: SessionId,
        at: MenuAt,
    },
    /// Go to the tile of `row`, and to what that row changes.
    GoToChanges { row: RowId },
    /// Do what the selected line does: the last line of the list widens the window of time one step, a heading
    /// collapses or expands, and a tile is entered.
    OpenSelected,
    /// Select `heading`. The tile that is selected stays so, and the window goes on showing it.
    SelectHeading { heading: HeadingId },
    /// Collapse `heading`, or expand it: whether the items under it are drawn.
    ToggleHeading { heading: HeadingId },
    /// Collapse the selected heading, or expand it. A tile does nothing.
    ToggleSelectedHeading,
    /// Collapse the selected heading. On a tile, go to its heading.
    CollapseOrLeave,
    /// Expand the selected heading. A tile does nothing.
    Expand,
    /// Open the palette on the worktrees of `group` that are not adopted. The search of the inbox goes on in it.
    OpenNotAdopted { group: String },
    /// Open it on those of the project of the selected tile, or of the first project that has some.
    OpenNotAdoptedHere,
    /// Adopt the worktree that `row` names.
    ChooseWorktree { row: RowId },
    /// Add `repository`, which can join it, to `workspace`.
    AddRepository {
        workspace: WorkspaceAddress,
        repository: Repository,
    },
    /// Ask whether the open workspace ends.
    AskToEnd { end: WorkspaceEnd },
    /// Do something in that question while it is open.
    InTheQuestion(QuestionCommand),
    /// Start work in the project and the folder of the line that the keys are at.
    StartWork,
    /// Start work in those of the open workspace, also while the keys are at a heading.
    StartWorkBesideTheOpen,
    /// Start work under `heading`.
    StartWorkUnder { heading: HeadingId },
    /// Go to where I answer what agents ask me.
    OpenHotline,
}

impl InboxCommand {
    /// Whether I type with it, in a field.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::Search { .. } => true,
            Self::NextRow
            | Self::PreviousRow
            | Self::NextWorkspace
            | Self::PreviousWorkspace
            | Self::GoTo { .. }
            | Self::GoToChange { .. }
            | Self::SelectRow { .. }
            | Self::NextRepository
            | Self::OpenSearch
            | Self::KeepSearch
            | Self::CloseSearch
            | Self::Show { .. }
            | Self::ToggleInbox
            | Self::CountUnread { .. }
            | Self::ShowItems { .. }
            | Self::ChangeIn { .. }
            | Self::GoToSession { .. }
            | Self::OpenSessionMenu { .. }
            | Self::GoToChanges { .. }
            | Self::OpenSelected
            | Self::SelectHeading { .. }
            | Self::ToggleHeading { .. }
            | Self::ToggleSelectedHeading
            | Self::CollapseOrLeave
            | Self::Expand
            | Self::OpenNotAdopted { .. }
            | Self::OpenNotAdoptedHere
            | Self::ChooseWorktree { .. }
            | Self::AddRepository { .. }
            | Self::AskToEnd { .. }
            | Self::InTheQuestion(_)
            | Self::StartWork
            | Self::StartWorkBesideTheOpen
            | Self::StartWorkUnder { .. }
            | Self::OpenHotline => false,
        }
    }

    /// Whether it goes to a line of the list, where the keys are then.
    pub fn goes_to_a_line(&self) -> bool {
        matches!(
            self,
            Self::NextRow
                | Self::PreviousRow
                | Self::NextWorkspace
                | Self::PreviousWorkspace
                | Self::GoTo { .. }
                | Self::GoToSession { .. }
                | Self::OpenSessionMenu { .. }
                | Self::GoToChanges { .. }
                | Self::GoToChange { .. }
                | Self::SelectRow { .. }
                | Self::SelectHeading { .. }
                | Self::CollapseOrLeave
        )
    }
}

/// What names the last line of the list, which says what the time filter leaves out. It is selected as a row is,
/// and no row has its name: a source names its rows with a kind before a colon.
pub const LEFT_OUT: &str = "left-out";

/// What happened in the inbox that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxEvent {
    /// The selection came to another row, or to none, the selected row names another change than it did, or I
    /// chose the row that the selection had come to by itself, or that my keys were passing.
    Selected(Option<SelectedRow>),
    /// The keys went into the search field.
    SearchEntered,
    /// The keys left the search field.
    SearchLeft,
    /// A line of Display options is another value: the app keeps them, and follows review with the head that
    /// counts.
    DisplayOptionsChanged(DisplayOptions),
    /// These changes left the inbox, and did not only go to another row of it.
    ChangesGone(Vec<ChangeRef>),
    /// I wanted to go to this change, and no row names it.
    ChangeNotListed(ChangeRef),
    /// Review said how current its sources are now, which answers a refresh: GitHub did when a refresh asks it, and any
    /// source otherwise.
    RefreshAnswered,
    /// I want to answer what agents ask me.
    HotlineAsked,
    /// The selection went to the workspace that [`InboxInput::GoToWorkspace`] named.
    WentToTheWorkspace,
    /// I chose this session of the selected tile.
    SessionChosen(SessionId),
    /// I want the menu of a session of the selected tile, after I chose it.
    SessionMenuAsked {
        session: SessionId,
        at: MenuAt,
    },
    /// I chose what the selected row changes.
    ChangesChosen,
    /// I want to go into the selected tile.
    Entered,
    /// Open the palette on this page of the inbox, with `query` typed in it.
    PageAsked {
        page: Page,
        query: String,
    },
    /// I chose a worktree to adopt: the row that names it, and its directory on the daemon's machine. What comes of
    /// it is taken in as [`InboxInput::Adoption`].
    WorktreeChosen {
        row: RowId,
        directory: String,
    },
    /// I chose a repository to add to a workspace. What comes of it is taken in as [`InboxInput::Addition`].
    RepositoryChosen {
        workspace: WorkspaceAddress,
        repository: Repository,
    },
    /// What the question says above its answers is scrolled there.
    QuestionScrolled(Toward),
    /// The question whether a workspace ends is open, and has the keys until it closes.
    QuestionOpened,
    QuestionClosed,
    /// The workspace was gone before I answered, so its question closed by itself.
    QuestionClosedByItself,
    /// I chose to end a workspace, and agreed to lose what `consent` names. What comes of it is taken in as
    /// [`InboxInput::WorkspaceEnded`].
    EndChosen {
        workspace: WorkspaceAddress,
        end: WorkspaceEnd,
        consent: Consent,
    },
    /// I want to start work, in this place when I was at one: a project, and a folder of it or none.
    WorkAsked {
        project: Option<ProjectName>,
        folders: Vec<FolderName>,
    },
    /// I went to a tile outside the projects that the list was about: one of `project`, or of none. The list is about
    /// everything until [`InboxInput::ListWithin`] says otherwise.
    WentOutside {
        project: Option<ProjectName>,
    },
    /// Say this in a toast.
    Say(Toast),
    /// What was said about this is over: take its toast away.
    Unsay(ToastSubject),
    /// The line that the keys are at has to be in sight, where it may not be: the selection came to the worktree that I
    /// chose, or a key asked for the line after the last one.
    ShowSelected,
}

/// The selected row, as the rest of the app knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedRow {
    pub row: RowId,
    /// The tile that it is of: itself, or the workspace whose repositories have a row each.
    pub tile: RowId,
    /// The change of each repository of the tile that names one, in the order of the tile.
    pub changes: Vec<ChangeRef>,
    /// The change it names, when a branch is attached to it: the repository and the branch, as review states them.
    /// What review knows of that change, its pull request among it, is what the stream of the change says.
    pub change: Option<ChangeRef>,
    /// Whether those have a folder each in the workspace.
    pub layout: WorkspaceLayout,
    /// The worktree of each repository of the tile that has one, in the order of the tile.
    pub worktrees: Vec<ShownWorktree>,
    /// The code of each repository of the tile that has one, as its pull request says it.
    pub codes: BTreeMap<Repository, RepositoryCode>,
    /// The changes of the tile that have no pull request. One whose forge said nothing yet is not among them. It is as of
    /// the moment that the row was selected: when only this is another one, nothing is said.
    pub without_pull_request: Vec<ChangeRef>,
    pub by: SelectedBy,
}

fn is_not_listed(workspace: &WorkspaceAddress) -> Toast {
    Toast {
        about: ToastSubject::new(format!("workspace:{workspace}")),
        tone: ToastTone::Warning,
        title: format!("`{workspace}` is not in the list"),
        reason: "It was archived or removed, or the daemon has not said it yet.".to_owned(),
        button: None,
    }
}

fn is_gone(workspace: &WorkspaceAddress, session: &SessionOfThen) -> Toast {
    Toast {
        about: ToastSubject::new(format!("session-of:{workspace}")),
        tone: ToastTone::Warning,
        title: "The session is gone".to_owned(),
        reason: match session {
            SessionOfThen::Known(_) => format!("`{workspace}` does not have it any more."),
            SessionOfThen::Called(name) => {
                format!("`{workspace}` has no session that is called `{name}` now.")
            }
        },
        button: None,
    }
}

fn has_no_row(change: &ChangeRef) -> Toast {
    Toast {
        about: ToastSubject::new(format!("change:{change}")),
        tone: ToastTone::Warning,
        title: format!("`{}` is not in the list", change.branch),
        reason: "Its pull request was merged or closed, or it does not concern you.".to_owned(),
        button: None,
    }
}

/// How long after the selected row left the inbox the selection goes back to it. Each group is a message of its own, so
/// a row that goes to another one may be gone before it is there.
const COMES_BACK_WITHIN: TimeDelta = TimeDelta::minutes(1);

/// How the selection came to the row it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    /// I chose the row.
    ByMe,
    /// A key brought it there on its way through the list. I chose the row when it is still there at `rests_at`, or
    /// when I go into it before.
    Passing { rests_at: Timestamp },
    /// It came there by itself.
    ByItself,
}

/// A row that left the inbox while it was selected.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Left {
    row: String,
    at: Timestamp,
}

/// Which state of a stream the inbox holds: a revision means something in one run of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    run: RunId,
    revision: Revision,
}

/// The state of the inbox of one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxState {
    inbox: Inbox,
    held: Option<Held>,
    /// The sessions as they were last said. A search reads them also after their stream ended, so what it lists stays.
    sessions: Sessions,
    /// How many wait for my answer.
    hotline: usize,
    /// Which state of the sessions that is, while their stream is open.
    held_sessions: Option<Held>,
    /// When what their agents did is dropped, unless their stream is back before.
    agents_hold_until: Option<Timestamp>,
    /// The place that what those do gives each item.
    roll_ups: RollUps,
    /// The name of the selected row: the one that the selected tile opened, which is the tile itself or one of its
    /// repositories.
    selected: Option<String>,
    chosen: Chosen,
    /// The row that I was on when it left the inbox, until I select another one.
    left: Option<Left>,
    settling: Settling,
    /// The row that each session is at.
    homes: Homes,
    changes: ChangesThere,
    /// The heading that I selected, while the keys are at one. The selected tile stays the one the window shows.
    heading: Option<HeadingId>,
    within: Within,
    filter: Filter,
    display: DisplayOptions,
    /// The inbox as it is listed, worked out again when the inbox changes and not for each input.
    apart: Apart,
    adoptions: Adoptions,
    additions: Additions,
    endings: Endings,
    /// The workspace that the selection goes to once the inbox has it.
    awaited: Option<WorkspaceAddress>,
    /// The workspaces that the daemon said to have ended, while the inbox still has a row for them.
    ended: BTreeSet<WorkspaceAddress>,
    /// The headings that I collapsed, for as long as the window is open. The selected tile may be under one.
    collapsed: BTreeSet<HeadingId>,
    /// The words of the search as I wrote them, while there is one.
    search: Option<String>,
    /// The moment of the last input, which the age of an item is judged at.
    now: Timestamp,
    /// What the window shows, as of the last input.
    view: InboxView,
    /// The selected row as the last event said it.
    said: Option<SelectedRow>,
}

impl Default for InboxState {
    fn default() -> Self {
        Self::new()
    }
}

impl InboxState {
    /// An inbox that holds nothing yet, with Display options as they start.
    pub fn new() -> Self {
        Self::with_display(DisplayOptions::default())
    }

    /// An inbox that holds nothing yet, with Display options as the app kept them.
    pub fn with_display(display: DisplayOptions) -> Self {
        let mut inbox = Self {
            inbox: Inbox::default(),
            held: None,
            sessions: Sessions::default(),
            hotline: 0,
            held_sessions: None,
            agents_hold_until: None,
            roll_ups: RollUps::default(),
            selected: None,
            chosen: Chosen::ByItself,
            left: None,
            settling: Settling::default(),
            homes: Homes::default(),
            changes: ChangesThere::default(),
            heading: None,
            within: Within::default(),
            filter: Filter::default(),
            display,
            apart: Apart::default(),
            adoptions: Adoptions::default(),
            additions: Additions::default(),
            endings: Endings::default(),
            awaited: None,
            ended: BTreeSet::new(),
            collapsed: BTreeSet::new(),
            now: Timestamp::default(),
            search: None,
            view: InboxView::default(),
            said: None,
        };
        (inbox.view, _) = view::of(&inbox);
        inbox
    }

    /// Takes in one input at the moment `now`, and returns what happened that the rest of the app may care about.
    /// The age of each item is judged at `now`: an item drops out of the window of time with the input after.
    pub fn handle(&mut self, input: InboxInput, now: Timestamp) -> Vec<InboxEvent> {
        let mut events = Vec::new();
        if matches!(
            input,
            InboxInput::Command(_)
                | InboxInput::Adoption { .. }
                | InboxInput::Addition { .. }
                | InboxInput::WorkspaceEnded { .. }
                | InboxInput::SessionsEnded
                | InboxInput::SessionsNotServed
                | InboxInput::TimePassed
        ) {
            self.keeping_the_selection(|inbox| inbox.now = now);
        }
        match input {
            InboxInput::Review(message) => {
                let sources = self.inbox.sources.clone();
                self.following_the_selected_row(now, |inbox| inbox.take(message));
                if is_answer(&sources, &self.inbox.sources, now) {
                    events.push(InboxEvent::RefreshAnswered);
                }
            }
            // A search reads the sessions too.
            InboxInput::Sessions(message) => self.keeping_the_selection(|inbox| {
                inbox.now = now;
                inbox.take_sessions(message);
            }),
            InboxInput::HotlineWaits(waits) => self.hotline = waits,
            InboxInput::SessionsEnded => {
                if self.held_sessions.take().is_some() {
                    self.agents_hold_until = Some(now + SESSIONS_HOLD_FOR);
                }
            }
            InboxInput::SessionsNotServed => {
                self.held_sessions = None;
                self.keeping_the_selection(Self::drop_the_agents);
            }
            InboxInput::TimePassed => {
                if self.agents_hold_until.is_some_and(|at| now >= at) {
                    self.keeping_the_selection(Self::drop_the_agents);
                }
                if self.rests_at().is_some_and(|at| now >= at) {
                    self.chosen = Chosen::ByMe;
                }
            }
            InboxInput::CameTo { change } => {
                if let Some(row) = view::repository_of_the_open_tile(self, &change) {
                    self.put_the_selection_at(Some(row));
                }
            }
            InboxInput::ListWithin(within) => self.list_within(within, &mut events),
            InboxInput::KeysLeft => {
                if self.rests_at().is_some() {
                    self.chosen = Chosen::ByMe;
                }
                self.heading = None;
                self.search
                    .take_if(|query| arrange::words(query).is_empty());
            }
            InboxInput::GoToWorkspace { workspace } => match self.row_of(&workspace) {
                Some(row) => {
                    self.go_there(&row, &mut events);
                    events.push(InboxEvent::WentToTheWorkspace);
                }
                None => events.push(InboxEvent::Say(is_not_listed(&workspace))),
            },
            InboxInput::SessionEnds { session } => self.sessions.ends(session),
            InboxInput::SessionStays { session } => self.sessions.did_not_end(&session),
            InboxInput::GoToSession { workspace, session } => match self.row_of(&workspace) {
                Some(row) => {
                    self.go_there(&row, &mut events);
                    events.push(InboxEvent::SessionChosen(session));
                }
                None => events.push(InboxEvent::Say(is_not_listed(&workspace))),
            },
            InboxInput::GoToSessionOfThen { workspace, session } => match self.row_of(&workspace) {
                Some(row) => {
                    self.go_there(&row, &mut events);
                    let tile = view::open_tile(self);
                    let sessions = tile.map(|it| view::tile_sessions(it.row, &self.sessions));
                    let mut sessions = sessions.into_iter().flatten();
                    let found = sessions.find(|it| match &session {
                        SessionOfThen::Known(id) => it.id == *id,
                        SessionOfThen::Called(name) => it.name == name.as_str(),
                    });
                    match found {
                        Some(found) => events.push(InboxEvent::SessionChosen(found.id)),
                        None => events.extend([
                            InboxEvent::WentToTheWorkspace,
                            InboxEvent::Say(is_gone(&workspace, &session)),
                        ]),
                    }
                }
                None => events.push(InboxEvent::Say(is_not_listed(&workspace))),
            },
            InboxInput::WorkspaceMade { workspace } => {
                // It may have the name of one that ended, whose row I never saw go.
                self.ended.remove(&workspace);
                self.awaited = Some(workspace);
            }
            InboxInput::GitHubWanted => {
                let why = why_github_is_not_asked(&self.inbox.sources, now);
                events.extend(why.map(InboxEvent::Say));
            }
            InboxInput::Typed => self.stay_where_i_go(),
            InboxInput::Command(command) => self.run(command, &mut events),
            InboxInput::Addition {
                workspace,
                repository,
                outcome,
            } => {
                let toast = self.additions.answer(workspace, repository, outcome);
                events.extend(toast.map(InboxEvent::Say));
            }
            InboxInput::WorkspaceEnded { workspace, outcome } => {
                match &outcome {
                    EndOutcome::Ended { .. } => {
                        self.ended.insert(workspace.clone());
                    }
                    EndOutcome::Holds { .. } | EndOutcome::Failed(_) => {}
                }
                events.extend(self.endings.answer(workspace, outcome));
            }
            InboxInput::Adoption { row, outcome } => {
                match self.adoptions.answer(row.as_str(), outcome) {
                    Answered::Select(row) => self.select_the_chosen(row, &mut events),
                    Answered::Say(toast) => events.push(InboxEvent::Say(toast)),
                    Answered::Nothing => {}
                }
            }
        }
        let added = self.additions.settle(&self.inbox, &self.settling, now);
        events.extend(added.into_iter().map(InboxEvent::Unsay));
        let ended = self.endings.settle(&self.inbox, &self.settling, now);
        events.extend(ended);
        let settled = self.adoptions.settle(&self.inbox, &self.settling, now);
        events.extend(settled.unsay.into_iter().map(InboxEvent::Unsay));
        if let Some(adopted) = settled.select {
            self.select_the_chosen(adopted, &mut events);
        }
        let made = self.awaited.as_ref().and_then(|it| self.row_of(it));
        if let Some(row) = made {
            self.awaited = None;
            self.go_there(&row, &mut events);
        }
        self.leave_a_heading_that_is_gone();
        self.leave_what_ended();
        self.homes.follow(
            &self.inbox,
            &self.sessions,
            self.held_sessions.is_some(),
            &self.settling,
            now,
        );
        let gone = self.changes.follow(&self.inbox, &self.settling, now);
        if !gone.is_empty() {
            events.push(InboxEvent::ChangesGone(gone));
        }
        let (view, mut selected) = view::of(self);
        let main = self.main_area(view.main.clone(), now);
        self.view = InboxView {
            main,
            sessions_at: self.homes.rows(),
            ..view
        };
        // The selected row names another change, to which I did not go. What becomes of the others changes nothing.
        if let (Some(now), Some(before)) = (&mut selected, &self.said)
            && now.row == before.row
            && now.change != before.change
            && self.chosen == Chosen::ByMe
        {
            self.chosen = Chosen::ByItself;
            now.by = SelectedBy::Itself;
        }
        if let (Some(now), Some(before)) = (&selected, &mut self.said) {
            let has_none = &now.without_pull_request;
            before.without_pull_request.clone_from(has_none);
        }
        if selected != self.said {
            self.said.clone_from(&selected);
            events.push(InboxEvent::Selected(selected));
        }
        events
    }

    fn row_of(&self, workspace: &WorkspaceAddress) -> Option<String> {
        let title = workspace.to_string();
        let mut rows = arrange::every_row(&self.inbox);
        let is_it =
            |row: &&Row| row.adoption.is_none() && row.full_title.as_deref() == Some(&title);
        rows.find(is_it).map(|row| row.id.clone())
    }

    /// What the main area is about, when the selected tile is `selected`. While the one that I was on is not gone, it is
    /// about that one: its terminal and the keys in it stay.
    fn main_area(&self, selected: Option<OpenWorkspace>, now: Timestamp) -> Option<OpenWorkspace> {
        let stays = self.awaited_main().filter(|_| {
            let left = self.left.as_ref();
            left.is_some_and(|left| !self.settling.is_gone(left.at, now))
        });
        stays.cloned().or(selected).map(|main| OpenWorkspace {
            sessions: self.homes.at(&main.row, &main.sessions),
            ..main
        })
    }

    /// Lets the main area go on from a workspace that ended, once the inbox has no row for it: it does not come back.
    fn leave_what_ended(&mut self) {
        let main = self.awaited_main().and_then(|it| it.address.as_ref());
        if main.is_some_and(|it| self.ended.contains(it)) {
            self.left = None;
        }
        let mut ended = std::mem::take(&mut self.ended);
        ended.retain(|it| self.row_of(it).is_some());
        self.ended = ended;
    }

    /// What the main area is about, when that left the inbox by itself.
    fn awaited_main(&self) -> Option<&OpenWorkspace> {
        self.left.as_ref()?;
        let main = self.view.main.as_ref()?;
        (!self.has(main.row.as_str())).then_some(main)
    }

    /// When the inbox has to be told that [time passed](InboxInput::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let left = self.awaited_main().and(self.left.as_ref());
        let main = left.and_then(|left| self.settling.gone_at(left.at));
        main.into_iter()
            .chain(self.homes.wakes_at(&self.settling))
            .chain(self.changes.wakes_at(&self.settling))
            .chain(self.endings.wakes_at(&self.settling))
            .chain(self.adoptions.wakes_at(&self.settling))
            .chain(self.additions.wakes_at(&self.settling))
            .chain(self.rests_at())
            .chain(self.agents_hold_until)
            .min()
    }

    /// When I chose the selected row, while I may only be passing it.
    fn rests_at(&self) -> Option<Timestamp> {
        match self.chosen {
            Chosen::Passing { rests_at } => Some(rests_at),
            Chosen::ByMe | Chosen::ByItself => None,
        }
    }

    /// Whom a refresh at `now` asks, or nothing when it asks no source.
    pub fn asked(&self, now: Timestamp) -> Option<Asked> {
        asked(&self.inbox.sources, now)
    }

    /// What the window shows of the inbox now.
    pub fn view(&self) -> &InboxView {
        &self.view
    }

    /// The command that `key` runs while the keys are at `focus`. Escape runs none in the window when the inbox has
    /// nothing to close, so that something else may want it.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<InboxCommand> {
        match self.endings.is_asking() {
            true => bound_to(&QUESTION_KEYS, key, focus),
            false => commands::command_in(&self.view, key, focus),
        }
    }

    /// The commands of the inbox that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<InboxCommand>> {
        let mut commands = offered(COMMANDS, self);
        commands.extend(adding::commands(self));
        commands
    }

    /// The question whether a workspace ends, while it is open.
    pub fn question(&self) -> Option<QuestionView> {
        ending::view(self)
    }

    /// What the palette has of the inbox on `page` next to its commands: every workspace, session and pull request,
    /// its lines of Display options, or the worktrees of one project to adopt. Ages count until `now`: the streams may have
    /// said nothing for long.
    pub fn offers(&self, page: &Page, now: Timestamp) -> Vec<Offer<InboxCommand>> {
        offers::offers(self, page, now)
    }

    /// What a line of the palette says of the session `id`: what runs in it, and how it stands, in a word.
    pub fn stands(&self, id: &SessionId) -> (Symbol, &'static str) {
        let said = self.said_sessions();
        let stands = said.and_then(|said| said.stands(id));
        let word = stands.and_then(|it| it.says);
        (
            offers::symbol(said.and_then(|said| said.get(id))),
            word.unwrap_or_default(),
        )
    }

    pub(crate) fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    pub(crate) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn selected_by(&self) -> SelectedBy {
        match self.chosen {
            Chosen::ByMe => SelectedBy::Me,
            Chosen::Passing { .. } | Chosen::ByItself => SelectedBy::Itself,
        }
    }

    /// The heading that I selected, while the keys are at one.
    pub(crate) fn heading(&self) -> Option<&HeadingId> {
        self.heading.as_ref()
    }

    pub(crate) fn within(&self) -> &Within {
        &self.within
    }

    pub(crate) fn filter(&self) -> Filter {
        self.filter
    }

    pub(crate) fn hotline(&self) -> usize {
        self.hotline
    }

    /// Display options, as they are now.
    pub fn display(&self) -> DisplayOptions {
        self.display
    }

    pub(crate) fn adoptions(&self) -> &Adoptions {
        &self.adoptions
    }

    pub(crate) fn additions(&self) -> &Additions {
        &self.additions
    }

    pub(crate) fn endings(&self) -> &Endings {
        &self.endings
    }

    /// The row of the selected tile, for a command that acts on it. While the main area is still about one that left, the
    /// selected one is not what I look at, and there is none.
    pub(crate) fn open_tile(&self) -> Option<&Row> {
        if self.awaited_main().is_some() {
            return None;
        }
        let selected = self.selected()?;
        let mut items = self.apart.inbox.groups.iter().flat_map(|it| &it.rows);
        items.find_map(|item| {
            let mut tiles = tiles::of_item(item).into_iter();
            tiles
                .find(|tile| tile.opened(selected).is_some())
                .map(|tile| tile.row)
        })
    }

    /// The inbox, and apart from it the worktrees that are behind the line of their project.
    pub(crate) fn apart(&self) -> &Apart {
        &self.apart
    }

    /// The sessions of the machine, while somebody says them.
    fn said_sessions(&self) -> Option<&Sessions> {
        self.held_sessions.is_some().then_some(&self.sessions)
    }

    /// The sessions that no row names, once review said its rows: those of a row that is not stated yet, and those of
    /// none.
    pub(crate) fn sessions_in_no_row(&self) -> Vec<String> {
        let (Some(_), Some(said)) = (&self.held, self.said_sessions()) else {
            return Vec::new();
        };
        let named: HashSet<&SessionId> = arrange::every_row(&self.inbox)
            .flat_map(|row| row.sessions().map(|(id, _)| id))
            .collect();
        let in_no_row = said.all().filter(|it| !named.contains(&it.id));
        in_no_row.map(|it| it.terminal.clone()).collect()
    }

    fn put_the_selection_at(&mut self, row: Option<String>) {
        self.selected = row;
        if self.apart.changes_with(self.selected.as_deref()) {
            self.take_apart();
        }
    }

    fn take_apart(&mut self) {
        self.apart = Apart::of(&self.inbox, self.selected.as_deref());
    }

    pub(crate) fn search(&self) -> Option<&str> {
        self.search.as_deref()
    }

    /// The words of the search, or none without a search.
    pub(crate) fn words(&self) -> Vec<String> {
        self.search
            .as_deref()
            .map(arrange::words)
            .unwrap_or_default()
    }

    /// Every tile that is listed, also under a collapsed heading, in the order of the list, and the last line when it is
    /// there.
    fn selectable(&self) -> Vec<Selectable> {
        let words = self.words();
        let listing = self.listing(&words);
        let arranged = arrange::arranged(&self.apart.inbox, listing);
        let mut selectable = Vec::new();
        for (group, items) in &arranged.listed {
            for section in arrange::sections(group, items, listing) {
                let tiles = section.items.iter().flat_map(|item| tiles::of_item(item));
                selectable.extend(tiles.map(|tile| Selectable {
                    id: tile.row.id.clone(),
                    opens: tile.opens().iter().map(|row| row.id.clone()).collect(),
                    opens_first: tile.opens_first().id.clone(),
                    heading: Some(section.heading.clone()),
                    is_a_workspace: !tiles::has_no_workspace(tile.row),
                }));
            }
        }
        if arranged.left_out.0 > 0 {
            selectable.push(Selectable {
                id: LEFT_OUT.to_owned(),
                opens: vec![LEFT_OUT.to_owned()],
                opens_first: LEFT_OUT.to_owned(),
                heading: None,
                is_a_workspace: false,
            });
        }
        selectable
    }

    /// The lines that the keys go through, in the order of the list: the headings, the tiles that are drawn, and the
    /// last line when it is there.
    fn stops(&self) -> Vec<Stop> {
        let words = self.words();
        let listing = self.listing(&words);
        let arranged = arrange::arranged(&self.apart.inbox, listing);
        let groups = view::groups(self, &arranged, listing);
        let lines = groups.into_iter().flat_map(|group| group.lines);
        let stops = lines.map(|line| match line {
            LineView::Heading(heading) => Stop {
                is_here: heading.selected,
                at: At::Heading(heading.id),
            },
            LineView::Tile(tile) => Stop {
                is_here: tile.selected && self.heading.is_none(),
                at: At::Row(tile.id),
            },
        });
        let last = (arranged.left_out.0 > 0).then(|| Stop {
            is_here: self.selected.as_deref() == Some(LEFT_OUT) && self.heading.is_none(),
            at: At::Row(RowId::new(LEFT_OUT)),
        });
        stops.chain(last).collect()
    }

    /// The line that the keys are at, or none while nothing is listed.
    fn here(&self) -> Option<At> {
        let stops = self.stops();
        stops.into_iter().find(|stop| stop.is_here).map(|it| it.at)
    }

    /// The heading that the keys are at.
    fn heading_here(&self) -> Option<HeadingId> {
        match self.here()? {
            At::Heading(heading) => Some(heading),
            At::Row(_) => None,
        }
    }

    /// Puts the keys back at the selected tile when the heading they were at is not listed any more.
    fn leave_a_heading_that_is_gone(&mut self) {
        if self.heading.is_some() && self.heading_here().is_none() {
            self.heading = None;
        }
    }

    /// The one of `selectable` that is selected, and where it is among them.
    fn selected_among<'a>(&self, selectable: &'a [Selectable]) -> Option<(usize, &'a Selectable)> {
        let selected = self.selected.as_deref()?;
        selectable
            .iter()
            .enumerate()
            .find(|(_, it)| it.id == selected || it.opens.iter().any(|row| row == selected))
    }

    /// What decides which items are listed now, with `words` as the words of the search.
    pub(crate) fn listing<'a>(&'a self, words: &'a [String]) -> Listing<'a> {
        Listing {
            within: &self.within,
            filter: self.filter,
            show: self.display.show,
            changed_in: self.display.changed_in,
            words,
            sessions: &self.sessions,
            roll_ups: &self.roll_ups,
            said_sessions: self.said_sessions(),
            selected: self.selected.as_deref(),
            collapsed: &self.collapsed,
            now: self.now,
        }
    }

    /// Takes in a message of review. A change that is not later than what the inbox holds is left out,
    /// and so is one that comes before any snapshot.
    fn take(&mut self, message: InboxMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                if self.held.is_some_and(|held| held.run != snapshot.run) {
                    self.settling.restarted();
                }
                self.inbox = snapshot.state;
                self.held = Some(Held {
                    run: snapshot.run,
                    revision: snapshot.revision,
                });
            }
            StreamMessage::Change(change) => {
                let Some(held) = &mut self.held else {
                    return;
                };
                if change.revision > held.revision {
                    self.inbox.apply(change.change);
                    held.revision = change.revision;
                }
            }
        }
        self.settling.hear(&self.inbox.sources, self.now);
        self.take_apart();
        self.follow_the_roll_ups();
    }

    /// Takes in a message of the sessions, as [`take`](Self::take) does one of review.
    fn take_sessions(&mut self, message: SessionsMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.sessions.state(snapshot.state.sessions);
                self.agents_hold_until = None;
                self.held_sessions = Some(Held {
                    run: snapshot.run,
                    revision: snapshot.revision,
                });
            }
            StreamMessage::Change(change) => {
                let Some(held) = &mut self.held_sessions else {
                    return;
                };
                if change.revision > held.revision {
                    held.revision = change.revision;
                    match change.change {
                        SessionListChange::SessionChanged { session } => {
                            self.sessions.change(*session);
                        }
                        SessionListChange::SessionRemoved { id } => {
                            self.sessions.remove(&id);
                        }
                        SessionListChange::TerminalsChanged { .. } => {}
                    }
                }
            }
        }
        self.follow_the_roll_ups();
    }

    /// Forgets what the agent of each session did: nobody says it any more. The sessions stay, for a search and for their
    /// names.
    fn drop_the_agents(&mut self) {
        self.agents_hold_until = None;
        self.sessions.drop_the_agents();
        self.roll_ups = RollUps::default();
        self.follow_the_roll_ups();
    }

    fn follow_the_roll_ups(&mut self) {
        let selected = self.selected.as_deref();
        self.roll_ups.follow(&self.inbox, &self.sessions, selected);
    }

    fn run(&mut self, command: InboxCommand, events: &mut Vec<InboxEvent>) {
        match command {
            InboxCommand::NextRow => self.step(1, events),
            InboxCommand::PreviousRow => self.step(-1, events),
            InboxCommand::NextWorkspace => self.step_over_the_headings(Way::On, events),
            InboxCommand::PreviousWorkspace => self.step_over_the_headings(Way::Back, events),
            InboxCommand::GoTo { row } => self.go_there(row.as_str(), events),
            InboxCommand::GoToSession { row, session } => {
                self.go_there(row.as_str(), events);
                events.push(InboxEvent::SessionChosen(session));
            }
            InboxCommand::OpenSessionMenu { row, session, at } => {
                self.go_there(row.as_str(), events);
                events.push(InboxEvent::SessionChosen(session.clone()));
                events.push(InboxEvent::SessionMenuAsked { session, at });
            }
            InboxCommand::GoToChanges { row } => {
                self.go_there(row.as_str(), events);
                events.push(InboxEvent::ChangesChosen);
            }
            InboxCommand::GoToChange { change } => match self.row_with(&change) {
                Some(row) => {
                    self.go_there(&row, events);
                    events.push(InboxEvent::ChangesChosen);
                }
                None => {
                    events.push(InboxEvent::Say(has_no_row(&change)));
                    events.push(InboxEvent::ChangeNotListed(change));
                }
            },
            InboxCommand::SelectRow { row } => {
                if let Some(chosen) = self.opened_by(&row) {
                    self.select(chosen);
                }
            }
            InboxCommand::NextRepository => {
                let selectable = self.selectable();
                let next = self.selected_among(&selectable).and_then(|(_, tile)| {
                    let at = tile
                        .opens
                        .iter()
                        .position(|it| Some(it) == self.selected.as_ref())?;
                    (tile.opens.len() > 1).then(|| tile.opens[(at + 1) % tile.opens.len()].clone())
                });
                if let Some(next) = next {
                    self.select(next);
                    events.push(InboxEvent::ChangesChosen);
                }
            }
            InboxCommand::OpenSearch => {
                self.search.get_or_insert_default();
                events.push(InboxEvent::SearchEntered);
            }
            InboxCommand::Search { query } => {
                // A search that starts with its words was typed into the field, so the keys are there.
                if self.search.is_none() {
                    events.push(InboxEvent::SearchEntered);
                }
                // The field also says what the state has put in it.
                if self.search.as_ref() != Some(&query) {
                    self.stay_where_i_go();
                }
                self.search_for(Some(query));
            }
            InboxCommand::KeepSearch => {
                if let Some(query) = &self.search {
                    if arrange::words(query).is_empty() {
                        self.search = None;
                    }
                    events.push(InboxEvent::SearchLeft);
                }
            }
            InboxCommand::CloseSearch => {
                self.search_for(None);
                events.push(InboxEvent::SearchLeft);
            }
            InboxCommand::Show { filter } => {
                self.keeping_the_selection(|inbox| inbox.filter = filter);
            }
            InboxCommand::ToggleInbox => {
                let filter = match self.filter {
                    Filter::All => Filter::Inbox,
                    Filter::Inbox => Filter::All,
                };
                self.keeping_the_selection(|inbox| inbox.filter = filter);
            }
            InboxCommand::SelectHeading { heading } => self.go_to(heading),
            InboxCommand::ToggleHeading { heading } => self.toggle(heading),
            InboxCommand::ToggleSelectedHeading => {
                if let Some(heading) = self.heading_here() {
                    self.toggle(heading);
                }
            }
            InboxCommand::CollapseOrLeave => match self.here() {
                Some(At::Heading(heading)) => self.fold(heading, Folding::Collapsed),
                Some(At::Row(_)) => {
                    let selectable = self.selectable();
                    let selected = self.selected_among(&selectable);
                    if let Some(heading) = selected.and_then(|(_, tile)| tile.heading.clone()) {
                        self.go_to(heading);
                    }
                }
                None => {}
            },
            InboxCommand::Expand => {
                if let Some(heading) = self.heading_here() {
                    self.fold(heading, Folding::Expanded);
                }
            }
            InboxCommand::CountUnread { counts } => {
                if counts != self.display.unread_counts {
                    self.display.unread_counts = counts;
                    events.push(InboxEvent::DisplayOptionsChanged(self.display));
                }
            }
            InboxCommand::ChangeIn { changed_in } => self.change_in(changed_in, events),
            InboxCommand::OpenSelected => match self.here() {
                Some(At::Heading(heading)) => self.toggle(heading),
                Some(At::Row(row)) if row.as_str() == LEFT_OUT => {
                    if let Some(wider) = self.display.changed_in.wider() {
                        self.change_in(wider, events);
                    }
                }
                Some(At::Row(_)) => events.push(InboxEvent::Entered),
                None => {}
            },
            InboxCommand::StartWork => {
                let heading = self.heading_here().or_else(|| self.heading_over_the_open());
                Self::start_work(heading, events);
            }
            InboxCommand::StartWorkBesideTheOpen => {
                Self::start_work(self.heading_over_the_open(), events);
            }
            InboxCommand::StartWorkUnder { heading } => Self::start_work(Some(heading), events),
            InboxCommand::OpenNotAdopted { group } => self.open_not_adopted(&group, events),
            InboxCommand::OpenHotline => events.push(InboxEvent::HotlineAsked),
            InboxCommand::OpenNotAdoptedHere => {
                if let Some(group) = view::group_of_the_key(&self.view.groups) {
                    self.open_not_adopted(&group.id.clone(), events);
                }
            }
            InboxCommand::ChooseWorktree { row } => {
                if let Some(chosen) = self.apart.worktree(row.as_str()) {
                    self.adopt(chosen, events);
                }
            }
            InboxCommand::AddRepository {
                workspace,
                repository,
            } => {
                if adding::may_add(self, &workspace, &repository) {
                    let over = self.additions.ask(workspace.clone(), repository.clone());
                    events.extend(over.map(InboxEvent::Unsay));
                    events.push(InboxEvent::RepositoryChosen {
                        workspace,
                        repository,
                    });
                }
            }
            InboxCommand::AskToEnd { end } => {
                if let Some(workspace) = ending::may_end(self) {
                    events.extend(self.endings.open(workspace, end));
                }
            }
            InboxCommand::InTheQuestion(command) => events.extend(self.endings.run(command)),
            InboxCommand::ShowItems { show } => {
                if show != self.display.show {
                    self.keeping_the_selection(|inbox| inbox.display.show = show);
                    events.push(InboxEvent::DisplayOptionsChanged(self.display));
                }
            }
        }
    }

    /// Asks for the page of the worktrees of `group`, when its line is in the list.
    fn open_not_adopted(&mut self, group: &str, events: &mut Vec<InboxEvent>) {
        let has_a_line = |it: &GroupView| it.id == group && it.not_adopted.is_some();
        if !self.view.groups.iter().any(has_a_line) {
            return;
        }
        let query = match self.words().is_empty() {
            true => String::new(),
            false => self.search.clone().unwrap_or_default(),
        };
        if let Some(group) = self.apart.inbox.group(group) {
            let page = offers::page_of_not_adopted(group);
            events.push(InboxEvent::PageAsked { page, query });
        }
    }

    /// Says which worktree I chose to adopt, unless that one is being adopted already.
    fn adopt(&mut self, chosen: Worktree, events: &mut Vec<InboxEvent>) {
        let row = chosen.line.row;
        if self.adoptions.may_ask(row.as_str()) {
            let directory = chosen.directory;
            let over = self
                .adoptions
                .ask(row.as_str(), chosen.line.name, directory.clone());
            events.extend(over.map(InboxEvent::Unsay));
            events.push(InboxEvent::WorktreeChosen { row, directory });
        }
    }

    /// Selects the worktree that I chose, `row`, when the list has a tile for it. It reads nothing: choosing one to
    /// adopt is not looking at what changed in it.
    fn select_the_chosen(&mut self, row: String, events: &mut Vec<InboxEvent>) {
        if self.goes_to(row) {
            self.expand_around_the_selection();
            self.left = None;
            self.heading = None;
            events.push(InboxEvent::ShowSelected);
        }
    }

    /// Puts the selection at the tile of `row` by itself, and says whether that is listed. It stays where it is
    /// otherwise.
    fn goes_to(&mut self, row: String) -> bool {
        let before = self.selected.clone();
        self.put_the_selection_at(Some(row.clone()));
        let selectable = self.selectable();
        let tile = selectable
            .iter()
            .find(|it| it.id == row || it.opens.contains(&row));
        let Some(tile) = tile else {
            self.put_the_selection_at(before);
            return false;
        };
        if !tile.opens.contains(&row) {
            self.put_the_selection_at(Some(tile.opens_first.clone()));
        }
        self.chosen = Chosen::ByItself;
        true
    }

    /// Lists what is within `within` alone, and puts the keys back at the selected tile, or at the first workspace when
    /// that one is not listed any more.
    fn list_within(&mut self, within: Within, events: &mut Vec<InboxEvent>) {
        if within == self.within {
            return;
        }
        self.within = within;
        self.heading = None;
        let selectable = self.selectable();
        if self.selected_among(&selectable).is_some() {
            return;
        }
        let first = selectable
            .iter()
            .find(|it| it.is_a_workspace)
            .or_else(|| selectable.first());
        self.chosen = Chosen::ByItself;
        self.put_the_selection_at(first.map(|it| it.opens_first.clone()));
        events.push(InboxEvent::ShowSelected);
    }

    /// Lists the items that changed in `changed_in`, and says so when that is another window.
    fn change_in(&mut self, changed_in: ChangedIn, events: &mut Vec<InboxEvent>) {
        if changed_in != self.display.changed_in {
            self.keeping_the_selection(|inbox| inbox.display.changed_in = changed_in);
            events.push(InboxEvent::DisplayOptionsChanged(self.display));
        }
    }

    /// Goes `by` lines on in the list, and stops at its ends. With nothing selected, it selects the first tile.
    fn step(&mut self, by: isize, events: &mut Vec<InboxEvent>) {
        let mut stops = self.stops();
        let Some(last) = stops.len().checked_sub(1) else {
            return;
        };
        let next = match stops.iter().position(|stop| stop.is_here) {
            Some(at) => {
                let next = at.saturating_add_signed(by).min(last);
                if next == at {
                    // Nothing moves, and I may have scrolled away from it.
                    events.push(InboxEvent::ShowSelected);
                }
                next
            }
            None => {
                let is_a_row = |stop: &Stop| matches!(stop.at, At::Row(_));
                stops.iter().position(is_a_row).unwrap_or(0)
            }
        };
        match stops.swap_remove(next).at {
            At::Heading(heading) => self.go_to(heading),
            At::Row(row) => self.pass(&row),
        }
    }

    /// Goes to the tile that comes after the line that the keys are at, or before it.
    fn step_over_the_headings(&mut self, way: Way, events: &mut Vec<InboxEvent>) {
        let stops = self.stops();
        let tile = |stop: &Stop| match &stop.at {
            At::Row(row) if row.as_str() != LEFT_OUT => Some(row.clone()),
            At::Row(_) | At::Heading(_) => None,
        };
        let next = match (stops.iter().position(|stop| stop.is_here), way) {
            (Some(here), Way::On) => stops[here + 1..].iter().find_map(tile),
            (Some(here), Way::Back) => stops[..here].iter().rev().find_map(tile),
            (None, _) => stops.iter().find_map(tile),
        };
        match next {
            Some(row) => self.pass(&row),
            None => events.push(InboxEvent::ShowSelected),
        }
    }

    /// The row that names `change`.
    fn row_with(&self, change: &ChangeRef) -> Option<String> {
        // Two workspaces may have it, and I stay at mine, or go to one under it.
        view::repository_of_the_open_tile(self, change).or_else(|| {
            let mine = view::open_tile(self).map(|tile| arrange::with_rows_under(tile.row));
            let mine = mine.into_iter().flatten();
            let mut rows = mine.chain(arrange::every_row(&self.inbox));
            let row = rows.find(|it| it.change_ref().as_ref() == Some(change));
            row.map(|it| it.id.clone())
        })
    }

    /// Selects the tile of `row`, which I chose somewhere else than in the list. What keeps it out of the list gives
    /// way, as little as it takes.
    fn go_there(&mut self, row: &str, events: &mut Vec<InboxEvent>) {
        if !self.has(row) {
            return;
        }
        // The tile that I am on stays at the repository it is at.
        let selectable = self.selectable();
        let is_open = self
            .selected_among(&selectable)
            .is_some_and(|(_, tile)| tile.id == row);
        let row = match &self.selected {
            Some(selected) if is_open => selected.clone(),
            _ => row.to_owned(),
        };
        let mut groups = self.inbox.groups.iter();
        let is_in = |group: &&Group| {
            let mut rows = group.rows.iter().flat_map(arrange::with_rows_under);
            rows.any(|it| it.id == row)
        };
        if let Some(group) = groups.find(is_in)
            && !arrange::is_within(group, &self.within)
        {
            let project = arrange::project_of(&group.id);
            self.within = Within::Everything;
            events.push(InboxEvent::WentOutside { project });
        }
        let was_searching = self.search.is_some();
        let mut is_there = self.goes_to(row.clone());
        if !is_there && self.search.take().is_some() {
            is_there = self.goes_to(row.clone());
        }
        if !is_there && self.filter != Filter::All {
            self.filter = Filter::All;
            is_there = self.goes_to(row.clone());
        }
        if !is_there && self.display.show != Show::Everything {
            self.display.show = Show::Everything;
            events.push(InboxEvent::DisplayOptionsChanged(self.display));
            is_there = self.goes_to(row);
        }
        if is_there && let Some(row) = self.selected.clone() {
            self.select(row);
            events.push(InboxEvent::ShowSelected);
        }
        if was_searching {
            self.search
                .take_if(|query| arrange::words(query).is_empty());
            // The keys go to the list, where I am now.
            events.push(InboxEvent::SearchLeft);
        }
    }

    /// Puts the keys at `heading`, when it is listed. The selected tile stays selected.
    fn go_to(&mut self, heading: HeadingId) {
        let is_it = |stop: &Stop| stop.at == At::Heading(heading.clone());
        if self.stops().iter().any(is_it) {
            self.stay_where_i_go();
            self.left = None;
            self.heading = Some(heading);
        }
    }

    /// Whether the selection goes by itself to a workspace that I asked for, once the inbox has it.
    pub fn is_to_select(&self) -> bool {
        self.awaited.is_some() || self.adoptions.are_to_select()
    }

    /// I went somewhere myself, or type there: nothing that comes later takes the selection from there.
    fn stay_where_i_go(&mut self) {
        self.adoptions.leave_the_selection();
        self.awaited = None;
    }

    /// Says that I want to start work under `heading`. One that is no project's names no place: work starts in a
    /// project.
    fn start_work(heading: Option<HeadingId>, events: &mut Vec<InboxEvent>) {
        let place = heading.as_ref().and_then(arrange::place_of);
        let (project, folders) = place.unzip();
        events.push(InboxEvent::WorkAsked {
            project,
            folders: folders.unwrap_or_default(),
        });
    }

    /// The heading over the open workspace.
    fn heading_over_the_open(&self) -> Option<HeadingId> {
        arrange::heading_over(&self.inbox, self.selected.as_deref()?)
    }

    fn toggle(&mut self, heading: HeadingId) {
        let folding = match self.collapsed.contains(&heading) {
            true => Folding::Expanded,
            false => Folding::Collapsed,
        };
        self.fold(heading, folding);
    }

    /// Collapses `heading` or expands it, when it can be. The keys go to a heading that hides the tile they are at.
    fn fold(&mut self, heading: HeadingId, folding: Folding) {
        let mut headings = self.view.groups.iter().flat_map(GroupView::headings);
        let is_it = |it: &HeadingView| it.id == heading && it.folding.is_some();
        if !headings.any(is_it) {
            return;
        }
        match folding {
            Folding::Expanded => {
                self.collapsed.remove(&heading);
            }
            Folding::Collapsed => {
                let selectable = self.selectable();
                let selected = self.selected_among(&selectable);
                let hides_it =
                    selected.is_some_and(|(_, it)| it.heading.as_ref() == Some(&heading));
                self.collapsed.insert(heading.clone());
                if hides_it && self.heading.is_none() {
                    self.heading = Some(heading);
                }
            }
        }
    }

    /// The row to select for the tile that `row` names, or for the tile that has the repository that `row` names, at
    /// that repository.
    fn opened_by(&self, row: &RowId) -> Option<String> {
        let selectable = self.selectable();
        let is_at = |it: &Selectable| {
            let selected = self.selected.as_ref()?;
            it.opens.contains(selected).then(|| selected.clone())
        };
        selectable.iter().find_map(|it| {
            if it.opens.iter().any(|opens| opens == row.as_str()) {
                Some(row.as_str().to_owned())
            } else if it.id == row.as_str() {
                Some(is_at(it).unwrap_or_else(|| it.opens_first.clone()))
            } else {
                None
            }
        })
    }

    /// Selects the listed row that I chose.
    fn select(&mut self, row: String) {
        self.come_to(row);
        self.chosen = Chosen::ByMe;
    }

    /// Selects the tile of `row`, which a key brought me to on my way through the list. One that I am on already stays
    /// as it was chosen.
    fn pass(&mut self, row: &RowId) {
        let Some(row) = self.opened_by(row) else {
            return;
        };
        let stays = self.selected.as_ref() == Some(&row) && self.chosen != Chosen::ByItself;
        self.come_to(row);
        if !stays {
            let rests_at = self.now + RESTS_AFTER;
            self.chosen = Chosen::Passing { rests_at };
        }
    }

    fn come_to(&mut self, row: String) {
        self.stay_where_i_go();
        self.left = None;
        self.put_the_selection_at(Some(row));
        self.expand_around_the_selection();
        self.heading = None;
    }

    /// Searches for `query`, or ends the search. A search looks under the headings I collapsed, so when its last word
    /// goes, also while the field stays open, the one over the tile it is on is expanded.
    fn search_for(&mut self, query: Option<String>) {
        let was_searching = !self.words().is_empty();
        self.keeping_the_selection(|inbox| inbox.search = query);
        let ended = was_searching && self.words().is_empty();
        if ended && self.heading.is_none() {
            self.expand_around_the_selection();
        }
    }

    /// Expands the heading over the selected row, so that the row is drawn.
    fn expand_around_the_selection(&mut self) {
        let heading = self
            .selected
            .as_deref()
            .and_then(|row| arrange::heading_over(&self.inbox, row));
        if let Some(heading) = heading {
            self.collapsed.remove(&heading);
        }
    }

    /// Changes the inbox at `now`, and keeps the selection on its row, also when that goes to another group. When it is
    /// gone from the one before it is in the other, the selection goes back to it once it is there.
    fn following_the_selected_row(&mut self, now: Timestamp, change: impl FnOnce(&mut Self)) {
        let was = self.selected.clone().filter(|row| self.has(row));
        self.keeping_the_selection(|inbox| {
            inbox.now = now;
            change(inbox);
        });
        let settling = &self.settling;
        self.left
            .take_if(|it| settling.is_gone(it.at, now) && now - it.at > COMES_BACK_WITHIN);
        if let Some(row) = was.filter(|row| !self.has(row)) {
            // The one that took its place may be on its way too, and I was not on that one.
            self.left.get_or_insert(Left { row, at: now });
        }
        let is_back = self.left.as_ref().is_some_and(|it| self.has(&it.row));
        if is_back && let Some(left) = self.left.take() {
            self.goes_to(left.row);
        }
    }

    /// Whether the inbox has `row`, listed or not.
    fn has(&self, row: &str) -> bool {
        arrange::every_row(&self.inbox).any(|it| it.id == row)
    }

    /// Changes what is listed, and keeps the selection on its tile, at its repository.
    /// When the tile has that repository no more, it is at the one it opens first. When the tile is not listed any more,
    /// the selection goes to the tile that took its place, and to the last one when it was the last. With nothing
    /// selected, the first tile is.
    fn keeping_the_selection(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.selectable();
        let was = self
            .selected_among(&before)
            .map(|(at, tile)| (at, tile.id.clone()));
        change(self);
        let selectable = self.selectable();
        let is_open = |it: &Selectable| {
            self.selected
                .as_ref()
                .is_some_and(|row| it.opens.contains(row))
        };
        if selectable.iter().any(is_open) {
            return;
        }
        self.chosen = Chosen::ByItself;
        let Some(last) = selectable.len().checked_sub(1) else {
            self.put_the_selection_at(None);
            return;
        };
        let stays = was
            .as_ref()
            .and_then(|(_, id)| selectable.iter().find(|it| it.id == *id));
        let at = was.as_ref().map_or(0, |(at, _)| *at).min(last);
        self.put_the_selection_at(Some(stays.unwrap_or(&selectable[at]).opens_first.clone()));
    }
}

/// Which way I go through the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    On,
    Back,
}

/// A line that the keys can be at.
#[derive(Debug, PartialEq, Eq)]
enum At {
    Heading(HeadingId),
    /// The tile that this row is, or the last line.
    Row(RowId),
}

/// One of the lines that the keys go through.
struct Stop {
    at: At,
    is_here: bool,
}

/// Something of the list that the window can show: a tile, or the last line.
struct Selectable {
    id: String,
    /// The rows it can open.
    opens: Vec<String>,
    /// The row it opens when it is selected.
    opens_first: String,
    /// The heading that a tile is under.
    heading: Option<HeadingId>,
    /// Whether it is no pull request alone, and not the last line.
    is_a_workspace: bool,
}
