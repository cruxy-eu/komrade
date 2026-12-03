//! What the window shows now, worked out from the state: plain values that the shell draws.

use komrade_kernel::SessionId;
use komrade_review_api::{Checks, Concern, Group, Row, Source, Timestamp};

use crate::arrange::{self, Attached, Filter};
use crate::change::{self, ChangeView};
use crate::hq::{Connection, Hq};
use crate::keymap::{self, Hint};

/// What the window shows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub connection: Connection,
    /// When review last said something. While the stream is not live, the inbox is as of this moment.
    pub as_of: Option<Timestamp>,
    /// Where the selection is, from the inbox down: `Inbox`, the title of its group, and its number or its title.
    pub crumbs: Vec<String>,
    pub inbox: InboxView,
    /// The selected row on one line, or nothing while no row is selected.
    pub strip: Option<Strip>,
    /// What the selected row changes: its files, and the diff of the file I am at.
    pub change: ChangeView,
    /// The keys that work now.
    pub hints: Vec<Hint>,
}

/// The inbox as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxView {
    pub filter: Filter,
    /// How many rows the inbox has.
    pub all: usize,
    /// How many of them have a pull request.
    pub with_pull_request: usize,
    /// The search, while there is one.
    pub search: Option<SearchView>,
    /// The groups that have a row to list, in the order of review.
    pub groups: Vec<GroupView>,
    /// Why no group is listed, when none is.
    pub empty: Option<Empty>,
    /// Where the inbox was learned from, each with how current it is.
    pub sources: Vec<Source>,
}

/// The search of the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchView {
    pub query: String,
    /// Whether the keys are in its field.
    pub focused: bool,
}

/// Why the list is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// The inbox has no row. Its sources say why.
    NoRows,
    /// The inbox has rows, and the search and the filter keep none.
    NoneKept,
}

/// One group of the list, with its rows in the order they are drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    pub id: String,
    pub title: Option<String>,
    pub rows: Vec<RowView>,
}

/// One row of the list. It shows what the row has attached, and nothing it lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub id: String,
    pub selected: bool,
    /// The lines of the tree before the row, one for each row it is under. A row of a group has none.
    pub guides: Vec<Guide>,
    pub icon: RowIcon,
    /// The number of its pull request.
    pub number: Option<u64>,
    pub title: String,
    /// The title of its pull request, when the row is not called by it.
    pub detail: Option<String>,
    pub badges: Vec<String>,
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

/// Everything about the selected row on one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strip {
    pub icon: RowIcon,
    /// The number of its pull request.
    pub number: Option<u64>,
    /// The title of its pull request, or of the row when it has none.
    pub title: String,
    pub checks: Option<ChecksView>,
    pub draft: bool,
    /// Why its pull request concerns me.
    pub concern: Option<Concern>,
    /// The login that opened its pull request.
    pub author: Option<String>,
    pub branch: Option<BranchView>,
    /// The place of its branch in its stack.
    pub stack: Option<StackView>,
    pub session: Option<SessionId>,
    /// The path of its worktree.
    pub worktree: Option<String>,
    pub badges: Vec<String>,
}

pub(crate) fn of(hq: &Hq) -> View {
    let words = hq.words();
    let listed = arrange::listed(hq.inbox(), hq.filter(), &words);
    let groups: Vec<GroupView> = listed
        .iter()
        .map(|(group, items)| group_view(group, items, hq.selected()))
        .collect();
    let all = arrange::every_row(hq.inbox()).count();
    let empty = match (all, groups.is_empty()) {
        (0, _) => Some(Empty::NoRows),
        (_, true) => Some(Empty::NoneKept),
        (_, false) => None,
    };
    let selected = hq.selected().and_then(|selected| {
        listed.iter().find_map(|(group, items)| {
            items
                .iter()
                .flat_map(|item| arrange::with_rows_under(item))
                .find(|row| row.id == selected)
                .map(|row| (*group, row))
        })
    });
    let search = hq.search();
    let change = change::of(hq, selected.map(|(_, row)| row));
    View {
        connection: hq.connection(),
        as_of: hq.as_of(),
        crumbs: crumbs(selected),
        inbox: InboxView {
            filter: hq.filter(),
            all,
            with_pull_request: arrange::every_row(hq.inbox())
                .filter(|row| row.pull_request().is_some())
                .count(),
            search: search.map(|search| SearchView {
                query: search.query.clone(),
                focused: search.focused,
            }),
            groups,
            empty,
            sources: hq.inbox().sources.clone(),
        },
        strip: selected.map(|(_, row)| strip(row)),
        hints: keymap::hints(
            hq.focus(),
            search.is_some(),
            matches!(change, ChangeView::Files(_)),
        ),
        change,
    }
}

fn crumbs(selected: Option<(&Group, &Row)>) -> Vec<String> {
    let mut crumbs = vec!["Inbox".to_owned()];
    if let Some((group, row)) = selected {
        crumbs.extend(group.title.clone());
        crumbs.push(match row.pull_request() {
            Some(pull_request) => format!("#{}", pull_request.number),
            None => row.title.clone(),
        });
    }
    crumbs
}

fn group_view(group: &Group, items: &[&Row], selected: Option<&str>) -> GroupView {
    let mut rows = Vec::new();
    for item in items {
        draw(item, &[], selected, &mut rows);
    }
    GroupView {
        id: group.id.clone(),
        title: group.title.clone(),
        rows,
    }
}

/// Adds `row` and the rows under it to `rows`. `guides` are the columns of the tree before `row`.
fn draw(row: &Row, guides: &[Guide], selected: Option<&str>, rows: &mut Vec<RowView>) {
    let pull_request = row.pull_request();
    rows.push(RowView {
        id: row.id.clone(),
        selected: selected == Some(row.id.as_str()),
        guides: guides.to_vec(),
        icon: icon(row),
        number: pull_request.map(|pull_request| pull_request.number),
        title: row.title.clone(),
        detail: pull_request
            .filter(|pull_request| pull_request.title != row.title)
            .map(|pull_request| pull_request.title.clone()),
        badges: row.badges.clone(),
        session: row.session().cloned(),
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
    Strip {
        icon: icon(row),
        number: pull_request.map(|pull_request| pull_request.number),
        title: pull_request.map_or_else(
            || row.title.clone(),
            |pull_request| pull_request.title.clone(),
        ),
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
        session: row.session().cloned(),
        worktree: row.worktree().map(str::to_owned),
        badges: row.badges.clone(),
    }
}
