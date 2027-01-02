//! What the window shows of the inbox now, worked out from its state: plain values that the view draws.

use std::collections::BTreeMap;

use komrade_hq_shell::{
    ChangeRef, OpenWorkspace, RowId, SessionName, ShownWorktree, Timestamp, Within, WorkspaceKind,
};
use komrade_kernel::SessionId;
use komrade_review_api::{
    Adoption, Attachment, Checks, Group, Inbox, Looked, ReadState, Row, Source, SourceKind,
    SourceStatus,
};
use komrade_sessions_api::{Agent, AgentCli, Session, TerminalState};

use crate::adding;
use crate::adopting::Adoptions;
use crate::apart::Apart;
use crate::arrange::{
    self, Arranged, Attached, ChangedIn, DisplayOptions, Filter, Folding, HeadingId, Listing,
    Section, Show, Waiting,
};
use crate::sessions::Sessions;
use crate::signs::{self, Sign};
use crate::state::{InboxState, LEFT_OUT, SelectedRow};
use crate::tiles::{self, Tile, Under};
use crate::words;

/// The list as the window shows it, and what it says of the selected row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxView {
    /// What the main area is about: the selected tile, with its sessions. One that left the inbox by itself is so for
    /// a moment more, because it may be on its way back.
    pub main: Option<OpenWorkspace>,
    /// The row that each session is at, also of the ones that are not listed.
    pub sessions_at: BTreeMap<SessionId, RowId>,
    /// The agent of each session and what it asks of me, while somebody says it. A session with neither is not here.
    pub agents: BTreeMap<SessionId, AgentView>,
    /// How many repositories the selected tile has to go through. One that is the row of the one it has counts none.
    pub repositories: usize,
    pub filter: Filter,
    /// How many items need me, with the search and Display options as they are. `Inbox` lists them, and the selected
    /// one.
    pub need_me: usize,
    /// How many wait for my answer in every project, whatever the list keeps. It is the number of the word `Hotline`.
    pub hotline: usize,
    /// How many need me in every project, also in those that the list is not about.
    pub waiting: Waiting,
    /// How many items `All` lists, with the search and Display options as they are.
    pub all: usize,
    /// Display options, as they are now.
    pub display: DisplayOptions,
    /// The row of the workspace that the window shows, when the selected tile is one.
    pub open: Option<RowId>,
    /// The last line of the list, while the time filter leaves an item out.
    pub left_out: Option<LeftOut>,
    /// The search, while there is one.
    pub search: Option<SearchView>,
    /// The groups that have something to list: the projects, and then the rest, each by its
    /// name.
    pub groups: Vec<GroupView>,
    /// Why no group is listed, when none is. That nothing needs me is also said over the selected item, which `Inbox`
    /// lists all the same.
    pub empty: Option<Empty>,
    /// The sources of the inbox that are not current, or every one while the inbox has no row: they say why.
    pub sources: Vec<Source>,
    /// The sessions of the machine that no row names, by their terminals. They are said below the list, so none of
    /// its tiles moves when one starts.
    pub sessions_in_no_row: Vec<String>,
}

/// What runs in a session, and what it asks of me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentView {
    /// None for a plain shell, and while nobody says what runs there.
    pub cli: Option<AgentCli>,
    pub sign: Option<Sign>,
}

/// The last line of the list: what the time filter leaves out, which Enter on it widens one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftOut {
    /// How many items are not shown.
    pub items: usize,
    /// How many of them are unread.
    pub unread: usize,
    /// The window of time they are older than.
    pub changed_in: ChangedIn,
    pub selected: bool,
}

/// The dot of an unread item, with how many things are new when review knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dot {
    pub new: Option<u32>,
}

/// The search of the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchView {
    pub query: String,
}

/// Why the list is empty, or what is missing in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// No project is declared. The list may have the pull requests of repositories all the same.
    NoProject,
    /// The daemon has not looked everywhere yet, and names no project so far.
    LookingForProjects,
    /// The inbox has no row, and its sources say why when they are not current.
    NoRows,
    /// No project has a workspace, and there are worktrees to adopt: the list has the line that they are behind.
    NoneAdopted,
    /// There are rows, and none in the projects that the list is about.
    NothingHere,
    /// There are rows, and the search or Display options keep none.
    NoneKept,
    /// There are rows, and none of them needs me: `Inbox` lists the selected item, or nothing.
    NothingNeedsMe,
}

/// One group of the list, with its lines in the order they are drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    pub id: String,
    /// Its headings, each before the tiles under it.
    pub lines: Vec<LineView>,
    /// The line at its end, which the worktrees are behind that nobody adopted and in which nothing goes on.
    pub not_adopted: Option<NotAdoptedView>,
}

/// The line of a project that its worktrees are behind that are not adopted. It is no tile: it is never selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAdoptedView {
    /// How many there are, or how many of them the search of the inbox finds.
    pub worktrees: usize,
    /// The dot of a line with an unread worktree behind it.
    pub dot: Option<Dot>,
    /// The worktrees behind it that are being adopted, by their names.
    pub adopting: Vec<String>,
    /// Whether its worktrees are the ones that the key opens the palette on.
    pub by_key: bool,
}

impl GroupView {
    /// Its headings, in their order.
    pub fn headings(&self) -> impl Iterator<Item = &HeadingView> {
        self.lines.iter().filter_map(|line| match line {
            LineView::Heading(heading) => Some(heading),
            LineView::Tile(_) => None,
        })
    }

    /// Its tiles that are drawn, without the headings.
    pub fn tiles(&self) -> impl Iterator<Item = &TileView> {
        self.lines.iter().filter_map(|line| match line {
            LineView::Tile(tile) => Some(tile),
            LineView::Heading(_) => None,
        })
    }
}

/// One line of a group: a heading, or a tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineView {
    Heading(HeadingView),
    Tile(TileView),
}

/// A heading: the title of a group with the folders below it as one path, over the tiles that are directly in there.
/// It is selected as a tile is, and has nothing to read or to open of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingView {
    pub id: HeadingId,
    /// Its path, name by name, the title of the group first.
    pub path: Vec<String>,
    /// The letter that marks the first heading of a group.
    pub mark: Option<char>,
    /// Whether the keys are at it. The tile that was selected before stays so.
    pub selected: bool,
    /// Whether what is under it is drawn, or none when there is nothing to collapse: nothing is under it, or a search
    /// lists what it finds under every heading.
    pub folding: Option<Folding>,
    /// How many workspaces are under it, also while it is collapsed. A pull request with no workspace is none.
    pub count: usize,
    /// Whether work can be started under it: it is of a project.
    pub starts_work: bool,
    /// The dot of a collapsed heading with something under it that needs me. Under an expanded one the tiles show their own.
    pub dot: Option<Dot>,
}

/// One tile of the list: a workspace, a worktree, or a pull request that has neither. It shows what it has, and nothing
/// it lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileView {
    pub id: RowId,
    pub selected: bool,
    pub kind: TileKind,
    /// Where it hangs, when it is under another tile. It is drawn one step in, however deep it is.
    pub hangs: Option<Hangs>,
    /// How it came to be under the other, and what that one is called.
    pub under: Option<UnderView>,
    pub icon: RowIcon,
    /// The sign of its session that needs me most, which stands in the place of the icon.
    pub sign: Option<Sign>,
    pub title: String,
    /// The dot of a tile that is unread, for the head that counts, with what is new in all of its repositories.
    pub dot: Option<Dot>,
    /// Its pull requests, one line each, and with several repositories a line for each of them.
    pub lines: Vec<ChangeLine>,
    /// The branch it has checked out, when no pull request and not its title says it.
    pub branch: Option<String>,
    /// Its sessions, one line each, or none while the sessions of the machine are not followed.
    pub sessions: Vec<TileSession>,
    pub badges: Vec<String>,
    /// How many stamps on its changes an agent answered, which wait for me.
    pub answered: u32,
    /// Whether a search found it outside the window of time, which lists it all the same.
    pub outside: bool,
}

/// What a tile is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileKind {
    /// A workspace, or a worktree where there is no project.
    Workspace,
    /// A worktree in a project that nobody adopted, and in which something goes on.
    NotAdopted,
    /// One of those that is being adopted.
    Adopting,
    /// A pull request or a branch that no workspace and no worktree here has.
    NoWorkspace,
}

impl TileKind {
    /// Whether it has files on this machine.
    pub fn is_here(self) -> bool {
        match self {
            Self::Workspace | Self::NotAdopted | Self::Adopting => true,
            Self::NoWorkspace => false,
        }
    }
}

/// Where a tile hangs on the line that comes down from the first of its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hangs {
    /// More tiles of the item follow.
    Between,
    Last,
}

/// How a tile came to be under another, and what that one is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderView {
    pub how: Under,
    pub of: String,
}

/// One repository of a tile: its pull request, or its name when it has none, with how it stands when the tile has
/// several: `widgets, no changes yet`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeLine {
    /// What a click on it selects.
    pub id: RowId,
    /// Whether it is the one that the selected tile is at.
    pub opened: bool,
    pub icon: RowIcon,
    /// How its pull request is called: `kp#13`, or `#13` when its repository has no code.
    pub number: Option<String>,
    pub title: String,
    pub unread: bool,
    /// How the checks of its pull request stand, when it has one and its forge says them.
    pub checks: Option<ChecksMark>,
}

/// One session of a tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileSession {
    pub id: SessionId,
    /// What it is called in its workspace: `claude`.
    pub name: String,
    /// What it was started for, on one line, when somebody said so.
    pub about: Option<String>,
    /// What its line says of how it stands, or none when `terminal` is none.
    pub stands: Option<Stands>,
    /// How its terminal stands, or none when the sessions of the machine do not name it, as when it is only just started.
    pub terminal: Option<TerminalView>,
}

/// How the line of a session says how it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stands {
    /// In a word, or nothing for a session that runs and of which nothing is to be said.
    pub says: Option<&'static str>,
    pub tone: Tone,
    /// Since when: what its agent does, or that it is there while it runs.
    pub since: Option<Timestamp>,
}

/// What the colour of that word says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The same as this sign of its agent.
    Sign(Sign),
    /// Its directory is gone, or out of reach.
    Lost,
    /// Nothing.
    Quiet,
}

impl Stands {
    /// How `session` stands by its agent and its terminal.
    pub(crate) fn of(session: &Session) -> Self {
        let says = words::stands(session.agent, session.state);
        let speaks = |agent: &Agent| words::agent(agent.status).is_some();
        let does = session.agent.map(|agent| agent.since);
        let sign = session.agent.and_then(|agent| Sign::of(agent.status));
        let (tone, since) = match session.state {
            TerminalState::Gone | TerminalState::Unreachable => (Tone::Lost, None),
            TerminalState::Live => (
                sign.map_or(Tone::Quiet, Tone::Sign),
                does.or(Some(session.started_at)),
            ),
            TerminalState::Down | TerminalState::Unknown => {
                let said = session.agent.filter(speaks).and(does);
                (sign.map_or(Tone::Quiet, Tone::Sign), said)
            }
        };
        Self { says, tone, since }
    }
}

/// How the terminal of a session stands, and since when the session is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalView {
    pub state: TerminalState,
    pub started_at: Timestamp,
}

/// What a row is, as its icon says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowIcon {
    /// It has a pull request that is open.
    PullRequest,
    /// It has a pull request that is a draft.
    Draft,
    /// It has a session, and no pull request.
    Session,
    /// It names a branch, and has no pull request and no session.
    Branch,
    /// It has a worktree, and nothing of the above.
    Worktree,
    /// It has nothing attached that has an icon.
    Plain,
}

/// How the checks of a pull request stand, as one mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksMark {
    Passed,
    /// At least one is still running, and none failed.
    Running,
    /// At least one failed.
    Failed,
    /// It has no check.
    NoChecks,
}

/// What is known of the projects, whichever of them the list is about.
enum Projects {
    Declared,
    /// The daemon looked, and none is declared.
    NoneDeclared,
    /// It has not looked everywhere yet, and names none so far.
    LookedFor,
    /// Who states the rows says nothing, or nothing current.
    NotKnown,
}

impl Projects {
    fn of(inbox: &Inbox) -> Self {
        let mut groups = inbox.groups.iter();
        if groups.any(|it| arrange::project_of(&it.id).is_some()) {
            return Self::Declared;
        }
        let mut known = Self::NotKnown;
        for source in &inbox.sources {
            let looked = match source.kind {
                SourceKind::Rows { looked } => looked,
                SourceKind::Forge | SourceKind::Unknown => continue,
            };
            known = match (&source.status, looked, known) {
                (SourceStatus::Waiting | SourceStatus::Old { .. }, _, _) => return Self::NotKnown,
                (SourceStatus::Current { .. }, Looked::NotEverywhere, _)
                | (SourceStatus::Current { .. }, _, Self::LookedFor) => Self::LookedFor,
                (SourceStatus::Current { .. }, Looked::WhereItCould | Looked::Everywhere, _) => {
                    Self::NoneDeclared
                }
            };
        }
        known
    }
}

/// Whether one of the projects that the list is about has a workspace, whatever the list leaves out.
fn has_a_workspace(inbox: &Inbox, within: &Within) -> bool {
    let groups = inbox.groups.iter();
    let of_projects =
        groups.filter(|it| arrange::project_of(&it.id).is_some() && arrange::is_within(it, within));
    let mut rows = of_projects.flat_map(|group| &group.rows);
    rows.any(|row| match row.adoption {
        Some(Adoption::NotAdopted) => false,
        None => !tiles::has_no_workspace(row),
    })
}

/// What the window shows of `inbox`, and its selected row as the rest of the app knows it.
pub(crate) fn of(inbox: &InboxState) -> (InboxView, Option<SelectedRow>) {
    let words = inbox.words();
    let display = inbox.display();
    let listing = inbox.listing(&words);
    let apart = inbox.apart();
    let arranged = arrange::arranged(&apart.inbox, listing);
    let listed = &arranged.listed;
    let (items_left_out, unread_left_out) = arranged.left_out;
    let groups = groups(inbox, &arranged, listing);
    let rows_in_the_inbox = arrange::every_row(inbox.inbox()).count();
    let within = inbox.within();
    let mut listed_groups = apart
        .inbox
        .groups
        .iter()
        .filter(|it| arrange::is_within(it, within));
    let some_are_behind = listed_groups.any(|group| apart.count(&group.id) > 0);
    let mut listed_groups = inbox
        .inbox()
        .groups
        .iter()
        .filter(|it| arrange::is_within(it, within));
    let nothing_is_here = listed_groups.all(|group| group.rows.is_empty());
    // The search and Display options keep something, or a line would, and they leave out nothing that needs me.
    let nothing_needs_me = inbox.filter() == Filter::Inbox
        && arranged.need_me == 0
        && items_left_out == 0
        && (arranged.all > 0 || some_are_behind || nothing_is_here);
    let may_adopt = match inbox.filter() {
        Filter::All => some_are_behind && !has_a_workspace(inbox.inbox(), within),
        Filter::Inbox => false,
    };
    let is_searching = !words.is_empty();
    let empty = match Projects::of(inbox.inbox()) {
        Projects::NoneDeclared if !is_searching => Some(Empty::NoProject),
        Projects::LookedFor if !is_searching && groups.is_empty() => {
            Some(Empty::LookingForProjects)
        }
        Projects::NoneDeclared | Projects::LookedFor | Projects::NotKnown | Projects::Declared => {
            match rows_in_the_inbox {
                0 if groups.is_empty() => Some(Empty::NoRows),
                _ if nothing_needs_me && (groups.is_empty() || !is_searching) => {
                    Some(Empty::NothingNeedsMe)
                }
                _ if groups.is_empty() && nothing_is_here => Some(Empty::NothingHere),
                _ if groups.is_empty() => Some(Empty::NoneKept),
                _ if may_adopt && !is_searching => Some(Empty::NoneAdopted),
                _ => None,
            }
        }
    };
    let selected = inbox.selected().and_then(|selected| {
        let mut items = listed.iter().flat_map(|(_, items)| items);
        items.find_map(|item| {
            tiles::of_item(item).into_iter().find_map(|tile| {
                let row = tile.opened(selected)?;
                Some(Selected { tile, row })
            })
        })
    });
    let open = selected.as_ref().map(|it| &it.tile);
    let open = open.filter(|tile| !tiles::has_no_workspace(tile.row));
    let lists_nothing = groups.is_empty();
    let view = InboxView {
        main: selected.as_ref().map(|it| main(&it.tile, listing.sessions)),
        sessions_at: BTreeMap::new(),
        agents: agents(listing),
        repositories: selected.as_ref().map_or(0, |it| it.tile.repositories.len()),
        filter: inbox.filter(),
        need_me: arranged.need_me,
        hotline: inbox.hotline(),
        waiting: arrange::waiting(&apart.inbox, listing),
        all: arranged.all,
        display,
        open: open.map(|tile| RowId::new(&tile.row.id)),
        left_out: (items_left_out > 0).then(|| LeftOut {
            items: items_left_out,
            unread: unread_left_out,
            changed_in: display.changed_in,
            selected: inbox.selected() == Some(LEFT_OUT),
        }),
        search: inbox.search().map(|query| SearchView {
            query: query.to_owned(),
        }),
        groups,
        empty,
        sources: sources_to_name(inbox.inbox(), empty.filter(|_| lists_nothing)),
        sessions_in_no_row: inbox.sessions_in_no_row(),
    };
    let selected = selected.map(|Selected { row, tile, .. }| SelectedRow {
        row: RowId::new(&row.id),
        tile: RowId::new(&tile.row.id),
        changes: tile
            .opens()
            .iter()
            .filter_map(|row| row.change_ref())
            .collect(),
        change: row.change_ref(),
        layout: tile.layout(),
        worktrees: tile
            .opens()
            .iter()
            .filter_map(|row| {
                Some(ShownWorktree {
                    path: row.worktree()?.to_owned(),
                    change: row.change_ref(),
                })
            })
            .collect(),
        codes: tile
            .opens()
            .iter()
            .filter_map(|row| {
                let code = row.pull_request()?.code.clone()?;
                Some((row.change_ref()?.repository, code))
            })
            .collect(),
        without_pull_request: tile
            .opens()
            .iter()
            .filter(|row| row.pull_request().is_none())
            .filter_map(|row| row.change_ref())
            .filter(|change| forge_spoke(inbox.inbox(), change))
            .collect(),
        by: inbox.selected_by(),
    });
    (view, selected)
}

fn agents(listing: Listing<'_>) -> BTreeMap<SessionId, AgentView> {
    let agents_are = listing.agents_are();
    let agents = listing.sessions.every_id().map(|id| {
        let said = listing.said_sessions.and_then(|said| said.get(id));
        let agent = AgentView {
            cli: said.and_then(|it| it.agent).map(|agent| agent.cli),
            sign: listing.sessions.sign(id, agents_are),
        };
        (id.clone(), agent)
    });
    let has_one = |(_, agent): &(SessionId, AgentView)| agent.cli.is_some() || agent.sign.is_some();
    agents.filter(has_one).collect()
}

/// The groups that are listed, with their headings and the tiles that are drawn.
pub(crate) fn groups(
    inbox: &InboxState,
    arranged: &Arranged<'_>,
    listing: Listing<'_>,
) -> Vec<GroupView> {
    let apart = inbox.apart();
    let listed = &arranged.listed;
    let mut lines: BTreeMap<&str, NotAdoptedView> = apart
        .inbox
        .groups
        .iter()
        .filter_map(|group| {
            let line = not_adopted(apart, group, listing, inbox.adoptions())?;
            Some((group.id.as_str(), line))
        })
        .collect();
    let mut groups: Vec<(&Group, GroupView)> = listed
        .iter()
        .map(|(group, items)| {
            let group_view = GroupView {
                not_adopted: lines.remove(group.id.as_str()),
                ..group_view(group, items, listing)
            };
            (*group, group_view)
        })
        .collect();
    // A project with no tile to list is there for its line, and one that holds nothing at all so that I can start there.
    let shows_all = listing.filter == Filter::All && listing.words.is_empty();
    for group in apart
        .inbox
        .groups
        .iter()
        .filter(|it| arrange::is_within(it, listing.within))
    {
        let line = lines.remove(group.id.as_str());
        let holds_nothing = group.rows.is_empty() && apart.count(&group.id) == 0;
        if line.is_some() || (shows_all && holds_nothing) {
            let group_view = GroupView {
                not_adopted: line,
                ..group_view(group, &[], listing)
            };
            groups.push((group, group_view));
        }
    }
    groups.sort_by(|(one, _), (other, _)| arrange::by_name(one, other));
    let mut groups: Vec<GroupView> = groups.into_iter().map(|(_, view)| view).collect();
    // The keys are at a heading that I selected, or at the one that hides the tile I selected.
    let chosen = inbox.heading();
    for heading in groups.iter_mut().flat_map(|group| &mut group.lines) {
        if let LineView::Heading(heading) = heading {
            heading.selected = match chosen {
                Some(chosen) => heading.id == *chosen,
                None => heading.selected,
            };
        }
    }
    let by_key = group_of_the_key(&groups).map(|group| group.id.clone());
    for group in &mut groups {
        if let Some(line) = &mut group.not_adopted {
            line.by_key = by_key.as_ref() == Some(&group.id);
        }
        for line in &mut group.lines {
            if let LineView::Tile(tile) = line
                && tile.kind == TileKind::NotAdopted
                && inbox.adoptions().is_running(tile.id.as_str())
            {
                tile.kind = TileKind::Adopting;
            }
            if let LineView::Tile(tile) = line {
                add_those_on_their_way(tile, inbox);
            }
        }
    }
    groups
}

/// Gives `tile` a line for each repository that I am adding to it and that the inbox does not have yet. A click on it
/// selects the tile.
fn add_those_on_their_way(tile: &mut TileView, inbox: &InboxState) {
    if !inbox.additions().is_adding() {
        return;
    }
    let mut rows = arrange::every_row(inbox.inbox());
    let Some(row) = rows.find(|row| row.id == tile.id.as_str()) else {
        return;
    };
    for repository in inbox.additions().on_their_way_to(row) {
        tile.lines.push(ChangeLine {
            id: tile.id.clone(),
            opened: false,
            icon: RowIcon::Branch,
            number: None,
            title: words::repository(repository.name(), words::BEING_ADDED),
            unread: false,
            checks: None,
        });
    }
}

/// The line of `group` that its worktrees are behind that are not adopted. A search counts the ones it finds. None
/// has a pull request, and `Inbox` leaves the line out.
fn not_adopted(
    apart: &Apart,
    group: &Group,
    listing: Listing<'_>,
    adoptions: &Adoptions,
) -> Option<NotAdoptedView> {
    let worktrees = match (listing.show, listing.filter) {
        (Show::Everything, Filter::All) => apart.behind(&group.id, listing.words),
        (Show::WithPullRequest, _) | (_, Filter::Inbox) => Vec::new(),
    };
    let is_unread = worktrees.iter().any(|worktree| worktree.line.unread);
    (!worktrees.is_empty()).then(|| NotAdoptedView {
        worktrees: worktrees.len(),
        dot: is_unread.then_some(Dot { new: None }),
        adopting: worktrees
            .iter()
            .filter(|worktree| adoptions.is_running(worktree.line.row.as_str()))
            .map(|worktree| worktree.line.name.clone())
            .collect(),
        by_key: false,
    })
}

/// The group whose worktrees the key opens the palette on: the one that the keys are in when it has a line, and the first with one
/// otherwise.
pub(crate) fn group_of_the_key(groups: &[GroupView]) -> Option<&GroupView> {
    let mut with_a_line = groups.iter().filter(|group| group.not_adopted.is_some());
    with_a_line
        .clone()
        .find(|group| group.headings().any(|heading| heading.selected))
        .or_else(|| {
            with_a_line
                .clone()
                .find(|group| group.tiles().any(|tile| tile.selected))
        })
        .or_else(|| with_a_line.next())
}

/// Whether what the rows say of the pull request of `change` is what its forge said. A host without a forge has none.
/// A forge that cannot be asked now may never have said anything.
fn forge_spoke(inbox: &Inbox, change: &ChangeRef) -> bool {
    let host = change.repository.host();
    let mut forges = inbox.sources.iter().filter(|source| source.id == host);
    forges.all(|forge| matches!(forge.status, SourceStatus::Current { .. }))
}

/// The sources of `inbox` that the list names.
fn sources_to_name(inbox: &Inbox, empty: Option<Empty>) -> Vec<Source> {
    let is_named = |source: &&Source| {
        matches!(
            empty,
            Some(Empty::NoProject | Empty::LookingForProjects | Empty::NoRows)
        ) || !matches!(source.status, SourceStatus::Current { .. })
    };
    inbox.sources.iter().filter(is_named).cloned().collect()
}

/// The selected row, and its tile.
struct Selected<'a> {
    tile: Tile<'a>,
    /// What the tile is at: itself, or one of its repositories.
    row: &'a Row,
}

fn group_view(group: &Group, items: &[&Row], listing: Listing<'_>) -> GroupView {
    let mut sections = arrange::sections(group, items, listing);
    if sections.is_empty() {
        // Nothing is under it but the line at its end.
        sections.push(Section {
            heading: HeadingId {
                group: group.id.clone(),
                path: Vec::new(),
            },
            folding: Folding::Expanded,
            items: Vec::new(),
        });
    }
    let mut lines = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        let heading = heading_view(group, section, listing);
        lines.extend(heading.map(|heading| {
            LineView::Heading(HeadingView {
                mark: heading.mark.filter(|_| at == 0),
                ..heading
            })
        }));
        match section.folding {
            Folding::Expanded => {
                let tiles = section
                    .items
                    .iter()
                    .flat_map(|item| tiles_of(item, listing));
                lines.extend(tiles.map(LineView::Tile));
            }
            Folding::Collapsed => {}
        }
    }
    GroupView {
        id: group.id.clone(),
        lines,
        not_adopted: None,
    }
}

/// The heading of `section`, or none for the rows of a group that says no title and that are in no folder.
fn heading_view(group: &Group, section: &Section<'_>, listing: Listing<'_>) -> Option<HeadingView> {
    let title = group.title.iter().flat_map(|title| title.split('/'));
    let folders = section.heading.path.iter().map(String::as_str);
    let path: Vec<String> = title.chain(folders).map(str::to_owned).collect();
    let mark = path
        .iter()
        .flat_map(|name| name.chars())
        .find(|letter| letter.is_alphanumeric());
    let tiles = section.items.iter().flat_map(|item| tiles::of_item(item));
    let needs_me = |item: &&Row| arrange::needs_me(item, listing.sessions);
    let is_collapsed = section.folding.is_collapsed();
    let can_collapse = !section.items.is_empty() && listing.words.is_empty();
    (!path.is_empty()).then(|| HeadingView {
        id: section.heading.clone(),
        mark: mark.map(|letter| letter.to_ascii_uppercase()),
        selected: is_collapsed
            && rows_of(&section.items).any(|row| Some(row.id.as_str()) == listing.selected),
        folding: can_collapse.then_some(section.folding),
        count: tiles
            .filter(|tile| !tiles::has_no_workspace(tile.row))
            .count(),
        dot: (is_collapsed && section.items.iter().any(needs_me)).then_some(Dot { new: None }),
        starts_work: arrange::place_of(&section.heading).is_some(),
        path,
    })
}

/// Each of `items` with every row under it.
fn rows_of<'a>(items: &[&'a Row]) -> impl Iterator<Item = &'a Row> {
    items.iter().flat_map(|item| arrange::with_rows_under(item))
}

/// The tiles of `item`.
fn tiles_of(item: &Row, listing: Listing<'_>) -> Vec<TileView> {
    let tiles = tiles::of_item(item);
    let last = tiles.len() - 1;
    let outside = listing.found_outside(item);
    let hangs = |at: usize| match at {
        0 => None,
        at if at == last => Some(Hangs::Last),
        _ => Some(Hangs::Between),
    };
    tiles
        .iter()
        .enumerate()
        .map(|(at, tile)| TileView {
            hangs: hangs(at),
            under: tile.parent.and_then(|parent| under(tile, parent, &tiles)),
            outside: outside && at == 0,
            ..tile_view(tile, listing)
        })
        .collect()
}

fn under(tile: &Tile<'_>, parent: &Row, tiles: &[Tile<'_>]) -> Option<UnderView> {
    let parent = tiles.iter().find(|it| it.row.id == parent.id)?;
    Some(UnderView {
        how: tiles::under(tile, parent.opens())?,
        of: tiles::called(parent.row),
    })
}

/// `tile` where nothing is said of its place.
fn tile_view(tile: &Tile<'_>, listing: Listing<'_>) -> TileView {
    let row = tile.row;
    let opened = listing.selected.and_then(|selected| tile.opened(selected));
    let has_no_workspace = tiles::has_no_workspace(row);
    let has_a_pull_request = tile.opens().iter().any(|it| it.pull_request().is_some());
    // The branch says it all while no repository has a pull request, but for one that is on its way.
    let has_a_line = |it: &&&Row| {
        it.pull_request().is_some()
            || tile.repositories.len() > 1 && (has_a_pull_request || !it.badges.is_empty())
    };
    let lines: Vec<ChangeLine> = tile
        .opens()
        .iter()
        .filter(has_a_line)
        .map(|it| change_line(it, tile, opened))
        .collect();
    let unread = || tile.opens().iter().filter(|row| arrange::is_unread(row));
    let new = unread().filter_map(|row| match row.state {
        Some(ReadState::Unread { new }) => new,
        _ => None,
    });
    // Every repository of a workspace is on its branch.
    let branch = tile.opens()[0].branch().map(|(branch, _)| branch);
    TileView {
        id: RowId::new(&row.id),
        selected: opened.is_some(),
        kind: match (has_no_workspace, row.adoption) {
            (true, _) => TileKind::NoWorkspace,
            (false, Some(Adoption::NotAdopted)) => TileKind::NotAdopted,
            (false, None) => TileKind::Workspace,
        },
        hangs: None,
        under: None,
        icon: match icon(row) {
            // Its pull request and its session have a line of their own.
            RowIcon::PullRequest | RowIcon::Draft | RowIcon::Session if !has_no_workspace => {
                RowIcon::Branch
            }
            RowIcon::Worktree if !tile.repositories.is_empty() => RowIcon::Branch,
            other => other,
        },
        sign: signs::sign_of(row, listing.sessions, listing.agents_are()),
        title: row.title.clone(),
        dot: unread().next().map(|_| Dot {
            new: Some(new.sum()).filter(|new| *new > 0),
        }),
        branch: branch
            .filter(|branch| !has_a_pull_request && !has_no_workspace && *branch != row.title)
            .map(str::to_owned),
        lines,
        sessions: listing
            .said_sessions
            .map(|said| {
                let mut sessions = tile_sessions(row, said);
                sessions.retain(|it| !said.is_ending(&it.id));
                sessions
            })
            .unwrap_or_default(),
        badges: row.badges.clone(),
        answered: tile.opens().iter().map(|it| it.answered).sum(),
        outside: false,
    }
}

/// What the line of `row` in `tile` says: its pull request, or its name, and next to others also how it stands.
fn line_title(row: &Row, tile: &Tile<'_>) -> String {
    if let Some(pull_request) = row.pull_request() {
        return pull_request.title.clone();
    }
    let had_a_pull_request = row.attachments.iter().any(|it| {
        matches!(
            it,
            Attachment::MergedPullRequest { .. } | Attachment::UnmergedPullRequest { .. }
        )
    });
    let says = match row.badges.first() {
        Some(badge) => Some(badge.as_str()),
        None => (!had_a_pull_request).then_some(words::WITHOUT_PULL_REQUEST),
    };
    match says.filter(|_| tile.repositories.len() > 1) {
        Some(says) => words::repository(&row.title, says),
        None => row.title.clone(),
    }
}

fn change_line(row: &Row, tile: &Tile<'_>, opened: Option<&Row>) -> ChangeLine {
    let pull_request = row.pull_request();
    ChangeLine {
        id: RowId::new(&row.id),
        opened: opened.is_some_and(|opened| opened.id == row.id),
        icon: match pull_request {
            Some(_) => icon(row),
            None => RowIcon::Branch,
        },
        number: pull_request.map(arrange::reference),
        title: line_title(row, tile),
        unread: arrange::is_unread(row),
        checks: pull_request.and_then(|it| it.checks).map(mark),
    }
}

/// The lines of the sessions of `row`, with what `said` says of each.
pub(crate) fn tile_sessions(row: &Row, said: &Sessions) -> Vec<TileSession> {
    let line = |(id, name): (&SessionId, Option<&str>)| tile_session(row, id, name, Some(said));
    row.sessions().map(line).collect()
}

/// The session `id` of `row`, whose terminal its source calls `terminal`, with what `sessions` say of it.
pub(crate) fn tile_session(
    row: &Row,
    id: &SessionId,
    terminal: Option<&str>,
    sessions: Option<&Sessions>,
) -> TileSession {
    let said = sessions.and_then(|sessions| sessions.get(id));
    let below_the_workspace = || {
        let address = row.full_title.as_deref()?;
        terminal?.strip_prefix(address)?.strip_prefix('/')
    };
    let name = said
        .map(|session| session.name.as_str())
        .or_else(below_the_workspace)
        .or(terminal);
    let prompt = said.and_then(|session| session.prompt.as_deref());
    TileSession {
        id: id.clone(),
        name: name.map_or_else(|| id.to_string(), str::to_owned),
        about: prompt
            .and_then(|prompt| prompt.lines().map(str::trim).find(|line| !line.is_empty()))
            .map(str::to_owned),
        stands: sessions.and_then(|sessions| sessions.stands(id)),
        terminal: said.map(|session| TerminalView {
            state: session.state,
            started_at: session.started_at,
        }),
    }
}

fn icon(row: &Row) -> RowIcon {
    match row.pull_request() {
        Some(pull_request) if pull_request.draft => RowIcon::Draft,
        Some(_) => RowIcon::PullRequest,
        None if row.session().is_some() => RowIcon::Session,
        None if row.branch().is_some() => RowIcon::Branch,
        None if row.worktree().is_some() => RowIcon::Worktree,
        None => RowIcon::Plain,
    }
}

/// How `checks` stand as one mark.
pub(crate) fn mark(checks: Checks) -> ChecksMark {
    match checks {
        Checks { failed: 1.., .. } => ChecksMark::Failed,
        Checks { running: 1.., .. } => ChecksMark::Running,
        Checks { passed: 1.., .. } => ChecksMark::Passed,
        _ => ChecksMark::NoChecks,
    }
}

/// `tile` as the main area is about it, with its sessions by the names that `said` has for them.
fn main(tile: &Tile<'_>, said: &Sessions) -> OpenWorkspace {
    let sessions = tile_sessions(tile.row, said).into_iter();
    OpenWorkspace {
        row: RowId::new(&tile.row.id),
        address: adding::address_of(tile.row),
        name: tiles::called(tile.row),
        kind: match tiles::has_no_workspace(tile.row) {
            true => WorkspaceKind::PullRequestAlone,
            false => WorkspaceKind::Workspace,
        },
        sessions: sessions
            .map(|TileSession { id, name, .. }| SessionName {
                started_by: said.started_by(&id),
                id,
                name,
            })
            .collect(),
        has_changes: tile.opens().iter().any(|row| row.change_ref().is_some()),
        directory: tile.row.worktree().map(str::to_owned),
    }
}

/// The tile that is selected, at whichever of its repositories.
pub(crate) fn open_tile(inbox: &InboxState) -> Option<Tile<'_>> {
    let selected = inbox.selected()?;
    let mut items = inbox
        .apart()
        .inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows);
    items.find_map(|item| {
        let mut tiles = tiles::of_item(item).into_iter();
        tiles.find(|tile| tile.opened(selected).is_some())
    })
}

/// The row of the open tile, the one of a repository, that names `change`.
pub(crate) fn repository_of_the_open_tile(
    inbox: &InboxState,
    change: &ChangeRef,
) -> Option<String> {
    let tile = open_tile(inbox)?;
    let mut opens = tile.opens().iter();
    let row = opens.find(|row| row.change_ref().as_ref() == Some(change))?;
    Some(row.id.clone())
}
