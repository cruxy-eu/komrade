//! The tiles of the inbox: which row is a workspace of its own, and which one is a repository of the workspace above it.
//!
//! A tile is what I select. What it opens is one of its repositories, by the name of that row.

use komrade_review_api::{Group, Row};

use crate::arrange::{self, Attached, Line, Listing, is_unread};

/// A row that is drawn as a tile, with the rows of its repositories when it has several.
#[derive(Debug, Clone)]
pub(crate) struct Tile<'a> {
    pub(crate) row: &'a Row,
    /// The tile it is under.
    pub(crate) parent: Option<&'a Row>,
    /// The rows of its repositories, or none when it is itself the row of the one it has.
    pub(crate) repositories: Vec<&'a Row>,
}

impl<'a> Tile<'a> {
    /// The rows it can open: its repositories, or itself.
    pub(crate) fn opens(&self) -> &[&'a Row] {
        if self.repositories.is_empty() {
            std::slice::from_ref(&self.row)
        } else {
            &self.repositories
        }
    }

    /// The row it opens when I select it: the first pull request with something unread, else its first pull request,
    /// else its first repository.
    pub(crate) fn opens_first(&self) -> &'a Row {
        let opens = self.opens();
        let mut pull_requests = opens.iter().filter(|row| row.pull_request().is_some());
        pull_requests
            .clone()
            .find(|row| is_unread(row))
            .or_else(|| pull_requests.next())
            .unwrap_or(&opens[0])
    }

    /// The row it can open that `row` names.
    pub(crate) fn opened(&self, row: &str) -> Option<&'a Row> {
        self.opens().iter().find(|it| it.id == row).copied()
    }
}

/// The tiles of `item`: itself, and each row under it that is no repository of the one above it, each before the ones
/// under it.
pub(crate) fn of_item(item: &Row) -> Vec<Tile<'_>> {
    let mut tiles = Vec::new();
    add(item, None, &mut tiles);
    tiles
}

fn add<'a>(row: &'a Row, parent: Option<&'a Row>, tiles: &mut Vec<Tile<'a>>) {
    let (repositories, under): (Vec<&Row>, Vec<&Row>) = row
        .children
        .iter()
        .partition(|child| is_repository_of(child, row));
    let under_repositories: Vec<&Row> = repositories.iter().flat_map(|it| &it.children).collect();
    tiles.push(Tile {
        row,
        parent,
        repositories,
    });
    for child in under_repositories.into_iter().chain(under) {
        add(child, Some(row), tiles);
    }
}

/// Whether `child` is a repository of the workspace `row`. A workspace of several repositories names no branch, and the
/// row of each is called as the repository, below the address of the workspace.
fn is_repository_of(child: &Row, row: &Row) -> bool {
    let (Some(address), Some(own)) = (&row.full_title, &child.full_title) else {
        return false;
    };
    let below = own
        .strip_prefix(address.as_str())
        .and_then(|below| below.strip_prefix('/'));
    row.branch().is_none() && below == Some(child.title.as_str())
}

/// The tiles that are drawn of the `listed` groups, in the order of the list. What is in a collapsed folder is not.
pub(crate) fn drawn<'a>(
    listed: &[arrange::ListedGroup<'a>],
    listing: Listing<'_>,
) -> Vec<Tile<'a>> {
    listed
        .iter()
        .flat_map(|(group, items)| arrange::lines(group, items, listing))
        .filter_map(|line| match line {
            Line::Item { item, .. } => Some(item),
            Line::Folder { .. } => None,
        })
        .flat_map(of_item)
        .collect()
}

/// Where a tile is, from its group down, its own name last: the lines above it and its name, or its address when that
/// says it.
pub(crate) fn place_of(group: &Group, item: &Row, tile: &Tile<'_>) -> Vec<String> {
    let mut place: Vec<String> = group.title.iter().cloned().collect();
    if let Some(below) = below_the_group(group, tile.row) {
        place.extend(below.split('/').map(str::to_owned));
        return place;
    }
    if tile.parent.is_none() {
        place.extend(item.folders.iter().cloned());
    }
    place.push(called(tile.row));
    place
}

/// The address of `row` below `group`, when it starts with the title of that.
pub(crate) fn below_the_group<'a>(group: &Group, row: &'a Row) -> Option<&'a str> {
    let title = group.title.as_deref()?;
    row.full_title
        .as_deref()?
        .strip_prefix(title)?
        .strip_prefix('/')
}

/// Whether no workspace and no worktree here is what `row` is about: it is there for its pull request or its branch.
pub(crate) fn has_no_workspace(row: &Row) -> bool {
    let is_about_a_change = row.branch().is_some() || row.pull_request().is_some();
    is_about_a_change
        && row.full_title.is_none()
        && row.worktree().is_none()
        && row.session().is_none()
}

/// What `row` is called in a few words: its title, or the number of a pull request that has no workspace, which is called
/// by its own title.
pub(crate) fn called(row: &Row) -> String {
    match row.pull_request() {
        Some(pull_request) if has_no_workspace(row) => arrange::reference(pull_request),
        _ => row.title.clone(),
    }
}

/// How a tile came to be under another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Under {
    /// Its branch is on one of the other.
    StackedOn,
    /// The other is on its branch.
    Below,
    /// A session of the other started it, or it was made from it.
    StartedFrom,
}

/// How `tile` came to be under its parent, whose rows are `opens`. Nothing for a row whose place says nothing of it.
pub(crate) fn under(tile: &Tile<'_>, opens: &[&Row]) -> Option<Under> {
    let changes = |rows: &[&Row]| -> Vec<_> {
        rows.iter()
            .filter_map(|row| {
                let base = row.branch().and_then(|(_, base)| base.map(str::to_owned));
                Some((row.change_ref()?, base, row.stack()))
            })
            .collect()
    };
    let above = changes(opens);
    for (change, base, place) in changes(tile.opens()) {
        for (of_parent, its_base, its_place) in &above {
            if change.repository != of_parent.repository {
                continue;
            }
            if base.as_ref() == Some(&of_parent.branch) {
                return Some(Under::StackedOn);
            }
            if its_base.as_ref() == Some(&change.branch) {
                return Some(Under::Below);
            }
            // A branch that no source stated is under the tile for its place in the stack alone.
            if let (true, Some((own, _)), Some((other, _))) =
                (has_no_workspace(tile.row), place, its_place)
            {
                return Some(if own > *other {
                    Under::StackedOn
                } else {
                    Under::Below
                });
            }
        }
    }
    let is_a_workspace = tile.row.full_title.is_some() || tile.row.worktree().is_some();
    is_a_workspace.then_some(Under::StartedFrom)
}
