//! Rows as a source states them, and what can be attached to one.

use std::path::PathBuf;

use komrade_kernel::SessionId;

use crate::change::ChangeId;
use crate::pull_request::PullRequestSummary;
use crate::vocabulary::{BranchName, GroupId, RowId, Timestamp};

/// Something a row is about. A row needs none, and may have several, of any kind.
///
/// The set is open: a new kind of thing is a new variant, and a row without it stays what it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attachment {
    /// A session that works on what the row shows.
    Session { id: SessionId },
    /// A worktree on the machine of the source.
    Worktree { path: PathBuf },
    /// A branch of a repository: the change that pull requests, diffs, marks and reviews hang off.
    /// Its base is the branch it is compared with, when someone knows one.
    Branch {
        change: ChangeId,
        base: Option<BranchName>,
    },
    /// What a forge says of a pull request. It is by far the largest of the kinds, so it is kept apart.
    PullRequest(Box<PullRequestSummary>),
    /// The place of the row's branch in its stack. A branch that is in no stack has none.
    Stack(StackPlace),
}

/// The place of a branch in its stack: the branches that are stacked on each other, from a trunk up.
///
/// It is what the forge says of the pull request of the branch, when the forge keeps stacks.
/// Otherwise review counts it from the bases of the branches it knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackPlace {
    /// The place in the stack, where 1 is the nearest to the trunk.
    /// Review counts from the root of the stack down, each branch before the ones stacked on it.
    pub position: u32,
    /// How many branches the stack has.
    pub size: u32,
    /// What names the stack on its forge, when the forge keeps it as one.
    pub id: Option<String>,
}

/// The group a source puts a row in: a name that stays, and what to call it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedGroup {
    pub id: GroupId,
    pub title: Option<String>,
}

/// A row as its source states it. Its name and its title are all it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedRow {
    pub id: RowId,
    /// The group it is listed in, when it is under no other row. Without one it is listed in the group with no name.
    pub group: Option<StatedGroup>,
    /// The row it is listed under. A row that names none, or one that nobody states, is listed in its group.
    pub parent: Option<RowId>,
    pub title: String,
    /// Short words that are shown next to the title.
    pub badges: Vec<String>,
    pub attachments: Vec<Attachment>,
}

impl StatedRow {
    /// A row with nothing attached, in no group and under no row.
    pub fn new(id: RowId, title: &str) -> Self {
        Self {
            id,
            group: None,
            parent: None,
            title: title.into(),
            badges: Vec::new(),
            attachments: Vec::new(),
        }
    }

    /// The branch the row is about, with the base its source knows: the first one attached.
    pub(crate) fn branch(&self) -> Option<(&ChangeId, Option<&BranchName>)> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Branch { change, base } => Some((change, base.as_ref())),
                _ => None,
            })
    }
}

/// Everything one source has to show, as it was at one moment: what a [`RowSource`](crate::RowSource) hands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowsStated {
    pub as_of: Timestamp,
    pub rows: Vec<StatedRow>,
}

/// The rows of one source as they were last stated, and the moment they were stated for.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatedRows {
    as_of: Option<Timestamp>,
    rows: Vec<StatedRow>,
}

impl StatedRows {
    /// Takes the whole set of the source.
    ///
    /// A set that is older than the one held is left out: it arrived late, and the newer one already said more.
    /// The same set twice is the same state.
    pub(crate) fn stated(&mut self, stated: RowsStated) {
        if self.as_of.is_some_and(|held| stated.as_of < held) {
            return;
        }
        self.as_of = Some(stated.as_of);
        self.rows = stated.rows;
    }

    /// The moment the held set was stated for, once one was.
    pub(crate) fn as_of(&self) -> Option<Timestamp> {
        self.as_of
    }

    /// Every row, in the order its source stated them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &StatedRow> {
        self.rows.iter()
    }
}
