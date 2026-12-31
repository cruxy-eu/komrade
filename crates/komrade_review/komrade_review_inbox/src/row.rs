//! Rows as a source states them, and what can be attached to one.

use std::path::PathBuf;

use komrade_kernel::{Repository, RepositoryCode, SessionId};
use komrade_review::{
    BranchName, BranchesStated, ChangeId, LocalHead, Looked, MergedDetails, PullRequestNumber,
    PullRequestSummary, StackPlace, StatedBranch, Timestamp, Unmerged,
};

use crate::names::{GroupId, RowId};

/// Where a checkout is next to a pull request that merged its branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutAt {
    /// At the commit that was merged: nothing of it is lost with the checkout.
    MergedCommit,
    /// At another one. It can hold commits that nobody merged.
    AnotherCommit,
}

/// Something a row is about. A row needs none, and may have several, of any kind.
///
/// The set is open: a new kind of thing is a new variant, and a row without it stays what it was.
/// An attachment is a thing, and never how I stand with one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attachment {
    /// A session that works on what the row shows, with the name its terminal shows: the name of its tmux session.
    Session { id: SessionId, name: String },
    /// A worktree on the machine of the source.
    Worktree { path: PathBuf },
    /// A branch of a repository: the change that pull requests, diffs, marks and reviews hang off.
    /// Its base is the branch it is compared with, when someone knows one.
    Branch {
        change: ChangeId,
        base: Option<BranchName>,
    },
    /// What a forge says of a pull request, and the code of its repository when a project gives it one.
    /// It is by far the largest of the kinds, so it is kept apart.
    PullRequest {
        summary: Box<PullRequestSummary>,
        code: Option<RepositoryCode>,
    },
    /// The pull request that merged the row's branch, with the code of its repository when a project gives it one: the
    /// one that was merged at the commit of the row's checkout, else the last one. A row with an open pull request has
    /// none.
    MergedPullRequest {
        number: PullRequestNumber,
        code: Option<RepositoryCode>,
        checkout: CheckoutAt,
        details: Option<MergedDetails>,
    },
    /// The pull request of the row's branch that was not merged, with the code of its repository when a project gives
    /// it one: a closed one, or an open one that does not concern me. A row with a pull request of another kind has
    /// none.
    UnmergedPullRequest {
        unmerged: Unmerged,
        code: Option<RepositoryCode>,
    },
    /// The place of the row's branch in its stack. A branch that is in no stack has none.
    Stack(StackPlace),
}

/// How the worktree of a row stands with the project that it is in, when that is worth saying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adoption {
    /// It is in the directory of a project, and is no workspace: I may adopt it.
    NotAdopted,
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
    /// The folders of its group that it is in, the outermost first, also when it is under another row.
    pub folders: Vec<String>,
    /// The row it is listed under. A row that names none, or one that nobody states, is listed in its group.
    pub parent: Option<RowId>,
    /// What it is called in the last of its folders. Under a row from elsewhere, the inbox puts before it what the
    /// lines above it do not say.
    pub title: String,
    /// What it is called where it stands alone, `widgets/0.19/login`, when its title does not say it all.
    pub full_title: Option<String>,
    /// There for a worktree that a project has and that is no workspace of it, and for no other row.
    pub adoption: Option<Adoption>,
    /// There for a workspace: the other repositories of its project that I may add to it now.
    pub can_join: Vec<Repository>,
    /// Short words that are shown next to the title.
    pub badges: Vec<String>,
    pub attachments: Vec<Attachment>,
    /// When a session of the row was started, when there is one.
    pub started_at: Option<Timestamp>,
    /// When something last happened in a session of the row: its terminal printed or took a key.
    pub active_at: Option<Timestamp>,
    /// The commit that the checkout of the row has its branch at, when its source read it.
    /// It is for review, which knows the local head of the change by it: no row shows a head.
    pub head: Option<LocalHead>,
}

impl StatedRow {
    /// A row with nothing attached, in no group and under no row.
    pub fn new(id: RowId, title: &str) -> Self {
        Self {
            id,
            group: None,
            folders: Vec::new(),
            parent: None,
            title: title.into(),
            full_title: None,
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments: Vec::new(),
            started_at: None,
            active_at: None,
            head: None,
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
    /// Whether the source looked everywhere for its checkouts, by which review tells what came from what was
    /// there before, and whoever shows the inbox whether a row that is missing is gone.
    pub looked: Looked,
    /// The groups that are listed also while no row is in them. The group of a row need not be here.
    pub groups: Vec<StatedGroup>,
    pub rows: Vec<StatedRow>,
}

impl RowsStated {
    /// The branches that the rows of the set are about, for review: each with the base its source knows and the
    /// commit its checkout has it at, as of the same moment. Review hears these, and never a row.
    pub fn branches(&self) -> BranchesStated {
        BranchesStated {
            as_of: self.as_of,
            looked: self.looked,
            branches: self
                .rows
                .iter()
                .filter_map(|row| Some((row.branch()?, row.head.clone())))
                .map(|((change, base), head)| StatedBranch {
                    change: change.clone(),
                    base: base.cloned(),
                    head,
                })
                .collect(),
        }
    }
}

/// The rows of one source as they were last stated, and the moment they were stated for.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatedRows {
    as_of: Option<Timestamp>,
    looked: Looked,
    groups: Vec<StatedGroup>,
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
        self.looked = stated.looked;
        self.groups = stated.groups;
        self.rows = stated.rows;
    }

    /// The moment the held set was stated for, once one was.
    pub(crate) fn as_of(&self) -> Option<Timestamp> {
        self.as_of
    }

    /// Whether the source had looked everywhere by the held set. Before one was stated it had not.
    pub(crate) fn looked(&self) -> Looked {
        self.looked
    }

    /// The groups that are there without a row too.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &StatedGroup> {
        self.groups.iter()
    }

    /// Every row, in the order its source stated them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &StatedRow> {
        self.rows.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use chrono::TimeZone;

    use super::*;

    const WIDGETS: &str = "example.com/acme/widgets";

    fn branch(name: &str, base: Option<&str>) -> Attachment {
        Attachment::Branch {
            change: ChangeId {
                repository: Repository::from_str(WIDGETS).unwrap(),
                branch: BranchName::new(name).unwrap(),
            },
            base: base.map(|base| BranchName::new(base).unwrap()),
        }
    }

    #[test]
    fn the_branches_of_a_set_are_the_first_one_of_each_row_with_its_base_and_head_as_of_the_same_moment()
     {
        let as_of = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap();
        let head = LocalHead {
            commit: komrade_review::CommitId::new(&"1".repeat(40)).unwrap(),
            at: as_of,
            source: komrade_review::FetchSource {
                address: "/work/widgets/.git".to_owned(),
                head_ref: "refs/heads/feature/one".to_owned(),
            },
        };
        let on_a_branch = StatedRow {
            attachments: vec![
                Attachment::Worktree {
                    path: PathBuf::from("/work/widgets/one"),
                },
                branch("feature/one", Some("main")),
                branch("feature/other", None),
            ],
            head: Some(head.clone()),
            ..StatedRow::new(RowId::new("worktree:/work/widgets/one"), "one")
        };
        let under_it = StatedRow {
            parent: Some(on_a_branch.id.clone()),
            attachments: vec![branch("feature/two", None)],
            ..StatedRow::new(RowId::new("worktree:/work/widgets/two"), "two")
        };
        let with_nothing = StatedRow::new(RowId::new("note:1"), "a note");
        let stated = RowsStated {
            as_of,
            looked: Looked::Everywhere,
            groups: Vec::new(),
            rows: vec![on_a_branch, with_nothing, under_it],
        };

        let branches = stated.branches();

        let named: Vec<(&str, Option<&str>)> = branches
            .branches
            .iter()
            .map(|branch| {
                (
                    branch.change.branch.as_str(),
                    branch.base.as_ref().map(BranchName::as_str),
                )
            })
            .collect();
        let heads: Vec<Option<&LocalHead>> = branches
            .branches
            .iter()
            .map(|branch| branch.head.as_ref())
            .collect();
        assert_eq!(heads, [Some(&head), None]);
        assert_eq!(
            (branches.as_of, branches.looked),
            (as_of, Looked::Everywhere)
        );
        assert_eq!(
            named,
            [("feature/one", Some("main")), ("feature/two", None)]
        );
    }
}
