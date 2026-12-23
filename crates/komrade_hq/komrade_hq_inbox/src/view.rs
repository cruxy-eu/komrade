//! What the window shows of the inbox now, worked out from its state: plain values that the view draws.

use komrade_hq_shell::RowId;
use komrade_kernel::SessionId;
use komrade_review_api::{Checks, Concern, Group, ReadState, Row, Source};

use crate::arrange::{
    self, Attached, ChangedIn, DisplayOptions, Filter, FolderId, Folding, Line, Listing, Show,
};
use crate::state::{InboxState, LEFT_OUT, Menu, SelectedRow};

/// The inbox as the window shows it: the list, and the selected row above the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxView {
    /// Where the selection is, from the inbox down: `Inbox`, the title of its group, the folders of its item, and its
    /// number or its title.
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
    /// How many rows it lists, also the ones in a collapsed folder.
    pub count: usize,
    pub lines: Vec<LineView>,
}

impl GroupView {
    /// Its rows, without the lines of its folders.
    pub fn rows(&self) -> impl Iterator<Item = &RowView> {
        self.lines.iter().filter_map(|line| match line {
            LineView::Row(row) => Some(row),
            LineView::Folder(_) => None,
        })
    }
}

/// One line under the title of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineView {
    Folder(FolderView),
    Row(RowView),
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

/// One row of the list. It shows what the row has attached, and nothing it lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub id: RowId,
    pub selected: bool,
    /// The columns before the row: a blank one for each folder it is in, and a line of the tree for each row it is
    /// under.
    pub guides: Vec<Guide>,
    pub icon: RowIcon,
    /// The number of its pull request.
    pub number: Option<u64>,
    pub title: String,
    /// The dot of a row that is unread, for the head that counts. A row that is read, or has nothing to read,
    /// has none.
    pub dot: Option<Dot>,
    /// The title of its pull request, when the row is not called by it.
    pub detail: Option<String>,
    pub badges: Vec<String>,
    /// Whether a search found it outside the window of time, which lists it all the same.
    pub outside: bool,
    pub session: Option<SessionId>,
    /// How the checks of its pull request stand, when it has checks.
    pub checks: Option<ChecksMark>,
}

/// One column of the tree that is drawn before a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guide {
    /// The row hangs here, and a row of the same parent comes after it.
    Branch,
    /// The row hangs here, and it is the last of its parent.
    LastBranch,
    /// A row above continues past this one.
    Pass,
    /// Nothing continues here.
    Blank,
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

/// Everything about the selected row on one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strip {
    pub icon: RowIcon,
    /// The number of its pull request.
    pub number: Option<u64>,
    /// The title of its pull request, or what the row is called alone when it has none.
    pub title: String,
    /// What the row is called alone, `widgets/0.19/login`, when `title` is the one of its pull request.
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
    let listed = arrange::listed(inbox.inbox(), listing);
    let (items_left_out, unread_left_out) = arrange::left_out(inbox.inbox(), listing);
    let items_under = |filter: Filter| {
        let listing = Listing {
            filter,
            ..inbox.listing(&words)
        };
        arrange::listed(inbox.inbox(), listing)
            .iter()
            .map(|(_, items)| items.len())
            .sum()
    };
    let groups: Vec<GroupView> = listed
        .iter()
        .map(|(group, items)| group_view(group, items, listing))
        .collect();
    let rows_in_the_inbox = arrange::every_row(inbox.inbox()).count();
    let empty = match (rows_in_the_inbox, groups.is_empty()) {
        (0, _) => Some(Empty::NoRows),
        (_, true) => Some(Empty::NoneKept),
        (_, false) => None,
    };
    let selected = inbox.selected().and_then(|selected| {
        listed.iter().find_map(|(group, items)| {
            items.iter().find_map(|item| {
                let mut rows = arrange::with_rows_under(item).into_iter();
                let row = rows.find(|row| row.id == selected)?;
                Some(Selected { group, item, row })
            })
        })
    });
    let view = InboxView {
        crumbs: crumbs(selected),
        strip: selected.map(|selected| strip(selected.row)),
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

/// The selected row, and where it is.
#[derive(Clone, Copy)]
struct Selected<'a> {
    group: &'a Group,
    /// The item it is, or is under.
    item: &'a Row,
    row: &'a Row,
}

fn crumbs(selected: Option<Selected<'_>>) -> Vec<String> {
    let mut crumbs = vec!["Inbox".to_owned()];
    if let Some(Selected { group, item, row }) = selected {
        crumbs.extend(group.title.clone());
        crumbs.extend(item.folders.iter().cloned());
        crumbs.push(match row.pull_request() {
            Some(pull_request) => format!("#{}", pull_request.number),
            None => row.title.clone(),
        });
    }
    crumbs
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
                let mut rows = Vec::new();
                draw(
                    item,
                    &vec![Guide::Blank; depth],
                    listing.selected,
                    &mut rows,
                );
                rows[0].outside = listing.found_outside(item);
                lines.extend(rows.into_iter().map(LineView::Row));
            }
        }
    }
    GroupView {
        id: group.id.clone(),
        title: group.title.clone(),
        count: rows_of(items).count(),
        lines,
    }
}

/// Each of `items` with every row under it.
fn rows_of<'a>(items: &[&'a Row]) -> impl Iterator<Item = &'a Row> {
    items.iter().flat_map(|item| arrange::with_rows_under(item))
}

/// Adds `row` and the rows under it to `rows`. `guides` are the columns of the tree before `row`.
fn draw(row: &Row, guides: &[Guide], selected: Option<&str>, rows: &mut Vec<RowView>) {
    let pull_request = row.pull_request();
    rows.push(RowView {
        id: RowId::new(&row.id),
        selected: selected == Some(row.id.as_str()),
        guides: guides.to_vec(),
        icon: icon(row),
        number: pull_request.map(|pull_request| pull_request.number),
        title: row.title.clone(),
        dot: match row.state {
            Some(ReadState::Unread { new }) => Some(Dot { new }),
            Some(ReadState::Read) | None => None,
        },
        detail: pull_request
            .filter(|pull_request| pull_request.title != row.title)
            .map(|pull_request| pull_request.title.clone()),
        badges: row.badges.clone(),
        outside: false,
        session: row.session().map(|(id, _)| id.clone()),
        checks: pull_request
            .and_then(|pull_request| checks(pull_request.checks).map(|checks| checks.mark)),
    });
    // Under a row, its own column stops being a branch: it passes on when rows of its parent follow.
    let mut under: Vec<Guide> = guides
        .iter()
        .map(|guide| match guide {
            Guide::Branch | Guide::Pass => Guide::Pass,
            Guide::LastBranch | Guide::Blank => Guide::Blank,
        })
        .collect();
    under.push(Guide::Branch);
    let last = row.children.len().saturating_sub(1);
    for (at, child) in row.children.iter().enumerate() {
        if at == last {
            under.pop();
            under.push(Guide::LastBranch);
        }
        draw(child, &under, selected, rows);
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

fn strip(row: &Row) -> Strip {
    let pull_request = row.pull_request();
    let full_title = row.full_title.clone();
    Strip {
        icon: icon(row),
        number: pull_request.map(|pull_request| pull_request.number),
        title: match pull_request {
            Some(pull_request) => pull_request.title.clone(),
            None => full_title.clone().unwrap_or_else(|| row.title.clone()),
        },
        full_title: full_title.filter(|_| pull_request.is_some()),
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
        session: row.session().map(|(id, name)| SessionView {
            id: id.clone(),
            name: name.map_or_else(|| id.to_string(), str::to_owned),
        }),
        worktree: row.worktree().map(str::to_owned),
        badges: row.badges.clone(),
    }
}
