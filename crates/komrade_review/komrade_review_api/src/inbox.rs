//! The inbox as the live state of review: groups of rows, and the sources they were learned from.
//!
//! It is what a screen is built from, and it says nothing of where a row comes from:
//! a row has a name, a title, badges, whatever is attached to it, and the rows under it.

use komrade_control_api::Subject;
use komrade_kernel::{Repository, RepositoryCode, SessionId};
use serde::de::value::{Error as ValueError, StrDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

use crate::review::known_verdict;
use crate::{LastVerdict, Review};

/// The inbox as a subject of review, named by the head that counts as unread:
/// `/api/review/subjects/inbox/stream?unread=pushed`.
///
/// Its state and its changes are the ones of the live state of review, and each row that has something to read
/// says how I stand with it, for that head. It is how a client follows the inbox, and changing which head counts is
/// following the other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountedInbox;

impl Subject for CountedInbox {
    type Feature = Review;
    const KIND: &'static str = "inbox";
    type Name = InboxName;
    type State = Inbox;
    type Change = InboxChange;
}

/// What names the inbox as a subject: the head that counts as unread. As a query: `?unread=local`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct InboxName {
    /// A query that names none counts the pushed head.
    #[serde(default)]
    pub unread: Unread,
}

/// A moment, in UTC. With `serde`, it is RFC 3339: `"2026-11-30T09:00:00Z"`.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// The live state of review: its sources, each with how current it is, and its groups, by their `id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    /// Where the inbox was learned from. An empty inbox says why here.
    pub sources: Vec<Source>,
    pub groups: Vec<Group>,
}

/// One source of the inbox, with how current what it said is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// What names it, which stays the same: `sessions`, `github.com`.
    pub id: String,
    /// What it is called: `Sessions`, `GitHub`.
    pub title: String,
    #[serde(flatten)]
    pub kind: SourceKind,
    pub status: SourceStatus,
}

impl Source {
    /// Whether it is a forge, which knows of no row.
    pub fn is_forge(&self) -> bool {
        match self.kind {
            SourceKind::Forge => true,
            SourceKind::Rows { .. } | SourceKind::Unknown => false,
        }
    }
}

/// What a source knows of.
///
/// With `serde`, its `kind` key names it, among the keys of its source: `{ "kind": "rows", "looked": "everywhere" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SourceKind {
    /// It states rows, as the workspaces and the sessions do.
    Rows { looked: Looked },
    /// It knows the pull requests of a host.
    Forge,
    /// A kind of source that this client does not know.
    #[serde(other)]
    Unknown,
}

/// How far a source of rows is with looking for what it has rows for.
///
/// With `serde`, it is its name in kebab-case: `"not-everywhere"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Looked {
    /// It did not look yet in this run, or looks in a new place: a row that is missing is not gone.
    NotEverywhere,
    /// It looked everywhere it could, and one place cannot be read: a row that is missing may be there.
    WhereItCould,
    Everywhere,
}

/// How current what a source said is.
///
/// With `serde`, its `status` key names it: `{ "status": "current", "at": "2026-11-30T09:00:00Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum SourceStatus {
    /// The source has said nothing in this run.
    Waiting,
    /// What it said last is as of this moment.
    Current { at: Timestamp },
    /// The source cannot be asked since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: ForgeError },
}

/// Why a forge cannot be asked.
///
/// With `serde`, its `error` key names it: `{ "error": "unreachable", "reason": "timed out" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ForgeError {
    NotSignedIn,
    /// The daemon signs in to the forge with `program`, and does not find it on its `PATH`.
    ProgramMissing {
        program: String,
    },
    /// The forge asks to wait until this moment.
    AskedToWait {
        until: Timestamp,
    },
    Unreachable {
        reason: String,
    },
    /// I switched it off, so it is asked nothing. What it said last is as of the moment that it is old since.
    SwitchedOff,
}

/// Rows that are listed together, as the ones of one project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    /// What names it, which stays the same while its title may change. The source of its rows chose it.
    pub id: String,
    pub title: Option<String>,
    pub rows: Vec<Row>,
}

/// One row of the inbox. Its `id` and its `title` are all it needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// What names it, which stays the same. No two rows of the inbox have the same.
    pub id: String,
    /// What it is called below the lines it is listed under, its group and its folders among them.
    pub title: String,
    /// What it is called where it stands alone: `widgets/0.19/login`. Missing when its title says it all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_title: Option<String>,
    /// On a row of a group, an item: the folders of the group that it is listed in, the outermost first.
    /// Missing on an item in none, and on a row under another, which is where that one is.
    ///
    /// A folder is a line that a client draws once, above the items that are in it. It is no row, and there is none
    /// without an item. A client that does not know folders lists the items in the group itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// How I stand with what is behind the row, as `state` and `new` beside its `id`:
    /// there on [the inbox that counts a head](crate::CountedInbox) for a row that has something to read.
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ReadState>,
    /// How many threads on its change an agent answered, which wait for me: I neither replied since nor resolved them.
    /// There beside `state`, and missing when there is none, and from an older daemon.
    #[serde(default, skip_serializing_if = "is_none")]
    pub answered: u32,
    /// My last verdict on its change, there beside `state` and for the same head. Missing when I gave none, and from an older daemon.
    /// What this client does not know reads as missing.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_verdict"
    )]
    pub last_verdict: Option<LastVerdict>,
    /// `"not-adopted"` on a worktree that a project has and that is no workspace of it. Missing on every other row, one
    /// of a worktree in no project among them, and from an older daemon. What this client does not know reads as missing.
    ///
    /// Its directory, which `adopt-worktree` takes, is in its [`Worktree`](Attachment::Worktree) attachment.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_adoption"
    )]
    pub adoption: Option<Adoption>,
    /// On a workspace: the other repositories of its project that `add-repository` can add to it now. Missing when there
    /// is none, on every other row, and from an older daemon.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub can_join: Vec<Repository>,
    /// Short words that are shown next to the title.
    pub badges: Vec<String>,
    /// What the row is about. There may be nothing.
    pub attachments: Vec<Attachment>,
    /// The rows under it.
    pub children: Vec<Row>,
    /// On a row of a group, an item: the moment of the last activity of the item and everything under it.
    /// Missing on a row under another, and on an item of which nothing is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<Timestamp>,
}

fn is_none(answered: &u32) -> bool {
    *answered == 0
}

/// How the worktree of a row stands with the project that it is in. With `serde`: `"not-adopted"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Adoption {
    /// It is in the directory of a project, and is no workspace: I may adopt it.
    NotAdopted,
}

/// The adoption that a later daemon may say in a word of its own, which reads as none: the row stays.
fn known_adoption<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Adoption>, D::Error> {
    let word = Option::<String>::deserialize(deserializer)?;
    Ok(word.and_then(|word| Adoption::deserialize(StrDeserializer::<ValueError>::new(&word)).ok()))
}

/// How I stand with what is behind a row, or with a change: read, or unread with how much is new when that is known.
///
/// With `serde` it is two keys of the row or the change it is on: `"state": "unread", "new": 2`,
/// `"state": "read"`, or `"state": "unread"` alone when how much is new is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ReadState {
    /// Nothing is new since I read it.
    Read,
    /// Something is new since I read it, or I never read it.
    Unread {
        /// How many things are new: for a change, its commits past my read mark. There only when it is known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new: Option<u32>,
    },
}

/// Which head of a change counts as unread, as the query of the inbox and of a change names it:
/// `unread=pushed` or `unread=local`. A query that names none counts the pushed head.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Unread {
    /// The head commit of its pull request, as its forge has it.
    #[default]
    Pushed,
    /// The commit that a checkout on the daemon's machine has its branch at.
    Local,
}

/// Where the worktree of a row is next to the pull request that merged its branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckoutAt {
    /// At the commit that was merged: nothing of it is lost with the worktree.
    MergedCommit,
    /// At another one. It can hold commits that nobody merged.
    AnotherCommit,
}

/// What a merged pull request is called, and where it went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergedDetails {
    pub title: String,
    /// The branch it was merged into.
    pub base: String,
    pub url: String,
}

/// How a pull request that was not merged stands. With `serde`: `"open"`, `"draft"` or `"closed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnmergedState {
    Open,
    /// Open, and not ready for a review.
    Draft,
    Closed,
}

/// Something a row is about. A row needs none, and may have several, of any kind.
///
/// With `serde`, its `kind` key names it: `{ "kind": "worktree", "path": "/work/widgets/one" }`.
/// The set is open: a kind that a client does not know reads as [`Unknown`](Self::Unknown), and the row stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Attachment {
    /// A session that works on what the row shows, with the name its terminal shows, `komrade-hq` or `gmq/main`:
    /// the name of its tmux session. `null`, or no key, when its source names none.
    Session {
        id: SessionId,
        #[serde(default)]
        name: Option<String>,
    },
    /// A worktree, by its path on the daemon's machine.
    Worktree { path: String },
    /// A branch of a repository: the change that pull requests, diffs, marks and reviews hang off.
    Branch {
        repository: Repository,
        branch: String,
        /// The branch it is compared with: the base of its pull request when it has one,
        /// and what its source knows otherwise. `null` when nobody knows one.
        base: Option<String>,
    },
    /// What a forge says of a pull request.
    PullRequest(PullRequest),
    /// The pull request that merged the row's branch, on a row with a worktree and no open pull request alone.
    MergedPullRequest {
        number: u64,
        /// The code of its repository, when a project gives it one. No key when there is none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<RepositoryCode>,
        checkout: CheckoutAt,
        /// No key while its forge has not said it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<MergedDetails>,
    },
    /// The pull request of the row's branch that was not merged: a closed one, or an open one that does not concern me.
    /// Only on a row with a worktree, and with neither of the two above.
    UnmergedPullRequest {
        number: u64,
        /// The code of its repository, when a project gives it one. No key when there is none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<RepositoryCode>,
        state: UnmergedState,
        title: String,
        /// The branch it is to merge into.
        base: String,
        url: String,
    },
    /// The place of the row's branch in its stack: `1` of `4` is the branch nearest to the trunk.
    /// A branch that is in no stack has none.
    Stack {
        position: u32,
        /// How many branches the stack has.
        size: u32,
        /// What names the stack on its forge, when the forge keeps it as one. `null` when review counted the
        /// stack from the bases of its branches.
        id: Option<String>,
    },
    /// A kind of attachment that this client does not know.
    #[serde(other)]
    Unknown,
}

/// What a forge knows of a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    /// The code of its repository, when a project gives it one: `kp`, which makes it `kp#13`.
    /// Said on a row of the inbox alone. No key when there is none, or from an older daemon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<RepositoryCode>,
    pub title: String,
    /// The login that opened it.
    pub author: String,
    pub draft: bool,
    /// The commit the forge has for its head.
    pub head_commit: String,
    /// `null` when its forge did not say them, which is not that there are none.
    pub checks: Option<Checks>,
    /// When it last changed on its forge.
    pub updated_at: Timestamp,
    /// Its page on its forge.
    pub url: String,
    /// Why it concerns me, when its forge says so.
    pub concern: Option<Concern>,
}

/// Why a pull request concerns me. With `serde`: `"opened-by-me"` or `"asks-my-review"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Concern {
    OpenedByMe,
    /// It asks for my review, by my name, and I did not open it.
    AsksMyReview,
}

/// How the checks of a pull request stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub running: u32,
}

/// What one part of the inbox is now: a message of the live stream of review.
///
/// With `serde`, its `change` key names it: `{ "change": "group-removed", "group": "project:widgets" }`.
/// A change says the whole of its part, so one that repeats what a client holds changes nothing when it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum InboxChange {
    /// What the sources of the inbox are now, every one of them.
    SourcesChanged { sources: Vec<Source> },
    /// What one group of the inbox is now, whole.
    GroupChanged(Group),
    /// A group has no row any more.
    GroupRemoved { group: String },
}

impl Inbox {
    /// The changes that turn this inbox into `next`: the sources first, when they are not the same,
    /// and then one for each group that is not the same, by the `id` of the group.
    pub fn changes_to(&self, next: &Inbox) -> Vec<InboxChange> {
        let sources = (self.sources != next.sources).then(|| InboxChange::SourcesChanged {
            sources: next.sources.clone(),
        });
        let removed = self
            .groups
            .iter()
            .filter(|group| next.group(&group.id).is_none())
            .map(|group| {
                let removed = InboxChange::GroupRemoved {
                    group: group.id.clone(),
                };
                (&group.id, removed)
            });
        let changed = next
            .groups
            .iter()
            .filter(|group| self.group(&group.id) != Some(*group))
            .map(|group| (&group.id, InboxChange::GroupChanged(group.clone())));
        let mut of_groups: Vec<(&String, InboxChange)> = removed.chain(changed).collect();
        of_groups.sort_by_key(|(group, _)| *group);
        sources
            .into_iter()
            .chain(of_groups.into_iter().map(|(_, change)| change))
            .collect()
    }

    /// Takes in what one part is now, and keeps the groups by their `id`.
    pub fn apply(&mut self, change: InboxChange) {
        match change {
            InboxChange::SourcesChanged { sources } => self.sources = sources,
            InboxChange::GroupChanged(group) => {
                match self.groups.binary_search_by(|held| held.id.cmp(&group.id)) {
                    Ok(at) => self.groups[at] = group,
                    Err(at) => self.groups.insert(at, group),
                }
            }
            InboxChange::GroupRemoved { group } => {
                self.groups.retain(|held| held.id != group);
            }
        }
    }

    /// The group that `id` names, when there is one.
    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|group| group.id == id)
    }
}
