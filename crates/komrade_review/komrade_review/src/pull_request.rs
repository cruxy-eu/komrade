//! What a forge says about pull requests, in review's words.

use komrade_kernel::Repository;

use crate::change::ChangeId;
use crate::contracts::FeedError;
use crate::vocabulary::{BranchName, CommitId, ForgeHost, PullRequestNumber, Timestamp};

/// A pull request, by its repository and its number there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PullRequestId {
    pub repository: Repository,
    pub number: PullRequestNumber,
}

/// What a forge knows of one open pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSummary {
    /// The repository it is in, which is the one it merges into.
    pub repository: Repository,
    pub number: PullRequestNumber,
    pub title: String,
    /// The login that opened it.
    pub author: String,
    pub draft: bool,
    /// The branch it comes from.
    pub head: BranchName,
    /// The commit the forge has for its head.
    pub head_commit: CommitId,
    /// The branch it merges into.
    pub base: BranchName,
    /// Whether its head branch is in another repository.
    pub from_fork: bool,
    pub checks: Checks,
    /// When it last changed on its forge.
    pub updated_at: Timestamp,
    /// Its page on its forge.
    pub url: String,
    /// Why it concerns me.
    /// `None` when its feed brought it without it concerning me.
    pub concern: Option<Concern>,
    /// Where git finds its commits.
    pub fetch: FetchSource,
    /// Its place in a stack of pull requests, when its forge keeps it in one.
    pub stack: Option<ForgeStack>,
}

impl PullRequestSummary {
    /// What names the pull request.
    pub fn id(&self) -> PullRequestId {
        PullRequestId {
            repository: self.repository.clone(),
            number: self.number,
        }
    }
}

/// The place of a pull request in a stack of pull requests, as its forge keeps one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeStack {
    /// What names the stack on its forge.
    pub id: String,
    /// The place in the stack, where 1 is the nearest to the branch that the stack merges into.
    pub position: u32,
    /// How many pull requests the stack has.
    pub size: u32,
}

/// Why a pull request concerns me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Concern {
    /// I opened it. My agents push under my login, so theirs are mine.
    OpenedByMe,
    /// It asks for my review, by my name, and I did not open it.
    AsksMyReview,
}

/// Where git finds a pull request, as its forge lays it out: review fetches from here, and knows no forge's layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchSource {
    /// The address git reaches the repository at, as `https://example.com/acme/widgets.git`.
    pub address: String,
    /// The ref the forge keeps the head of the pull request under, as `refs/pull/104/head`.
    pub head_ref: String,
}

/// How the checks of a pull request stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub running: u32,
}

/// What a feed brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedNews {
    /// Every open pull request that concerns me on the forge.
    PullRequests(Delivery),
    /// What was merged from the branches that the feed was asked to look for.
    Merges(MergesFound),
}

/// A pull request that its forge says was merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPullRequest {
    pub number: PullRequestNumber,
    /// The commit its head was at when it was merged, and not the commit that merged it: a squash makes another one.
    /// A forge must not move it when the branch is pushed to after the merge: work that no one merged would count as
    /// merged.
    pub head: CommitId,
    /// When it was merged.
    pub at: Timestamp,
    /// What it is called and where it went. None of one that was kept before review kept this: its forge says it when
    /// it is next asked.
    pub details: Option<MergedDetails>,
}

/// What someone who reads of a merged pull request is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedDetails {
    pub title: String,
    /// The branch it was merged into.
    pub base: BranchName,
    pub url: String,
}

/// The pull requests that were merged from the branch of one change, in the repository that the change is in.
///
/// There can be several: a branch that merged into two others, or a name that was used again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedBranch {
    pub change: ChangeId,
    pub pull_requests: Vec<MergedPullRequest>,
    /// The one from the branch that was not merged, when its forge named any.
    pub unmerged: Option<Unmerged>,
}

/// A pull request that was not merged, next to the merged ones of its branch, whoever opened it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unmerged {
    /// One is open.
    Open,
    /// None is open, and this is the newest one that was closed.
    Closed(PullRequestNumber),
}

impl MergedBranch {
    /// The pull request that was merged with its head at exactly `commit`. Work that was committed after it is in none.
    ///
    /// `None` says that no such merge is known, and not that there is none: a feed brings the newest ones of a
    /// branch, and an older one may be missing.
    pub fn at(&self, commit: &CommitId) -> Option<&MergedPullRequest> {
        self.pull_requests
            .iter()
            .find(|pull_request| pull_request.head == *commit)
    }

    /// The merged one that is the pull request of the branch, as the session picker has it: an open one is before any
    /// other, and else it is the newest, by its number. `None` when that one was not merged.
    pub fn current(&self) -> Option<&MergedPullRequest> {
        let newest = self.pull_requests.iter().max_by_key(|it| it.number)?;
        match self.unmerged {
            Some(Unmerged::Open) => None,
            Some(Unmerged::Closed(number)) if number > newest.number => None,
            Some(Unmerged::Closed(_)) | None => Some(newest),
        }
    }
}

/// Whether a change was merged with its head at exactly one commit: what review answers whoever is about to remove
/// that commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergedAt {
    /// It was, as this pull request. Its forge said so now or before, and a merge is never taken back.
    Merged(MergedPullRequest),
    /// The forge answered now, and none of the merged pull requests that it named was merged there.
    NotMerged,
    /// Nothing that the forge said before says so, and it gave no answer now.
    NotAnswered { error: FeedError },
    /// The repository is on a host that review has no forge for.
    NoForge,
}

/// What the forge of `host` says was merged from some branches.
///
/// It names each branch that the forge answered for, also when nothing was merged from it, and says nothing of any
/// other. Review adds it to what it knows of that branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergesFound {
    pub host: ForgeHost,
    pub branches: Vec<MergedBranch>,
}

/// One delivery of a feed: every open pull request that concerns me on one forge, as the forge has them now.
///
/// It replaces whatever review held of that forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// The forge that delivers.
    pub host: ForgeHost,
    pub pull_requests: Vec<PullRequestSummary>,
}
