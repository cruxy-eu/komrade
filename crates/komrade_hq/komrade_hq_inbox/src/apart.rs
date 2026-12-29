//! The worktrees of a project that nobody adopted and in which nothing goes on. A project may have a hundred of them, so
//! they are no tiles: they are behind one line of their project.

use std::collections::BTreeMap;

use komrade_hq_shell::RowId;
use komrade_review_api::{Adoption, Group, Inbox, Row};

use crate::arrange::{self, Attached, is_unread};
use crate::sessions::Sessions;
use crate::tiles;

/// The inbox without the worktrees that are behind a line, and those by their group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Apart {
    pub(crate) inbox: Inbox,
    behind: BTreeMap<String, Vec<Row>>,
    /// The row that stays only because it is selected.
    kept: Option<String>,
}

/// What a worktree behind a line is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorktreeLine {
    pub(crate) row: RowId,
    /// Its name with the folders it is in: `0.19/fix_retry`.
    pub(crate) name: String,
    /// The branch it has checked out, when its name does not say it.
    pub(crate) branch: Option<String>,
    pub(crate) unread: bool,
}

/// A worktree behind the line of its project.
#[derive(Debug, Clone)]
pub(crate) struct Worktree {
    pub(crate) line: WorktreeLine,
    /// Its directory on the daemon's machine.
    pub(crate) directory: String,
}

impl Apart {
    /// Takes the worktrees apart that are behind a line of `inbox`. The `selected` row stays, so the tile I am on does
    /// not leave under me.
    pub(crate) fn of(inbox: &Inbox, selected: Option<&str>) -> Self {
        let mut behind = BTreeMap::new();
        let mut inbox = inbox.clone();
        for group in &mut inbox.groups {
            let mut quiet = Vec::new();
            take_the_quiet(&mut group.rows, selected, &mut quiet);
            if !quiet.is_empty() {
                behind.insert(group.id.clone(), quiet);
            }
        }
        let kept = selected.filter(|selected| {
            arrange::every_row(&inbox).any(|row| row.id == *selected && is_quiet(row, None))
        });
        let kept = kept.map(str::to_owned);
        Self {
            inbox,
            behind,
            kept,
        }
    }

    /// Whether it is another one once `selected` is the selected row.
    pub(crate) fn changes_with(&self, selected: Option<&str>) -> bool {
        self.kept.as_deref() != selected
            && (self.kept.is_some()
                || self
                    .behind
                    .values()
                    .flatten()
                    .any(|row| Some(row.id.as_str()) == selected))
    }

    /// How many worktrees are behind the line of `group`.
    pub(crate) fn count(&self, group: &str) -> usize {
        self.behind.get(group).map_or(0, Vec::len)
    }

    /// The worktree of `row`, when it is behind a line.
    pub(crate) fn worktree(&self, row: &str) -> Option<Worktree> {
        let mut behind = self.behind.iter();
        behind.find_map(|(group, rows)| {
            let row = rows.iter().find(|it| it.id == row)?;
            worktree(self.inbox.group(group)?, row)
        })
    }

    /// The worktrees behind the line of `group` that have every one of `words`, as a search of the inbox reads a row,
    /// by their names.
    pub(crate) fn behind(&self, group: &str, words: &[String]) -> Vec<Worktree> {
        let Some((group, rows)) = self.inbox.group(group).zip(self.behind.get(group)) else {
            return Vec::new();
        };
        // Nothing goes on in them, so there is no session to read.
        let sessions = Sessions::default();
        let mut worktrees: Vec<Worktree> = rows
            .iter()
            .filter(|row| arrange::has_words(group, row, row, &sessions, words))
            .filter_map(|row| worktree(group, row))
            .collect();
        worktrees.sort_by(|one, other| one.line.name.cmp(&other.line.name));
        worktrees
    }
}

/// Moves the rows of `rows`, at any depth, that are behind a line to `quiet`, each without the rows under it.
fn take_the_quiet(rows: &mut Vec<Row>, selected: Option<&str>, quiet: &mut Vec<Row>) {
    for mut row in std::mem::take(rows) {
        let is_quiet = is_quiet(&row, selected);
        take_the_quiet(&mut row.children, selected, quiet);
        if is_quiet {
            quiet.push(row);
        } else {
            rows.push(row);
        }
    }
}

/// Whether nobody adopted the worktree of `row` and nothing goes on in it, or in a row under it: no session of komrade,
/// and no pull request that the inbox lists.
fn is_quiet(row: &Row, selected: Option<&str>) -> bool {
    row.adoption == Some(Adoption::NotAdopted)
        && row.worktree().is_some()
        && row.session().is_none()
        && row.pull_request().is_none()
        && Some(row.id.as_str()) != selected
        && row.children.iter().all(|child| is_quiet(child, selected))
}

fn worktree(group: &Group, row: &Row) -> Option<Worktree> {
    let in_its_folders = || {
        let names = row.folders.iter().chain([&row.title]);
        names.cloned().collect::<Vec<_>>().join("/")
    };
    let branch = row.branch().map(|(branch, _)| branch);
    Some(Worktree {
        line: WorktreeLine {
            row: RowId::new(&row.id),
            name: tiles::below_the_group(group, row).map_or_else(in_its_folders, str::to_owned),
            branch: branch
                .filter(|branch| *branch != row.title)
                .map(str::to_owned),
            unread: is_unread(row),
        },
        directory: row.worktree()?.to_owned(),
    })
}
