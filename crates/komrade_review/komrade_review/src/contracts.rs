//! What review needs from outside, as contracts that the edge fills and runs.
//!
//! Review runs none of these methods: `komrade_review_server` awaits them,
//! and hands what they return to [`Review::handle`](crate::Review::handle) as an [`Input`](crate::Input).
//! A failure reaches review as the error on top, a value; the edge logs the tree below it.

use std::collections::BTreeMap;

use exn::Exn;
use komrade_kernel::{ItemNumber, Repository};

use crate::change::ChangeId;
use crate::commits::{ChangeDiff, CommitRange, FetchedHead, HeadToFetch, PatchUpTo};
use crate::forge_content::ForgeContent;
use crate::item::{ForgeItem, FoundTitles, ItemText, TitleWords};
use crate::marks::CommitsSince;
use crate::merging::{MergeEnded, MergeWhat, Mergeable, MergeableError};
use crate::pull_request::{FeedNews, MergedBranch, PullRequestId};
use crate::vocabulary::{CommitId, Timestamp};
use crate::whole_file::FileAtHead;

/// The feed of one forge: the open pull requests that concern me there, wherever on the forge they are.
///
/// It is a stream: review follows [`next`](Self::next), and never asks it for a value.
/// A feed rests until it is told to work.
/// How it knows, by asking its forge or by being told, is its own matter: it hands over its whole forge either way.
pub trait PullRequestFeed: Send + Sync {
    /// Someone looks: bring the forge up to date at once, and keep it as current as the forge allows.
    fn work(&self) -> impl Future<Output = ()> + Send;

    /// Nobody looks: do nothing until told to work.
    fn rest(&self) -> impl Future<Output = ()> + Send;

    /// These pull requests of the forge are open on a review screen, and no other: the whole set, each time it
    /// changes. A feed keeps each of them as current as its forge allows, for as long as it is in the set.
    /// The same set twice changes nothing.
    fn look_at(&self, pull_requests: Vec<PullRequestId>) -> impl Future<Output = ()> + Send;

    /// Checkouts have these branches of the forge, and review knows of no pull request that was merged at the commit
    /// they are at: the whole set, each time it changes. Each time a feed brings its forge up to date, it also asks
    /// what was merged from the ones with no open pull request, and it asks for one that joins the set while it
    /// works. A feed that rests asks nothing.
    fn look_for_merges(&self, branches: Vec<ChangeId>) -> impl Future<Output = ()> + Send;

    /// What was merged from `branches`, all of this forge, asked at once and for them alone: I do something that needs
    /// to know. A feed that rests asks too. A branch that the forge says nothing of is not in the answer, and what it
    /// answers is not in [`next`](Self::next). How long it is waited for is up to whoever asks.
    fn merged_from(
        &self,
        branches: Vec<ChangeId>,
    ) -> impl Future<Output = Result<Vec<MergedBranch>, Exn<FeedError>>> + Send;

    /// What has `number` in each of `repositories`, all of this forge, asked at once: a pull request, an issue, or
    /// nothing. A feed that rests asks too, and what it answers is not in [`next`](Self::next). A repository that the
    /// forge says nothing of, as one that I may not read, is not in the answer.
    fn items(
        &self,
        number: ItemNumber,
        repositories: Vec<Repository>,
    ) -> impl Future<Output = Result<BTreeMap<Repository, Option<ForgeItem>>, Exn<FeedError>>> + Send;

    /// The open pull requests and issues of `repositories`, all of this forge, whose titles have `words`, asked at once:
    /// as many as fit the list that I choose one from. A feed that rests asks too, and what it answers is not in
    /// [`next`](Self::next). A repository that I may not read has none.
    fn titles(
        &self,
        words: TitleWords,
        repositories: Vec<Repository>,
    ) -> impl Future<Output = Result<FoundTitles, Exn<FeedError>>> + Send;

    /// The text of the pull request or the issue that has `number` in `repository`, asked at once, or `None` when
    /// nothing that I may read has it. A feed that rests asks too, and what it answers is not in [`next`](Self::next).
    fn item_text(
        &self,
        number: ItemNumber,
        repository: Repository,
    ) -> impl Future<Output = Result<Option<ItemText>, Exn<FeedError>>> + Send;

    /// Bring the forge up to date at once: I asked for a refresh, or came back to the window.
    fn ask_now(&self) -> impl Future<Output = ()> + Send;

    /// What the forge says next, or why it could not be asked.
    ///
    /// Each question that the feed asked is in it too, before what the forge answered to it, and also when that answer
    /// is not: what a question cost is told to nobody else.
    fn next(&self) -> impl Future<Output = Result<FeedNews, Exn<FeedError>>> + Send;
}

/// Why a feed could not bring its forge. Each leaves what was known in place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FeedError {
    #[error("not signed in to the forge")]
    NotSignedIn,
    /// The daemon signs in to the forge with `program`, and does not find it.
    #[error(
        "`{program}` was not found on the `PATH` of the daemon: install it, and sign in to the forge with it"
    )]
    ProgramMissing { program: String },
    #[error("the forge asks to wait until {until}")]
    AskedToWait { until: Timestamp },
    #[error("the forge cannot be reached: {reason}")]
    Unreachable { reason: String },
    /// I switched the forge off. No feed says this: review does, which asks it nothing then.
    #[error("asking the forge is switched off")]
    SwitchedOff,
}

/// The forge's part of the content of one pull request: its description, its checks and its timeline. Never a diff.
///
/// The adapter of a forge fills it next to its [`PullRequestFeed`], whose [`next`](PullRequestFeed::next) says what each
/// question cost.
pub trait PullRequestContent: Send + Sync {
    /// What the forge says of `pull_request` in full, asked at once, as somebody looks at it. A feed that rests asks too.
    fn content(
        &self,
        pull_request: PullRequestId,
    ) -> impl Future<Output = Result<ForgeContent, Exn<ContentError>>> + Send;
}

/// Why a forge did not say what a pull request holds. What it said before stays.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContentError {
    /// Or I may not read it there.
    #[error("the forge has no such pull request that can be read")]
    NoPullRequest,
    #[error("{error}")]
    NotAnswered { error: FeedError },
}

/// Merging on one forge: the one thing that review asks a forge to do. The adapter of a forge may leave it out.
pub trait PullRequestMerge: Send + Sync {
    /// Whether `pull_request` can be merged now, how, and what stands in the way. It changes nothing.
    fn mergeable(
        &self,
        pull_request: PullRequestId,
    ) -> impl Future<Output = Result<Mergeable, MergeableError>> + Send;

    /// Merges `pull_request` when it is still `what` I saw, and only then. A forge may let me merge past a rule by the same
    /// request, so an adapter asks [once more](Self::mergeable) right before, and sends it only when
    /// [that is so](MergeWhat::may_be_merged). It is sent once: what came of a merge that got no answer is
    /// [not known](crate::merging::NotMerged::NotKnown), and no adapter sends it again. After one that
    /// [leaves it open](crate::merging::NotMerged::leaves_open_whether_it_is_merged) it asks
    /// [what came of it](MergeWhat::came_to), and says when the forge asks to wait there.
    ///
    /// It ends in a time of the adapter's own. Whoever calls it lets it end, however long nobody waits any more.
    fn merge(
        &self,
        pull_request: PullRequestId,
        what: MergeWhat,
    ) -> impl Future<Output = MergeEnded> + Send;
}

/// Review's own clones: one for each repository, which review alone writes, and in which every diff is read.
///
/// Review reads no working tree and writes into no clone of mine: it [fetches](Self::fetch) the head of a change
/// from where its forge keeps it, once, and [reads](Self::read) its commits and its diff there after that,
/// with no network.
pub trait Clones: Send + Sync {
    /// Has the head in the clone of its repository, and says which commits make its change.
    ///
    /// A head that the clone holds already is not fetched again, and needs no network.
    /// Otherwise the head and its base branch are fetched from the address and the ref that `head` names,
    /// and the head is kept, so it stays readable when its forge moves on.
    ///
    /// A head that the clone holds waits for no other fetch into it. The base of a local head is read again each time, and
    /// when that would have to wait the answer [says so](crate::BaseRead::Waits).
    fn fetch(
        &self,
        head: &HeadToFetch,
    ) -> impl Future<Output = Result<FetchedHead, Exn<FetchError>>> + Send;

    /// The same, with the base branch fetched again also when the clone holds the head already: it can have moved. It waits
    /// for the other fetches into that clone. When it fails, what the clone held stays.
    fn fetch_again(
        &self,
        head: &HeadToFetch,
    ) -> impl Future<Output = Result<CommitRange, Exn<FetchError>>> + Send;

    /// Which commits make the change of a head that the clone of its repository holds, compared with its base branch as
    /// it was fetched with that head, or for a local head as it was last fetched. It reaches no network: with either
    /// missing it is [`FetchError::SwitchedOff`].
    fn held(
        &self,
        head: &HeadToFetch,
    ) -> impl Future<Output = Result<CommitRange, Exn<FetchError>>> + Send;

    /// The commits and the diff of `range`, both ends of which the clone of `repository` holds.
    /// It reaches no network.
    fn read(
        &self,
        repository: &Repository,
        range: &CommitRange,
    ) -> impl Future<Output = Result<ChangeDiff, Exn<ReadError>>> + Send;

    /// The diff of `range` alone, as [`read`](Self::read) has it. Reading stops once it has more than `most_bytes`.
    fn read_patch(
        &self,
        repository: &Repository,
        range: &CommitRange,
        most_bytes: usize,
    ) -> impl Future<Output = Result<PatchUpTo, Exn<ReadError>>> + Send;

    /// How many commits `to` has past `from`, both of which the clone of `repository` holds: none when `to` is
    /// `from` or a commit before it. Or that the two went apart. It reaches no network.
    fn count(
        &self,
        repository: &Repository,
        from: &CommitId,
        to: &CommitId,
    ) -> impl Future<Output = Result<CommitsSince, Exn<ReadError>>> + Send;

    /// What `head` has at `path`, whole, or `None` when it has no file there. Only a head that was
    /// [fetched](Self::fetch) is read, also when its branch moved on since: no other commit of the clone. The path is
    /// looked up in that commit and never on the disk. It reaches no network.
    fn file(
        &self,
        repository: &Repository,
        head: &CommitId,
        path: &str,
    ) -> impl Future<Output = Result<Option<FileAtHead>, Exn<ReadError>>> + Send;

    /// What the base of `range` has at `path`, as [`file`](Self::file) says it of a head. The base is read while the
    /// clone holds the head that is compared with it: `range` is one that [`fetch`](Self::fetch) answered.
    fn file_at_base(
        &self,
        repository: &Repository,
        range: &CommitRange,
        path: &str,
    ) -> impl Future<Output = Result<Option<FileAtHead>, Exn<ReadError>>> + Send;

    /// The heads that the clone of `repository` keeps: each that was [fetched](Self::fetch) and not
    /// [let go](Self::let_go) since. None of a repository that nothing was fetched of.
    fn heads(
        &self,
        repository: &Repository,
    ) -> impl Future<Output = Result<Vec<CommitId>, Exn<ReadError>>> + Send;

    /// Has the clone of `repository` keep `heads` no more: each is fetched again when somebody wants it. One that it does not
    /// keep is no error.
    fn let_go(
        &self,
        repository: &Repository,
        heads: &[CommitId],
    ) -> impl Future<Output = Result<(), Exn<ReadError>>> + Send;
}

/// Why a head is not in review's clone. What the clone held stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The address did not answer: there is no network, the forge is down, or it does not let git read the repository
    /// and did not say that it wants a login.
    #[error("the repository cannot be reached to fetch from")]
    Unreachable,
    /// The forge wants a login over HTTPS, and git has none that it takes.
    #[error("the forge wants a login, and git has none that it takes")]
    NoLogin,
    /// The forge answered, and no longer has the ref of the head or the base branch:
    /// the pull request or its base is gone.
    #[error("the ref to fetch is not there")]
    RefNotFound,
    /// The forge has other commits under the ref by now, and the head that was asked for is not among them:
    /// the branch was pushed again. The next delivery of its forge names the new head.
    #[error("the head is no longer what its ref holds")]
    HeadNotFound,
    /// The clone is to reach the forge with what komrade holds for itself, and komrade was given nothing.
    #[error("komrade has no access of its own to the forge")]
    NotConfigured,
    /// The head and its base branch share no history, so there is no commit to compare the head with.
    #[error("the head and its base branch share no history")]
    NoMergeBase,
    /// The clone could not be made, written or read.
    #[error("review's clone of the repository could not be used")]
    Failed,
    /// The clone does not hold the head or its base branch, and I switched off the forge that has them.
    #[error("the forge to fetch from is switched off")]
    SwitchedOff,
}

/// Why the commits, the diff or a file could not be read in review's clone.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// The clone does not hold a commit that was asked for: an end of the range, or the head of the file. It was never
    /// fetched, or the clone was deleted since, or this read found it spoiled and put it aside. A fetch brings it, so whoever
    /// fetched just before may do so once more.
    #[error("the commits are not in review's clone")]
    NotFetched,
    /// The clone holds them, and could not be read.
    #[error("review's clone of the repository could not be read")]
    Failed,
}
