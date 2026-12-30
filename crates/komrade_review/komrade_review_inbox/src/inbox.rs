//! The inbox: groups of rows, and the sources they were learned from.
//!
//! It is what a screen is built from, and it says nothing of where a row comes from:
//! a row has a name, a title, badges, whatever is attached to it, and the rows under it.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{Repository, RepositoryCode};
use komrade_review::{
    ChangeHead, ChangeId, Changes, PullRequestSummary, ReadState, Source, Timestamp, VerdictNow,
};

use crate::names::{GroupId, RowId};
use crate::row::{Adoption, Attachment, CheckoutAt, StatedGroup, StatedRow};

/// One row of the inbox. Its name and its title are all it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: RowId,
    /// What it is called below the lines it is listed under.
    pub title: String,
    /// What it is called where it stands alone, when its title does not say it all.
    pub full_title: Option<String>,
    /// On a row of a group, an item: the folders of the group that it is listed in, the outermost first.
    ///
    /// A folder is no row and no item: it is there because an item is in it, and it says nothing of its own.
    pub folders: Vec<String>,
    /// How I stand with the change of its branch, for the head that counts.
    /// `None` when the row names no branch, the change has no head to read, or no head counts.
    pub state: Option<ReadState>,
    /// How many threads on the change of its branch a session answered, which wait for me. It makes nothing unread, and is
    /// 0 when no head counts.
    pub answered: usize,
    /// My last verdict on that change, for the head that counts.
    pub last_verdict: Option<VerdictNow>,
    /// There for a worktree that a project has and that is no workspace of it, and for no other row.
    pub adoption: Option<Adoption>,
    /// There for a workspace: the other repositories of its project that I may add to it now.
    pub can_join: Vec<Repository>,
    /// Short words that are shown next to the title.
    pub badges: Vec<String>,
    /// What the row is about. There may be nothing.
    pub attachments: Vec<Attachment>,
    /// The rows under it.
    pub children: Vec<Row>,
    /// On a row of a group, an item: the newest moment that counts of the item and everything under it.
    /// `None` on a row under another, and on an item of which nothing is known.
    pub changed_at: Option<Timestamp>,
}

/// Rows that are listed together, as the ones of one project. A row of a group, with everything under it, is an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// What names it, which stays the same while its title may change.
    pub id: GroupId,
    pub title: Option<String>,
    /// The rows that sources stated, in the order they stated them, and after them the changes that no checkout has.
    pub rows: Vec<Row>,
}

/// What the inbox shows: the groups, by their name, and the sources they were learned from,
/// each with how current it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inbox {
    /// The sources of rows first, and then each forge, by their names.
    pub sources: Vec<Source>,
    pub groups: Vec<Group>,
}

impl Inbox {
    /// Arranges what the sources stated, hangs on each row what review knows of its change,
    /// and gives each change that no checkout has an item.
    ///
    /// - Each of the `stated_groups` is there, also with no row in it.
    /// - A row is listed under the row it names as its parent, and in its group otherwise.
    ///   A parent that nobody states, or that leads back to the row, is none.
    /// - A row of a group keeps the folders it was stated in, and one that is under another has none:
    ///   it is where the other is.
    ///   Its title then says what the lines above it do not: its own folders when it is from other ones, wherever the
    ///   row ends up.
    /// - A row that names a branch gets the pull request of that change, with the code of its repository when `codes`
    ///   has one, and the place of that change in its stack.
    /// - A row of a group that names a branch gets its stack as rows under it:
    ///   the changes below it, the nearest first, and the ones stacked on it, each under the one it is stacked on.
    ///   A row under it, at any depth, that names a branch of that stack is the row of that branch, so no branch is
    ///   listed twice under an item. Of several that name one branch the first is, and the others are listed under it.
    ///   Which of them is below and which is stacked on it, their places say.
    /// - A change with a pull request that none of those rows names gets a row of a group of its own,
    ///   with its stack under it: in the first group, by name, that holds a row of its repository,
    ///   one of a project of `[projects]` after every other,
    ///   and in a group named after its repository when there is none.
    ///   Of several such changes in one stack, the one nearest to the root gets the row.
    ///
    /// - With a head that counts as unread, each row that names a branch says how I stand with its change, for that
    ///   head. Without one, no row says it.
    ///
    /// - Each item says when it last changed: the newest of the moments that count of it and every row under it.
    ///   A commit here, what a forge says of a pull request, and a session that starts or does something count.
    ///   My reading does not.
    ///
    /// Of two rows with one name, the one stated first is the row.
    pub(crate) fn build<'a>(
        sources: Vec<Source>,
        stated_groups: impl IntoIterator<Item = &'a StatedGroup>,
        stated: impl IntoIterator<Item = &'a StatedRow>,
        changes: Changes<'_>,
        unread: Option<ChangeHead>,
        codes: &BTreeMap<Repository, RepositoryCode>,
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
        let arranged = Arranged {
            under,
            changes,
            unread,
            codes,
        };
        for StatedGroup { id, title } in stated_groups {
            groups.entry(id.clone()).or_insert(Group {
                id: id.clone(),
                title: title.clone(),
                rows: Vec::new(),
            });
        }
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
            group.rows.push(Row {
                folders: item.folders.clone(),
                ..arranged.item(item)
            });
        }
        arranged.list_the_changes_with_no_checkout(&mut groups);
        for group in groups.values_mut() {
            for item in &mut group.rows {
                item.changed_at = with_the_rows_under([&*item])
                    .flat_map(|row| {
                        let stated = by_id
                            .get(&row.id)
                            .into_iter()
                            .flat_map(|stated| [stated.started_at, stated.active_at]);
                        let of_its_change =
                            named(row).and_then(|change| last_moved(change, changes));
                        stated.chain([of_its_change])
                    })
                    .flatten()
                    .max();
            }
        }
        Self {
            sources,
            groups: groups.into_values().collect(),
        }
    }

    /// Every row, each before the rows under it.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        with_the_rows_under(self.groups.iter().flat_map(|group| &group.rows))
    }
}

/// Each of `rows` before the rows under it, at any depth.
fn with_the_rows_under<'a>(
    rows: impl IntoIterator<Item = &'a Row>,
) -> impl Iterator<Item = &'a Row> {
    let mut pending: Vec<&Row> = rows.into_iter().collect();
    pending.reverse();
    std::iter::from_fn(move || {
        let row = pending.pop()?;
        pending.extend(row.children.iter().rev());
        Some(row)
    })
}

/// The last activity of `change`: a commit here, what its forge last said of its pull request, or a review that I finished.
fn last_moved(change: &ChangeId, changes: Changes<'_>) -> Option<Timestamp> {
    let heads = changes.heads(change)?;
    let pushed = changes
        .summary(change)
        .and_then(|summary| summary.pull_request.as_ref())
        .map(|pull_request| pull_request.updated_at);
    let local = heads.local.as_ref().map(|local| local.at);
    [local, pushed, changes.reviewed_at(change)]
        .into_iter()
        .flatten()
        .max()
}

/// The change that a row names: the first branch attached to it.
fn named(row: &Row) -> Option<&ChangeId> {
    row.attachments
        .iter()
        .find_map(|attachment| match attachment {
            Attachment::Branch { change, .. } => Some(change),
            _ => None,
        })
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

/// What `stated` is called under `above`, the nearest row above it that a source stated, or as an item without one:
/// no more than what the lines above it do not say. A row that says nothing of where it is has its title everywhere.
fn title_under(stated: &StatedRow, above: Option<&StatedRow>) -> String {
    let (Some(above), Some(full_title)) = (above, &stated.full_title) else {
        return stated.title.clone();
    };
    let group_of = |row: &StatedRow| row.group.as_ref().map(|group| group.id.clone());
    if group_of(stated) != group_of(above) {
        return full_title.clone();
    }
    let in_above = [above.folders.as_slice(), std::slice::from_ref(&above.title)].concat();
    if stated.folders == above.folders || stated.folders == in_above {
        return stated.title.clone();
    }
    [
        stated.folders.as_slice(),
        std::slice::from_ref(&stated.title),
    ]
    .concat()
    .join("/")
}

/// Where a change of the stack of an item is, seen from the item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The item's change is stacked on it.
    Below,
    /// It is stacked on the item's change.
    Stacked,
}

/// The rows stated under an item that are in its stack, by the change that each names.
type Placed<'a> = BTreeMap<&'a ChangeId, Vec<&'a StatedRow>>;

/// The stated rows by the row each is listed under, and what review knows of the changes.
struct Arranged<'a, 'r> {
    under: BTreeMap<&'a RowId, Vec<&'a StatedRow>>,
    changes: Changes<'r>,
    unread: Option<ChangeHead>,
    codes: &'r BTreeMap<Repository, RepositoryCode>,
}

impl Arranged<'_, '_> {
    /// A row of a group that a source stated: with the stack of its change, and the rows that are stated under it.
    fn item(&self, stated: &StatedRow) -> Row {
        let (mut children, placed) = match stated.branch() {
            Some((change, _)) => {
                let placed = self.placed_in_the_stack(stated, change);
                (
                    self.stack_of(&stated.id, Some(stated), change, &placed),
                    placed,
                )
            }
            None => (Vec::new(), Placed::new()),
        };
        children.extend(self.under_in_no_stack(stated, &placed));
        self.stated(stated, None, children)
    }

    /// The rows stated under `item`, at any depth, that name a change of the stack of `change`, by that change.
    fn placed_in_the_stack(&self, item: &StatedRow, change: &ChangeId) -> Placed<'_> {
        let mut stack: BTreeSet<&ChangeId> = self.changes.below(change).into_iter().collect();
        let mut pending = self.changes.stacked_on(change);
        while let Some(stacked) = pending.pop() {
            if stack.insert(stacked) {
                pending.extend(self.changes.stacked_on(stacked));
            }
        }
        let mut placed = Placed::new();
        let mut pending: Vec<&StatedRow> = self.stated_directly_under(item).rev().collect();
        while let Some(row) = pending.pop() {
            pending.extend(self.stated_directly_under(row).rev());
            if let Some((named, _)) = row.branch()
                && stack.contains(named)
            {
                placed.entry(named).or_default().push(row);
            }
        }
        placed
    }

    fn stated_directly_under(
        &self,
        stated: &StatedRow,
    ) -> impl DoubleEndedIterator<Item = &StatedRow> + use<'_> {
        self.under.get(&stated.id).into_iter().flatten().copied()
    }

    /// The rows stated under `stated` that are not `placed` in the stack of the item they are under.
    fn under_in_no_stack(&self, stated: &StatedRow, placed: &Placed<'_>) -> Vec<Row> {
        self.stated_directly_under(stated)
            .filter(|row| {
                let of_its_change = row.branch().and_then(|(change, _)| placed.get(change));
                !of_its_change.is_some_and(|rows| rows.iter().any(|it| it.id == row.id))
            })
            .map(|row| self.stated(row, Some(stated), self.under_in_no_stack(row, placed)))
            .collect()
    }

    /// A row that a source stated, with `children` under it. `above` is the nearest row above it that one stated.
    fn stated(&self, stated: &StatedRow, above: Option<&StatedRow>, children: Vec<Row>) -> Row {
        Row {
            id: stated.id.clone(),
            title: title_under(stated, above),
            full_title: stated.full_title.clone(),
            folders: Vec::new(),
            state: self.state_of(stated.branch().map(|(change, _)| change)),
            answered: self.answered_in(stated.branch().map(|(change, _)| change)),
            last_verdict: self.verdict_on(stated.branch().map(|(change, _)| change)),
            adoption: stated.adoption,
            can_join: stated.can_join.clone(),
            badges: stated.badges.clone(),
            attachments: self.attachments(stated),
            children,
            changed_at: None,
        }
    }

    /// How many threads of `change` wait for me, in an inbox that a head counts for.
    fn answered_in(&self, change: Option<&ChangeId>) -> usize {
        match (change, self.unread) {
            (Some(change), Some(_)) => self.changes.answered(change),
            (None, _) | (_, None) => 0,
        }
    }

    fn verdict_on(&self, change: Option<&ChangeId>) -> Option<VerdictNow> {
        self.changes.verdict(change?, self.unread?)
    }

    /// How I stand with `change`, for the head that counts, when one does.
    fn state_of(&self, change: Option<&ChangeId>) -> Option<ReadState> {
        self.changes.read_state(change?, self.unread?)
    }

    /// The stack of the change of the item `item`, as rows: the changes below it, the nearest first,
    /// and then the ones stacked on it. `above` is the item, when a source stated it.
    fn stack_of(
        &self,
        item: &RowId,
        above: Option<&StatedRow>,
        change: &ChangeId,
        placed: &Placed<'_>,
    ) -> Vec<Row> {
        let below = self.changes.below(change).into_iter();
        let stacked = self.changes.stacked_on(change).into_iter();
        below
            .map(|below| (below, Side::Below))
            .chain(stacked.map(|stacked| (stacked, Side::Stacked)))
            .map(|(of_the_stack, side)| self.of_the_stack(item, above, of_the_stack, side, placed))
            .collect()
    }

    /// The row of a change of the stack of the item `item`: the first of the rows that are `placed` there, with the
    /// others under it, or one named after the item and the branch when none is.
    /// Under a change that is stacked on the item's are the changes stacked on it.
    /// `above` is the nearest row above it that a source stated.
    fn of_the_stack(
        &self,
        item: &RowId,
        above: Option<&StatedRow>,
        change: &ChangeId,
        side: Side,
        placed: &Placed<'_>,
    ) -> Row {
        let of_the_change = placed.get(change).and_then(|rows| rows.split_first());
        let mut children = Vec::new();
        if side == Side::Stacked {
            let above = of_the_change.map(|(first, _)| *first).or(above);
            for stacked in self.changes.stacked_on(change) {
                children.push(self.of_the_stack(item, above, stacked, Side::Stacked, placed));
            }
        }
        if let Some((first, others)) = of_the_change {
            children.extend(self.under_in_no_stack(first, placed));
            children.extend(others.iter().map(|other| {
                self.stated(other, Some(first), self.under_in_no_stack(other, placed))
            }));
            return self.stated(first, above, children);
        }
        Row {
            id: RowId::new(&format!("{item}/{}", change.branch)),
            title: self.title_of(change),
            full_title: None,
            folders: Vec::new(),
            state: self.state_of(Some(change)),
            answered: self.answered_in(Some(change)),
            last_verdict: self.verdict_on(Some(change)),
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments: self.of_the_change(change),
            children,
            changed_at: None,
        }
    }

    /// What is attached to a stated row, with what review knows of its change:
    /// the base of that change, its pull request, and its place in its stack.
    /// A branch that review does not know keeps the base that was stated.
    fn attachments(&self, stated: &StatedRow) -> Vec<Attachment> {
        let mut attachments: Vec<Attachment> = stated
            .attachments
            .iter()
            .map(|attachment| match attachment {
                Attachment::Branch { change, base } => Attachment::Branch {
                    change: change.clone(),
                    base: match self.changes.summary(change) {
                        Some(summary) => summary.base.clone(),
                        None => base.clone(),
                    },
                },
                other => other.clone(),
            })
            .collect();
        if let Some((change, _)) = stated.branch() {
            attachments.extend(self.hung_on(change));
            attachments.extend(self.not_open_for_me(stated, change));
        }
        attachments
    }

    /// The pull request of `change` when none is open that concerns me: the merged one, unless another one says more,
    /// as [`MergedBranch::current`] says, and else that other one. With a merged one, whether the checkout of `stated`
    /// is at a commit that was merged, by that one or another.
    ///
    /// [`MergedBranch::current`]: komrade_review::MergedBranch::current
    fn not_open_for_me(&self, stated: &StatedRow, change: &ChangeId) -> Option<Attachment> {
        if self.pull_request(change).is_some() {
            return None;
        }
        let of_branch = self.changes.merged(change)?;
        let code = self.codes.get(&change.repository).cloned();
        let Some(merged) = of_branch.current() else {
            let unmerged = of_branch.unmerged.clone()?;
            return Some(Attachment::UnmergedPullRequest { unmerged, code });
        };
        let head = stated.head.as_ref()?;
        let checkout = match of_branch.at(&head.commit) {
            Some(_) => CheckoutAt::MergedCommit,
            None => CheckoutAt::AnotherCommit,
        };
        Some(Attachment::MergedPullRequest {
            number: merged.number,
            code,
            checkout,
            details: merged.details.clone(),
        })
    }

    /// What is attached to a row of `change` that no source stated:
    /// its branch with its base, and what review knows of it.
    fn of_the_change(&self, change: &ChangeId) -> Vec<Attachment> {
        let base = self
            .changes
            .summary(change)
            .and_then(|summary| summary.base.clone());
        let mut attachments = vec![Attachment::Branch {
            change: change.clone(),
            base,
        }];
        attachments.extend(self.hung_on(change));
        attachments
    }

    /// What review knows of `change` that is a thing of its own: its pull request, and its place in its stack.
    fn hung_on(&self, change: &ChangeId) -> Vec<Attachment> {
        let pull_request = self
            .pull_request(change)
            .map(|summary| Attachment::PullRequest {
                summary: Box::new(summary.clone()),
                code: self.codes.get(&change.repository).cloned(),
            });
        let place = self
            .changes
            .summary(change)
            .and_then(|summary| summary.stack.clone())
            .map(Attachment::Stack);
        pull_request.into_iter().chain(place).collect()
    }

    fn pull_request(&self, change: &ChangeId) -> Option<&PullRequestSummary> {
        self.changes.summary(change)?.pull_request.as_ref()
    }

    /// What a row that no source stated is called: the title of the pull request of its change, or its branch.
    fn title_of(&self, change: &ChangeId) -> String {
        self.pull_request(change)
            .map_or_else(|| change.branch.to_string(), |pr| pr.title.clone())
    }

    /// Gives each change with a pull request that no row of `groups` names a row of a group, with its stack under it.
    ///
    /// The ones nearest to the root of their stack come first, so a change that such a row lists in its stack
    /// gets no row of its own.
    fn list_the_changes_with_no_checkout(&self, groups: &mut BTreeMap<GroupId, Group>) {
        let mut homes: BTreeMap<Repository, GroupId> = BTreeMap::new();
        let mut listed: BTreeSet<ChangeId> = BTreeSet::new();
        let mut in_order: Vec<&Group> = groups.values().collect();
        in_order.sort_by_key(|group| group.id.is_of_configured_project());
        for group in in_order {
            for change in with_the_rows_under(&group.rows).filter_map(named) {
                homes
                    .entry(change.repository.clone())
                    .or_insert_with(|| group.id.clone());
                listed.insert(change.clone());
            }
        }
        let mut with_no_checkout: Vec<(usize, &PullRequestSummary, &ChangeId)> = self
            .changes
            .ids()
            .filter(|change| !listed.contains(*change))
            .filter_map(|change| {
                let depth = self.changes.below(change).len();
                Some((depth, self.pull_request(change)?, change))
            })
            .collect();
        with_no_checkout.sort_by_key(|(depth, pull_request, change)| {
            (*depth, &change.repository, pull_request.number)
        });
        for (_, _, change) in with_no_checkout {
            if listed.contains(change) {
                continue;
            }
            let row = self.of_no_checkout(change);
            listed.extend(with_the_rows_under([&row]).filter_map(named).cloned());
            let repository = &change.repository;
            let home = homes
                .get(repository)
                .cloned()
                .unwrap_or_else(|| GroupId::new(&format!("repository:{repository}")));
            let group = groups.entry(home.clone()).or_insert_with(|| Group {
                id: home,
                title: Some(format!("{}/{}", repository.owner(), repository.name())),
                rows: Vec::new(),
            });
            group.rows.push(row);
        }
    }

    /// The row of a group of a change that no checkout has: named after the change,
    /// called by the title of its pull request, with its stack under it.
    fn of_no_checkout(&self, change: &ChangeId) -> Row {
        let id = RowId::new(&format!("change:{}:{}", change.repository, change.branch));
        let children = self.stack_of(&id, None, change, &Placed::new());
        Row {
            id,
            title: self.title_of(change),
            full_title: None,
            folders: Vec::new(),
            state: self.state_of(Some(change)),
            answered: self.answered_in(Some(change)),
            last_verdict: self.verdict_on(Some(change)),
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments: self.of_the_change(change),
            children,
            changed_at: None,
        }
    }
}
