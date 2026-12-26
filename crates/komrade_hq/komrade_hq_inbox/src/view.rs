//! What the window shows of the inbox now, worked out from its state: plain values that the view draws.

use std::collections::BTreeMap;

use komrade_hq_shell::{RowId, Timestamp};
use komrade_kernel::SessionId;
use komrade_review_api::{Adoption, Checks, Concern, Group, ReadState, Row, Source};
use komrade_sessions_api::{Session, TerminalState};

use crate::adopting::Adoptions;
use crate::apart::Apart;
use crate::arrange::{
    self, Arranged, Attached, ChangedIn, DisplayOptions, Filter, Folding, HeadingId, Listing,
    Section, Sessions, Show,
};
use crate::state::{InboxState, LEFT_OUT, Menu, SelectedRow};
use crate::tiles::{self, Tile, Under};

/// The list as the window shows it, and the selected row above the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxView {
    /// Where the selection is, from the list down: `Workspaces`, the title of its group, the folders it is in, and
    /// what its tile is called.
    pub crumbs: Vec<String>,
    /// The selected row on one line, or nothing while no row is selected.
    pub strip: Option<Strip>,
    pub filter: Filter,
    /// How many items need me, with the search and Display options as they are. `Inbox` lists them, and the selected
    /// one.
    pub need_me: usize,
    /// How many items `All` lists, with the search and Display options as they are.
    pub all: usize,
    /// The button of Display options, and its menu while it is open.
    pub display: DisplayView,
    /// The last line of the list, while the time filter leaves an item out.
    pub left_out: Option<LeftOut>,
    /// The search, while there is one.
    pub search: Option<SearchView>,
    /// The groups that have something to list: the factories, then the projects, then the rest, each by its name.
    pub groups: Vec<GroupView>,
    /// The menu of the worktrees that are not adopted, while it is open.
    pub not_adopted: Option<NotAdoptedMenu>,
    /// Why no group is listed, when none is. That nothing needs me is also said over the selected item, which `Inbox`
    /// lists all the same.
    pub empty: Option<Empty>,
    /// Where the inbox was learned from, each with how current it is.
    pub sources: Vec<Source>,
    /// The sessions of the machine that no row names, by their terminals. They are said below the list, so none of
    /// its tiles moves when one starts.
    pub sessions_in_no_row: Vec<String>,
}

/// The button of Display options at the right of the header of the list, and the menu it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DisplayView {
    pub options: DisplayOptions,
    /// Whether the menu is open.
    pub open: bool,
    /// Whether the button is lit: Display options leave an item out.
    pub lit: bool,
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

/// Why the list is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// The inbox has no row. Its sources say why.
    NoRows,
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

/// The line of a factory that its worktrees are behind that are not adopted. It is no tile: it is never selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAdoptedView {
    /// How many there are, or how many of them the search of the inbox finds.
    pub worktrees: usize,
    /// The dot of a line with an unread worktree behind it.
    pub dot: Option<Dot>,
    /// The worktrees behind it that are being adopted, by their names.
    pub adopting: Vec<String>,
    /// Whether its menu is the one that the key opens.
    pub by_key: bool,
}

/// The menu of the worktrees of one factory that are not adopted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAdoptedMenu {
    /// The group whose line it is at.
    pub group: String,
    /// What I typed in its field.
    pub query: String,
    /// The worktrees that have every word of it, by their names.
    pub worktrees: Vec<WorktreeLine>,
    /// How many there are without a search.
    pub all: usize,
    /// The place among them of the one I am at.
    pub at: Option<usize>,
}

/// One worktree in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeLine {
    pub row: RowId,
    /// Its name with the folders it is in: `0.19/fix_retry`.
    pub name: String,
    /// The branch it has checked out, when its name does not say it.
    pub branch: Option<String>,
    pub unread: bool,
    /// Whether it is being adopted.
    pub adopting: bool,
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
    /// Whether a search found it outside the window of time, which lists it all the same.
    pub outside: bool,
}

/// What a tile is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileKind {
    /// A workspace, or a worktree where there is no factory.
    Workspace,
    /// A worktree in a factory that nobody adopted, and in which something goes on.
    NotAdopted,
    /// One of those that is being adopted.
    Adopting,
    /// A pull request or a branch that no workspace and no worktree here has.
    NoWorkspace,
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

/// One repository of a tile: its pull request, or its name when it has none.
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
    /// How the checks of its pull request stand, when it has one.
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
    /// How it stands, or none when the sessions of the machine do not name it, as when it is only just started.
    pub terminal: Option<TerminalView>,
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

/// The checks of a pull request, counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChecksView {
    pub mark: ChecksMark,
    pub passed: u32,
    pub total: u32,
}

/// A branch, and the one it is compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchView {
    pub branch: String,
    pub base: Option<String>,
}

/// The place of a branch in its stack: `1` of `4` is the branch nearest to the trunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackView {
    pub position: u32,
    pub size: u32,
}

/// A session of a row, which a click or `T` opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionView {
    pub id: SessionId,
    /// The name of its tmux session, or its ID when its source said none.
    pub name: String,
}

/// One repository of the selected tile, in the strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripChoice {
    /// What a click on it selects.
    pub row: RowId,
    /// How its pull request is called, `kp#13`, or the name of the repository when it has none.
    pub label: String,
    pub opened: bool,
}

/// Everything about the selected row on one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strip {
    pub icon: RowIcon,
    /// The repositories of its tile, when that has several, to choose from: what is in the place of its number then.
    pub switch: Vec<StripChoice>,
    /// How its pull request is called: `kp#13`, or `#13` when its repository has no code.
    pub number: Option<String>,
    /// The title of its pull request, or what the row is called alone when it has none.
    pub title: String,
    /// What the row is called alone, when neither `title` nor the place of the selection says it.
    pub full_title: Option<String>,
    pub checks: Option<ChecksView>,
    pub draft: bool,
    /// Why its pull request concerns me.
    pub concern: Option<Concern>,
    /// The login that opened its pull request.
    pub author: Option<String>,
    pub branch: Option<BranchView>,
    /// The place of its branch in its stack.
    pub stack: Option<StackView>,
    pub session: Option<SessionView>,
    /// The path of its worktree.
    pub worktree: Option<String>,
    pub badges: Vec<String>,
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
    let is_behind_a_line = |group: &Group| apart.count(&group.id) > 0;
    let some_are_behind = apart.inbox.groups.iter().any(is_behind_a_line);
    // The search and Display options keep something, or a line would, and they leave out nothing that needs me.
    let nothing_needs_me = inbox.filter() == Filter::Inbox
        && arranged.need_me == 0
        && items_left_out == 0
        && (arranged.all > 0 || some_are_behind);
    let empty = match rows_in_the_inbox {
        0 => Some(Empty::NoRows),
        _ if nothing_needs_me && (groups.is_empty() || words.is_empty()) => {
            Some(Empty::NothingNeedsMe)
        }
        _ if groups.is_empty() => Some(Empty::NoneKept),
        _ => None,
    };
    let selected = inbox.selected().and_then(|selected| {
        listed.iter().find_map(|(group, items)| {
            items.iter().find_map(|item| {
                tiles::of_item(item).into_iter().find_map(|tile| {
                    let row = tile.opened(selected)?;
                    Some(Selected {
                        group,
                        item,
                        tile,
                        row,
                    })
                })
            })
        })
    });
    let view = InboxView {
        crumbs: crumbs(selected.as_ref()),
        strip: selected.as_ref().map(strip),
        filter: inbox.filter(),
        need_me: arranged.need_me,
        all: arranged.all,
        display: DisplayView {
            options: display,
            open: inbox.menu() == Menu::Open,
            lit: display.show != Show::Everything || items_left_out > 0,
        },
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
        not_adopted: inbox.not_adopted().map(|open| {
            let words = arrange::words(open.menu.query());
            let worktrees = apart.behind(&open.group, &words);
            let worktrees: Vec<WorktreeLine> = worktrees
                .into_iter()
                .map(|it| WorktreeLine {
                    adopting: inbox.adoptions().is_running(it.line.row.as_str()),
                    ..it.line
                })
                .collect();
            let names: Vec<&str> = worktrees.iter().map(|it| it.row.as_str()).collect();
            NotAdoptedMenu {
                group: open.group.clone(),
                all: apart.count(&open.group),
                query: open.menu.query().to_owned(),
                at: open.menu.at(&names),
                worktrees,
            }
        }),
        empty,
        sources: inbox.inbox().sources.clone(),
        sessions_in_no_row: inbox.sessions_in_no_row(),
    };
    let selected = selected.map(|Selected { row, .. }| SelectedRow {
        row: RowId::new(&row.id),
        change: row.change_ref(),
        by: inbox.selected_by(),
    });
    (view, selected)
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
    // A factory with no tile to list is there for its line.
    for group in &apart.inbox.groups {
        let line = lines.remove(group.id.as_str());
        groups.extend(line.map(|line| {
            let group_view = GroupView {
                not_adopted: Some(line),
                ..group_view(group, &[], listing)
            };
            (group, group_view)
        }));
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
    let by_key = group_of_the_menu(&groups).map(|group| group.id.clone());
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
        }
    }
    groups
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

/// The group whose menu the key opens: the one that the keys are in when it has a line, and the first with one
/// otherwise.
pub(crate) fn group_of_the_menu(groups: &[GroupView]) -> Option<&GroupView> {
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

/// The selected row, and where it is.
struct Selected<'a> {
    group: &'a Group,
    /// The item it is, or is under.
    item: &'a Row,
    tile: Tile<'a>,
    /// What the tile is at: itself, or one of its repositories.
    row: &'a Row,
}

fn crumbs(selected: Option<&Selected<'_>>) -> Vec<String> {
    let place = selected.map(|it| tiles::place_of(it.group, it.item, &it.tile));
    std::iter::once("Workspaces".to_owned())
        .chain(place.unwrap_or_default())
        .collect()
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
        if section.folding == Folding::Expanded {
            let tiles = section
                .items
                .iter()
                .flat_map(|item| tiles_of(item, listing));
            lines.extend(tiles.map(LineView::Tile));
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
    let is_collapsed = section.folding == Folding::Collapsed;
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
        dot: (is_collapsed && section.items.iter().any(|item| arrange::needs_me(item)))
            .then_some(Dot { new: None }),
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
    let has_a_line = |it: &&&Row| !tile.repositories.is_empty() || it.pull_request().is_some();
    let lines: Vec<ChangeLine> = tile
        .opens()
        .iter()
        .filter(has_a_line)
        .map(|it| change_line(it, opened))
        .collect();
    let unread = || tile.opens().iter().filter(|row| arrange::is_unread(row));
    let new = unread().filter_map(|row| match row.state {
        Some(ReadState::Unread { new }) => new,
        _ => None,
    });
    let branch = row.branch().map(|(branch, _)| branch);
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
        title: row.title.clone(),
        dot: unread().next().map(|_| Dot {
            new: Some(new.sum()).filter(|new| *new > 0),
        }),
        branch: branch
            .filter(|branch| lines.is_empty() && !has_no_workspace && *branch != row.title)
            .map(str::to_owned),
        lines,
        sessions: listing
            .said_sessions
            .map(|said| tile_sessions(row, said))
            .unwrap_or_default(),
        badges: row.badges.clone(),
        outside: false,
    }
}

fn change_line(row: &Row, opened: Option<&Row>) -> ChangeLine {
    let pull_request = row.pull_request();
    ChangeLine {
        id: RowId::new(&row.id),
        opened: opened.is_some_and(|opened| opened.id == row.id),
        icon: match pull_request {
            Some(_) => icon(row),
            None => RowIcon::Branch,
        },
        number: pull_request.map(arrange::reference),
        title: pull_request.map_or_else(|| row.title.clone(), |it| it.title.clone()),
        unread: arrange::is_unread(row),
        checks: pull_request.map(|it| mark(it.checks)),
    }
}

/// The lines of the sessions of `row`, with what `said` says of each.
fn tile_sessions(row: &Row, said: &Sessions) -> Vec<TileSession> {
    let line = |(id, name): (&SessionId, Option<&str>)| tile_session(row, id, name, said.get(id));
    row.sessions().map(line).collect()
}

/// The session `id` of `row`, whose terminal its source calls `terminal`, with what the sessions of the machine say of it.
fn tile_session(
    row: &Row,
    id: &SessionId,
    terminal: Option<&str>,
    said: Option<&Session>,
) -> TileSession {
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
fn mark(checks: Checks) -> ChecksMark {
    match checks {
        Checks { failed: 1.., .. } => ChecksMark::Failed,
        Checks { running: 1.., .. } => ChecksMark::Running,
        Checks { passed: 1.., .. } => ChecksMark::Passed,
        _ => ChecksMark::NoChecks,
    }
}

/// The checks as one mark and a count, or nothing for a pull request that has no check.
fn checks(checks: Checks) -> Option<ChecksView> {
    let total = checks.passed + checks.failed + checks.running;
    (total > 0).then(|| ChecksView {
        mark: mark(checks),
        passed: checks.passed,
        total,
    })
}

fn strip(selected: &Selected<'_>) -> Strip {
    let Selected {
        group, tile, row, ..
    } = selected;
    let pull_request = row.pull_request();
    let full_title = row.full_title.clone();
    let choice = |it: &&Row| StripChoice {
        row: RowId::new(&it.id),
        label: match it.pull_request() {
            Some(pull_request) => arrange::reference(pull_request),
            None => it.title.clone(),
        },
        opened: it.id == row.id,
    };
    let of_the_tile = (tile.row.id != row.id).then_some(tile.row);
    let session = row.session().or_else(|| tile.row.session());
    let badges = of_the_tile.into_iter().chain([*row]);
    Strip {
        icon: icon(row),
        switch: tile.repositories.iter().map(choice).collect(),
        number: pull_request.map(arrange::reference),
        title: match pull_request {
            Some(pull_request) => pull_request.title.clone(),
            None => full_title.clone().unwrap_or_else(|| row.title.clone()),
        },
        full_title: full_title
            .filter(|_| pull_request.is_some() && tiles::below_the_group(group, row).is_none()),
        checks: pull_request.and_then(|pull_request| checks(pull_request.checks)),
        draft: pull_request.is_some_and(|pull_request| pull_request.draft),
        concern: pull_request.and_then(|pull_request| pull_request.concern),
        author: pull_request.map(|pull_request| pull_request.author.clone()),
        branch: row.branch().map(|(branch, base)| BranchView {
            branch: branch.to_owned(),
            base: base.map(str::to_owned),
        }),
        stack: row
            .stack()
            .map(|(position, size)| StackView { position, size }),
        session: session.map(|(id, name)| SessionView {
            id: id.clone(),
            name: name.map_or_else(|| id.to_string(), str::to_owned),
        }),
        worktree: row.worktree().map(str::to_owned),
        badges: badges.flat_map(|row| row.badges.clone()).collect(),
    }
}
