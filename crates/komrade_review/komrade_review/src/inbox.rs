//! The inbox: groups of rows, and the sources they were learned from.
//!
//! It is what a screen is built from, and it says nothing of where a row comes from:
//! a row has a name, a title, badges, whatever is attached to it, and the rows under it.

use std::collections::{BTreeMap, BTreeSet};

use crate::change::ChangeId;
use crate::row::{Attachment, StatedRow};
use crate::source::Source;
use crate::stack::Branches;
use crate::vocabulary::{GroupId, RowId};

/// One row of the inbox. Its name and its title are all it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: RowId,
    pub title: String,
    /// Short words that are shown next to the title.
    pub badges: Vec<String>,
    /// What the row is about. There may be nothing.
    pub attachments: Vec<Attachment>,
    /// The rows under it.
    pub children: Vec<Row>,
}

/// Rows that are listed together, as the ones of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// What names it, which stays the same while its title may change.
    pub id: GroupId,
    pub title: Option<String>,
    /// In the order their sources stated them.
    pub rows: Vec<Row>,
}

/// What review shows: the groups, by their name, and the sources they were learned from,
/// each with how current it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inbox {
    /// The sources of rows first, and then each forge, by their names.
    pub sources: Vec<Source>,
    pub groups: Vec<Group>,
}

impl Inbox {
    /// Arranges what the sources stated, and hangs on each row what review knows of its branch.
    ///
    /// - A row is listed under the row it names as its parent, and in its group otherwise.
    ///   A parent that nobody states, or that leads back to the row, is none.
    /// - A row that names a branch gets the pull request of that branch, and the place of that branch in its stack.
    /// - A row of a group that names a branch gets its stack as rows under it:
    ///   the branches below it, the nearest first, and the ones stacked on it, each under the one it is stacked on.
    ///   A row under it that names a branch of that stack is listed under that branch.
    ///   Which of them is below and which is stacked on it, their places say.
    ///
    /// Of two rows with one name, the one stated first is the row.
    pub(crate) fn build<'a>(
        sources: Vec<Source>,
        stated: impl IntoIterator<Item = &'a StatedRow>,
        branches: &Branches,
    ) -> Self {
        let mut by_id: BTreeMap<&RowId, &StatedRow> = BTreeMap::new();
        let mut rows: Vec<&StatedRow> = Vec::new();
        for row in stated {
            if !by_id.contains_key(&row.id) {
                by_id.insert(&row.id, row);
                rows.push(row);
            }
        }
        let mut under: BTreeMap<&RowId, Vec<&StatedRow>> = BTreeMap::new();
        let mut groups: BTreeMap<GroupId, Group> = BTreeMap::new();
        let mut items: Vec<&StatedRow> = Vec::new();
        for row in &rows {
            match parent(row, &by_id) {
                Some(parent) => under.entry(parent).or_default().push(row),
                None => items.push(row),
            }
        }
        let arranged = Arranged { under, branches };
        for item in items {
            let (id, title) = match &item.group {
                Some(group) => (group.id.clone(), group.title.clone()),
                None => (GroupId::new(""), None),
            };
            let group = groups.entry(id.clone()).or_insert(Group {
                id,
                title,
                rows: Vec::new(),
            });
            group.rows.push(arranged.item(item));
        }
        Self {
            sources,
            groups: groups.into_values().collect(),
        }
    }

    /// Every row, each before the rows under it.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        let mut pending: Vec<&Row> = self
            .groups
            .iter()
            .rev()
            .flat_map(|group| group.rows.iter().rev())
            .collect();
        std::iter::from_fn(move || {
            let row = pending.pop()?;
            pending.extend(row.children.iter().rev());
            Some(row)
        })
    }
}

/// The row that `row` is listed under: the one it names, when someone states it and it does not lead back to `row`.
fn parent<'a>(row: &'a StatedRow, by_id: &BTreeMap<&'a RowId, &'a StatedRow>) -> Option<&'a RowId> {
    let named = row.parent.as_ref()?;
    let mut seen = BTreeSet::from([&row.id]);
    let mut at = by_id.get(named)?;
    loop {
        if !seen.insert(&at.id) {
            return None;
        }
        match at.parent.as_ref().and_then(|above| by_id.get(above)) {
            Some(above) => at = above,
            None => return Some(named),
        }
    }
}

/// Where a branch of the stack of an item is, seen from the item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The item's branch is stacked on it.
    Below,
    /// It is stacked on the item's branch.
    Stacked,
}

/// The stated rows by the row each is listed under, and what review knows of the branches.
struct Arranged<'a> {
    under: BTreeMap<&'a RowId, Vec<&'a StatedRow>>,
    branches: &'a Branches,
}

impl Arranged<'_> {
    /// A row of a group: with the stack of its branch, and the rows that are stated under it.
    fn item(&self, stated: &StatedRow) -> Row {
        let under = self.under.get(&stated.id).map_or(&[][..], Vec::as_slice);
        let mut placed = BTreeSet::new();
        let mut children = Vec::new();
        if let Some((change, _)) = stated.branch() {
            for below in self.branches.below(change) {
                children.push(self.of_the_stack(stated, below, Side::Below, under, &mut placed));
            }
            for stacked in self.branches.stacked_on(change) {
                children.push(self.of_the_stack(
                    stated,
                    stacked,
                    Side::Stacked,
                    under,
                    &mut placed,
                ));
            }
        }
        let others = under.iter().filter(|row| !placed.contains(&row.id));
        children.extend(others.map(|row| self.stated_under(row)));
        Row {
            id: stated.id.clone(),
            title: stated.title.clone(),
            badges: stated.badges.clone(),
            attachments: self.attachments(stated),
            children,
        }
    }

    /// The row of a branch of the stack of `item`: named after the item and the branch,
    /// with the rows stated under the item that name that branch, and, for a branch stacked on the item's,
    /// the branches stacked on it.
    fn of_the_stack(
        &self,
        item: &StatedRow,
        change: &ChangeId,
        side: Side,
        under: &[&StatedRow],
        placed: &mut BTreeSet<RowId>,
    ) -> Row {
        let pull_request = self.branches.pull_request(change);
        let mut attachments = vec![Attachment::Branch {
            change: change.clone(),
            base: self.branches.base(change).cloned(),
        }];
        attachments.extend(
            pull_request
                .cloned()
                .map(Box::new)
                .map(Attachment::PullRequest),
        );
        attachments.extend(self.branches.place(change).map(Attachment::Stack));
        let mut children = Vec::new();
        if side == Side::Stacked {
            for stacked in self.branches.stacked_on(change) {
                children.push(self.of_the_stack(item, stacked, Side::Stacked, under, placed));
            }
        }
        for row in under {
            let names_it = row.branch().is_some_and(|(named, _)| named == change);
            if names_it && placed.insert(row.id.clone()) {
                children.push(self.stated_under(row));
            }
        }
        Row {
            id: RowId::new(&format!("{}/{}", item.id, change.branch)),
            title: pull_request.map_or_else(|| change.branch.to_string(), |pr| pr.title.clone()),
            badges: Vec::new(),
            attachments,
            children,
        }
    }

    /// A row that is stated under another: with the rows stated under it, and no stack of its own.
    fn stated_under(&self, stated: &StatedRow) -> Row {
        let under = self.under.get(&stated.id).map_or(&[][..], Vec::as_slice);
        Row {
            id: stated.id.clone(),
            title: stated.title.clone(),
            badges: stated.badges.clone(),
            attachments: self.attachments(stated),
            children: under.iter().map(|row| self.stated_under(row)).collect(),
        }
    }

    /// What is attached to a stated row, with what review knows of its branch:
    /// the base of that branch, its pull request, and its place in its stack.
    fn attachments(&self, stated: &StatedRow) -> Vec<Attachment> {
        let mut attachments: Vec<Attachment> = stated
            .attachments
            .iter()
            .map(|attachment| match attachment {
                Attachment::Branch { change, .. } => Attachment::Branch {
                    change: change.clone(),
                    base: self.branches.base(change).cloned(),
                },
                other => other.clone(),
            })
            .collect();
        if let Some((change, _)) = stated.branch() {
            let pull_request = self.branches.pull_request(change);
            attachments.extend(
                pull_request
                    .cloned()
                    .map(Box::new)
                    .map(Attachment::PullRequest),
            );
            attachments.extend(self.branches.place(change).map(Attachment::Stack));
        }
        attachments
    }
}
