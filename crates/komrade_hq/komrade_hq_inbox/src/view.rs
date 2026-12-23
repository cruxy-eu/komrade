//! What the window shows of the inbox now, worked out from its state: plain values that the view draws.

use komrade_hq_shell::RowId;
use komrade_kernel::SessionId;
use komrade_review_api::{Adoption, Checks, Concern, Group, ReadState, Row, Source};

use crate::adopting::{AdoptionNotice, Adoptions};
use crate::apart::Apart;
use crate::arrange::{
    self, Attached, ChangedIn, DisplayOptions, Filter, FolderId, Folding, Line, Listing, Show,
};
use crate::state::{InboxState, LEFT_OUT, Menu, SelectedRow};
use crate::tiles::{self, Tile, Under};

/// The inbox as the window shows it: the list, and the selected row above the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxView {
    /// Where the selection is, from the inbox down: `Inbox`, the title of its group, the folders it is in, and what
    /// its tile is called.
    pub crumbs: Vec<String>,
    /// The selected row on one line, or nothing while no row is selected.
    pub strip: Option<Strip>,
    pub filter: Filter,
    /// How many items `Unread` lists, with the search and Display options as they are.
    pub unread: usize,
    /// How many items `All` lists, with the search and Display options as they are.
    pub all: usize,
    /// The button of Display options, and its menu while it is open.
    pub display: DisplayView,
    /// The last line of the list, while the time filter leaves an item out.
    pub left_out: Option<LeftOut>,
    /// The search, while there is one.
    pub search: Option<SearchView>,
    /// The groups that have a row to list, in the order of review.
    pub groups: Vec<GroupView>,
    /// The menu of the worktrees that are not adopted, while it is open.
    pub not_adopted: Option<NotAdoptedMenu>,
    /// What is said of an adoption that was refused, or that has a warning.
    pub adoption: Option<AdoptionNotice>,
    /// Why no group is listed, when none is.
    pub empty: Option<Empty>,
    /// Where the inbox was learned from, each with how current it is.
    pub sources: Vec<Source>,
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
    /// The inbox has rows, and the search and the filter keep none.
    NoneKept,
}

/// One group of the list, with its lines in the order they are drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    pub id: String,
    pub title: Option<String>,
    /// How many workspaces it lists, also the ones in a collapsed folder. A pull request with no workspace is none.
    pub count: usize,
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
    /// Its tiles, without the lines of its folders.
    pub fn tiles(&self) -> impl Iterator<Item = &TileView> {
        self.lines.iter().filter_map(|line| match line {
            LineView::Tile(tile) => Some(tile),
            LineView::Folder(_) => None,
        })
    }
}

/// One thing under the title of a group: the line of a folder, or a tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineView {
    Folder(FolderView),
    Tile(TileView),
}

/// A folder, above what is in it. It is no row: it is never selected, and has nothing to read or to open of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderView {
    pub id: FolderId,
    /// Its own name, without the folders it is in.
    pub name: String,
    /// How many folders it is in.
    pub depth: usize,
    pub folding: Folding,
    /// How many of the listed items are in it, at any depth.
    pub items: usize,
    /// The dot of a collapsed folder with an unread row in it. An expanded one has none: the rows show their own.
    pub dot: Option<Dot>,
}

/// One tile of the list: a workspace, a worktree, or a pull request that has neither. It shows what it has, and nothing
/// it lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileView {
    pub id: RowId,
    pub selected: bool,
    pub kind: TileKind,
    /// How many folders it is in.
    pub depth: usize,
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
    pub session: Option<TileSession>,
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
    /// How the checks of its pull request stand, when it has checks.
    pub checks: Option<ChecksMark>,
}

/// The first session of a tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileSession {
    pub id: SessionId,
    /// The name of its terminal, without the address of its workspace.
    pub name: String,
    /// How many more sessions the tile has.
    pub more: usize,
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
    let listed = arrange::listed(&apart.inbox, listing);
    let (items_left_out, unread_left_out) = arrange::left_out(&apart.inbox, listing);
    let items_under = |filter: Filter| {
        let listing = Listing {
            filter,
            ..inbox.listing(&words)
        };
        arrange::listed(&apart.inbox, listing)
            .iter()
            .map(|(_, items)| items.len())
            .sum()
    };
    let line_of = |group: &Group| not_adopted(&apart, group, listing, inbox.adoptions());
    let mut groups: Vec<GroupView> = listed
        .iter()
        .map(|(group, items)| GroupView {
            not_adopted: line_of(group),
            ..group_view(group, items, listing)
        })
        .collect();
    // A factory with no tile to list is there for its line, unless only what is unread is listed and nothing behind it is.
    for group in &apart.inbox.groups {
        let is_listed = groups.iter().any(|listed| listed.id == group.id);
        let line = line_of(group).filter(|line| {
            !is_listed && (inbox.filter() == Filter::All || !words.is_empty() || line.dot.is_some())
        });
        groups.extend(line.map(|line| GroupView {
            not_adopted: Some(line),
            ..group_view(group, &[], listing)
        }));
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
    let rows_in_the_inbox = arrange::every_row(inbox.inbox()).count();
    let empty = match (rows_in_the_inbox, groups.is_empty()) {
        (0, _) => Some(Empty::NoRows),
        (_, true) => Some(Empty::NoneKept),
        (_, false) => None,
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
        unread: items_under(Filter::Unread),
        all: items_under(Filter::All),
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
                all: apart.behind(&open.group, &[]).len(),
                query: open.menu.query().to_owned(),
                at: open.menu.at(&names),
                worktrees,
            }
        }),
        adoption: inbox.adoptions().notice().cloned(),
        empty,
        sources: inbox.inbox().sources.clone(),
    };
    let selected = selected.map(|Selected { row, .. }| SelectedRow {
        row: RowId::new(&row.id),
        change: row.change_ref(),
        by: inbox.selected_by(),
    });
    (view, selected)
}

/// The line of `group` that its worktrees are behind that are not adopted. A search counts the ones it finds, and none
/// has a pull request.
fn not_adopted(
    apart: &Apart,
    group: &Group,
    listing: Listing<'_>,
    adoptions: &Adoptions,
) -> Option<NotAdoptedView> {
    let worktrees = match listing.show {
        Show::Everything => apart.behind(&group.id, listing.words),
        Show::WithPullRequest => Vec::new(),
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

/// The group whose menu the key opens: the one of the selected tile when it has a line, and the first with one otherwise.
pub(crate) fn group_of_the_menu(groups: &[GroupView]) -> Option<&GroupView> {
    let mut with_a_line = groups.iter().filter(|group| group.not_adopted.is_some());
    with_a_line
        .clone()
        .find(|group| group.tiles().any(|tile| tile.selected))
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
    let inbox = "Inbox".to_owned();
    std::iter::once(inbox)
        .chain(place.unwrap_or_default())
        .collect()
}

fn group_view(group: &Group, items: &[&Row], listing: Listing<'_>) -> GroupView {
    let mut lines = Vec::new();
    for line in arrange::lines(group, items, listing) {
        match line {
            Line::Folder {
                id,
                depth,
                folding,
                items,
            } => lines.push(LineView::Folder(FolderView {
                name: id.path.last().cloned().unwrap_or_default(),
                id,
                depth,
                folding,
                items: items.len(),
                dot: (folding == Folding::Collapsed && rows_of(&items).any(arrange::is_unread))
                    .then_some(Dot { new: None }),
            })),
            Line::Item { item, depth } => {
                lines.extend(
                    tiles_of(item, depth, listing)
                        .into_iter()
                        .map(LineView::Tile),
                );
            }
        }
    }
    GroupView {
        id: group.id.clone(),
        title: group.title.clone(),
        count: items
            .iter()
            .flat_map(|item| tiles::of_item(item))
            .filter(|tile| !tiles::has_no_workspace(tile.row))
            .count(),
        lines,
        not_adopted: None,
    }
}

/// Each of `items` with every row under it.
fn rows_of<'a>(items: &[&'a Row]) -> impl Iterator<Item = &'a Row> {
    items.iter().flat_map(|item| arrange::with_rows_under(item))
}

/// The tiles of `item`, which is in `depth` folders.
fn tiles_of(item: &Row, depth: usize, listing: Listing<'_>) -> Vec<TileView> {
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
            depth,
            hangs: hangs(at),
            under: tile.parent.and_then(|parent| under(tile, parent, &tiles)),
            outside: outside && at == 0,
            ..tile_view(tile, listing.selected)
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
fn tile_view(tile: &Tile<'_>, selected: Option<&str>) -> TileView {
    let row = tile.row;
    let opened = selected.and_then(|selected| tile.opened(selected));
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
        depth: 0,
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
        session: tile_session(row),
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
        checks: pull_request.and_then(|it| checks(it.checks).map(|checks| checks.mark)),
    }
}

fn tile_session(row: &Row) -> Option<TileSession> {
    let (id, name) = row.session()?;
    let name = name.map_or_else(|| id.to_string(), str::to_owned);
    let below_the_workspace = row
        .full_title
        .as_deref()
        .and_then(|address| name.strip_prefix(address)?.strip_prefix('/'));
    Some(TileSession {
        id: id.clone(),
        name: below_the_workspace.map_or_else(|| name.clone(), str::to_owned),
        more: row.sessions() - 1,
    })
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

/// The checks as one mark and a count, or nothing for a pull request that has no check.
fn checks(checks: Checks) -> Option<ChecksView> {
    let total = checks.passed + checks.failed + checks.running;
    let mark = match checks {
        _ if total == 0 => return None,
        Checks { failed: 1.., .. } => ChecksMark::Failed,
        Checks { running: 1.., .. } => ChecksMark::Running,
        _ => ChecksMark::Passed,
    };
    Some(ChecksView {
        mark,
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
