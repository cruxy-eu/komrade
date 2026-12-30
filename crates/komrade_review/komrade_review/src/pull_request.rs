//! What a forge says about pull requests, in review's words.

use komrade_kernel::Repository;

use crate::asked::ForgeAsked;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    /// Every one of them. All three are 0 when it has none.
    Counted(CheckCounts),
    /// The forge did not say them, or not all of them, which is not that there are none.
    NotSaid,
}

impl Default for Checks {
    /// Those of a pull request that has none.
    fn default() -> Self {
        Self::Counted(CheckCounts::default())
    }
}

impl Checks {
    /// Their counts, when they say how they end: one failed, or there are some and none runs any more.
    pub(crate) fn ended(self) -> Option<CheckCounts> {
        match self {
            Self::Counted(counts) => {
                let all_passed = counts.running == 0 && counts.passed > 0;
                (counts.failed > 0 || all_passed).then_some(counts)
            }
            Self::NotSaid => None,
        }
    }
}

/// How many checks stand how.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CheckCounts {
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
    /// The feed asked its forge something, whether it works or rests.
    Asked(ForgeAsked),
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
/// There can be none, and there can be several: a branch that merged into two others, or a name that was used again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedBranch {
    pub change: ChangeId,
    pub pull_requests: Vec<MergedPullRequest>,
    /// The one from the branch that was not merged, when its forge named any: the newest open one, or the newest
    /// closed one when none is open.
    pub unmerged: Option<Unmerged>,
}

/// A pull request of a branch that was not merged, whoever opened it and whether it concerns me or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmerged {
    pub number: PullRequestNumber,
    pub state: UnmergedState,
    pub title: String,
    /// The branch it is to merge into.
    pub base: BranchName,
    pub url: String,
}

/// How a pull request that was not merged stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnmergedState {
    Open,
    /// Open, and not ready for a review.
    Draft,
    Closed,
}

impl Unmerged {
    /// Whether it can still be merged as it is, a draft included.
    pub fn is_open(&self) -> bool {
        match self.state {
            UnmergedState::Open | UnmergedState::Draft => true,
            UnmergedState::Closed => false,
        }
    }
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
        match &self.unmerged {
            Some(unmerged) if unmerged.is_open() || unmerged.number > newest.number => None,
            _ => Some(newest),
        }
    }
}

/// The pull request of one branch, as its forge has it at the moment someone asks: an open one is before any other, and
/// else it is the newest one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedBranch {
    pub change: ChangeId,
    pub pull_request: CheckedPullRequest,
}

/// What review answers of the pull request of one branch that someone asks its forge about now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckedPullRequest {
    /// It was merged, and none is open.
    Merged { number: PullRequestNumber },
    /// It is open, whoever opened it.
    Open { number: PullRequestNumber },
    /// It was closed and not merged.
    Closed { number: PullRequestNumber },
    /// The forge names no pull request of the branch.
    NoPullRequest,
    /// The forge gave no answer now.
    NotAnswered { error: FeedError },
    /// The repository is on a host that review has no forge for.
    NoForge,
}

impl CheckedPullRequest {
    /// What `branch` says, as its forge answered it.
    pub(crate) fn of(branch: &MergedBranch) -> Self {
        match (branch.current(), &branch.unmerged) {
            (Some(merged), _) => Self::Merged {
                number: merged.number,
            },
            (None, Some(unmerged)) if unmerged.is_open() => Self::Open {
                number: unmerged.number,
            },
            (None, Some(unmerged)) => Self::Closed {
                number: unmerged.number,
            },
            (None, None) => Self::NoPullRequest,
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
