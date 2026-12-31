//! Review as one state machine: everything that happens goes in through [`Review::handle`], and what follows comes out.

mod comparing;
mod fetching_ahead;
mod held_heads;
mod marking;
mod reading;
mod shown;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use komrade_kernel::{ItemNumber, Repository};
use komrade_review_diff::NewSince;

use crate::asked::ForgeAsked;
use crate::change::ChangeId;
use crate::changes::{Known, KnownChanges};
use crate::checkout::{BranchesStated, Looked, StatedBranches};
use crate::commits::{BaseRead, ChangeDiff, CommitRange, HeadToFetch, PatchUpTo};
use crate::content::{
    ChangeContent, ChangeHeads, ChangeSummary, ChangeThreads, ChangeUpdate, HeadAt, VerdictNow,
};
use crate::contracts::{ContentError, FeedError, FetchError, ReadError};
use crate::drafts::{
    About, DiffNotSaved, DraftAnswer, DraftError, DraftRequest, Drafts, FileOf, FilesRead,
    KeptReviewLog, KnownChange, ListedReviewLogs, ReviewLogNotLoaded, ReviewLogNotSaved,
    WithoutFiles,
};
use crate::event::{ChangeHead, KnownSince, PullRequestNews, ReviewEvent};
use crate::files::{ChangeFiles, FilesAtHead};
use crate::forge::KnownPullRequests;
use crate::forge_content::{ForgeContent, KeptContent, KnownContent, LastSaid, TextLimits};
use crate::gone::{Found, Gone, Keeping};
use crate::item::{
    AskForge, Extent, ForgeItem, FoundTitles, ItemText, ItemTextError, LookUp, LookedUp,
    TitleSearch, TitleWords, TitlesKnown,
};
use crate::kept_diff::KeptDiff;
use crate::marks::{ChangeMarks, CommitsSince, FileMarks, ReadState, SinceMark, SinceVerdict};
use crate::merging::{
    self, CanMergeError, Ended, MergeEnded, MergeError, MergeStands, MergeWhat, Mergeable,
    MergeableError, Merges, Merging, NotMerged, StopsMerge,
};
use crate::pull_request::{
    CheckedBranch, CheckedPullRequest, Checks, Delivery, MergedAt, MergedBranch, MergedPullRequest,
    MergesFound, PullRequestId, PullRequestSummary, Unmerged,
};
use crate::request::{Answer, RefreshError, Request, Ticket};
use crate::review_log::{Caller, Places, ReviewLog, ReviewLogError};
use crate::source::{Source, SourceKind, SourceStatus};
use crate::stores::LoadedChangeMarks;
use crate::vocabulary::{
    BranchName, CommitId, DiffState, ForgeHost, PullRequestNumber, SourceId, Timestamp,
};

use self::comparing::Comparison;
use self::fetching_ahead::{Became, FetchingAhead};
use self::marking::{AboutMark, KeptMarks, owes_seen_mark};
use self::reading::Contents;
use self::shown::{FilesAnswer, HeldFiles, written_on};

/// What review is set up with: its forges, each with what it is called, and how much it keeps.
#[derive(Debug, Clone)]
pub struct ReviewConfig {
    forges: BTreeMap<ForgeHost, String>,
    kept_changes: usize,
    kept_contents: usize,
    texts: TextLimits,
    keep_marks: chrono::TimeDelta,
    longest_message: usize,
    fetch_ahead: usize,
    largest_diff: usize,
    largest_shown: usize,
}

impl ReviewConfig {
    /// Of how many changes review keeps the commits and the files after their last follower left,
    /// until someone sets it.
    pub const KEPT_CHANGES: usize = 16;

    /// Of how many unread changes review has the pushed head fetched before anyone opens them, until someone sets it.
    pub const FETCH_AHEAD: usize = 10;
    /// Of how many pull requests review keeps what their forge says in full, the ones that were read last, until someone sets
    /// it. Those that somebody looks at are kept besides.
    pub const KEPT_CONTENTS: usize = 50;

    /// For how many days review keeps the marks of a change that is gone, until someone sets it.
    pub const KEEP_MARKS_DAYS: i64 = 30;

    /// For how many days review keeps what was merged from a branch that no checkout has any more: as long as
    /// a checkout of it may come back while its forge cannot be asked.
    pub const KEEP_MERGES_DAYS: i64 = 30;

    /// The most branches that a forge is asked about in one question when someone waits for all of them. Each question
    /// has a time of its own.
    pub const CHECKED_AT_ONCE: usize = 50;

    /// The most bytes of a diff that review keeps for a finished review, until someone sets it.
    pub const LARGEST_DIFF: usize = 16 * 1024 * 1024;

    /// The most bytes of a diff that review says to who follows its change, until someone sets it. It travels as one message:
    /// a client takes four times that, for what the form of a message adds.
    pub const LARGEST_SHOWN: usize = 16 * 1024 * 1024;

    /// Review with a forge for each of these hosts, each under its title.
    pub fn new(forges: impl IntoIterator<Item = (ForgeHost, String)>) -> Self {
        Self {
            forges: forges.into_iter().collect(),
            kept_changes: Self::KEPT_CHANGES,
            kept_contents: Self::KEPT_CONTENTS,
            texts: TextLimits::default(),
            keep_marks: chrono::TimeDelta::days(Self::KEEP_MARKS_DAYS),
            longest_message: usize::MAX,
            fetch_ahead: Self::FETCH_AHEAD,
            largest_diff: Self::LARGEST_DIFF,
            largest_shown: Self::LARGEST_SHOWN,
        }
    }

    /// The same, keeping the commits and the files of `changes` changes that nobody follows any more:
    /// the ones that were looked at last. A change that is looked at again is then there at once.
    #[must_use]
    pub fn keeping(mut self, changes: usize) -> Self {
        self.kept_changes = changes;
        self
    }

    /// The same, keeping what a forge says in full of the last `pull_requests` pull requests.
    #[must_use]
    pub fn keeping_contents(mut self, pull_requests: usize) -> Self {
        self.kept_contents = pull_requests;
        self
    }

    /// The same, with no text of a forge that is longer than `limits` say.
    #[must_use]
    pub fn with_texts_up_to(mut self, limits: TextLimits) -> Self {
        self.texts = limits;
        self
    }

    /// The same, with `bytes` as the most that one message to an agent has.
    #[must_use]
    pub fn with_messages_up_to(mut self, bytes: usize) -> Self {
        self.longest_message = bytes;
        self
    }

    /// The same, fetching the pushed heads of the `changes` unread changes that changed last before anyone opens them.
    /// With 0 none is, and a local head still is: it costs no network.
    #[must_use]
    pub fn fetching_ahead(mut self, changes: usize) -> Self {
        self.fetch_ahead = changes;
        self
    }

    /// The same, keeping no diff of more than `bytes` for a finished review. The review is finished all the same.
    #[must_use]
    pub fn with_diffs_up_to(mut self, bytes: usize) -> Self {
        self.largest_diff = bytes;
        self
    }

    /// The same, saying of a diff of more than `bytes` that it is [too large](ChangeFiles::TooLarge) to show.
    #[must_use]
    pub fn showing_diffs_up_to(mut self, bytes: usize) -> Self {
        self.largest_shown = bytes;
        self
    }

    /// The same, keeping the marks and the review log of a change for `period` after it went: after that, they go too.
    #[must_use]
    pub fn keeping_marks_for(mut self, period: chrono::TimeDelta) -> Self {
        self.keep_marks = period;
        self
    }
}

/// Review with no forge, which keeps as much as [`ReviewConfig::KEPT_CHANGES`] says.
impl Default for ReviewConfig {
    fn default() -> Self {
        Self::new([])
    }
}

/// Something that happened, which review takes.
///
/// Each input that brings state brings the whole of what its source knows, so taking one twice changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A source of checkouts stated the branches that its checkouts have: every one, as they were at one moment.
    /// A set that is older than the one review holds of that source is left out.
    BranchesStated {
        source: SourceId,
        stated: BranchesStated,
    },
    /// What a store kept of the forges in a run before: every root, once, when review starts.
    /// A root is taken for a forge that has said nothing in this run. A root of a forge that has, and one of a host
    /// that has no forge here, are left out.
    KnownPullRequestsLoaded { known: Vec<KnownPullRequests> },
    /// What a store kept of the marks of the changes: every root, once, when review starts.
    /// A root is taken for a change whose marks were not set in this run.
    ChangeMarksLoaded(LoadedChangeMarks),
    /// What is kept of any mark could not be read. No mark is kept in this run, since it would take the place of one
    /// that is still there.
    ChangeMarksNotLoaded,
    /// A feed brought every open pull request that concerns me on its forge.
    Delivered(Delivery),
    /// A feed brought what was merged from branches that review looks for merges of.
    MergesFound(MergesFound),
    /// A feed asked its forge something. Review holds nothing of it, and hands it on.
    ForgeAsked(ForgeAsked),
    /// The feed of the forge of `host` could not ask it.
    FeedFailed { host: ForgeHost, error: FeedError },
    /// For how many the feeds work now: those who follow the live stream of review, and the edge itself while it keeps
    /// review current with nobody looking.
    FollowersChanged { followers: u32 },
    /// Someone began to look while the feeds worked already, or they are to be brought up to date with nobody looking.
    BringUpToDate,
    /// I switched the forge of `host` on or off. It is on until this says otherwise.
    ForgeSwitched {
        host: ForgeHost,
        switch: ForgeSwitch,
    },
    /// How many follow the stream of one change now, with `unread` as the head that counts: the clients that look
    /// at it.
    ChangeFollowersChanged {
        change: ChangeId,
        unread: ChangeHead,
        followers: u32,
    },
    /// Review's clones have a head that review asked for, and read it: the commits of `range` and what they change,
    /// and what they counted from each commit they were handed, where they could.
    Fetched {
        change: ChangeId,
        which: ChangeHead,
        /// The branch that the head was compared with, as review asked for it.
        against: BranchName,
        range: CommitRange,
        /// Whether that branch was read for this. When it waits, review asks for the head once more.
        base: BaseRead,
        diff: ChangeDiff,
        counted: Vec<SinceMark>,
    },
    /// Review's clones do not have the head `head` that review asked for, and why.
    FetchFailed {
        change: ChangeId,
        which: ChangeHead,
        against: BranchName,
        head: CommitId,
        error: FetchError,
    },
    /// Review's clones have the head `head` that review asked for [ahead](Output::FetchAhead), and what they counted from
    /// each commit they were handed, where they could.
    FetchedAhead {
        change: ChangeId,
        head: CommitId,
        counted: Vec<SinceMark>,
    },
    /// Review's clones do not have the head `head` that review asked for [ahead](Output::FetchAhead). Why is of no use to
    /// review: nobody waits for it.
    FetchAheadFailed { change: ChangeId, head: CommitId },
    /// The [wait](Output::WaitToFetchAhead) for `head` is over, so it can be asked for ahead again.
    WaitedToFetchAhead { change: ChangeId, head: CommitId },
    /// Review's clone of `repository` was asked whether it [holds](Output::LookForCommits) both ends of `range`: how many
    /// commits the head has past the base, or why it cannot say.
    CommitsLookedFor {
        repository: Repository,
        range: CommitRange,
        held: Result<CommitsSince, ReadError>,
    },
    /// The heads that review's clone of `repository` keeps, as it was [asked](Output::ListHeads).
    HeadsListed {
        repository: Repository,
        heads: Vec<CommitId>,
    },
    /// What is new in the files of `change` at `now` since it was as `seen` has it, as it was
    /// [asked](Output::Compare): `None` when review's clone lost what I saw.
    Compared {
        change: ChangeId,
        seen: CommitRange,
        now: CommitRange,
        since: Option<NewSince>,
    },
    /// Someone is about to remove `commit`, the head of `change` that is checked out, and asks whether it was merged,
    /// under a number that the [answer](Output::AnswerMergedAt) names.
    MergedAtAsked {
        id: Ticket,
        change: ChangeId,
        commit: CommitId,
    },
    /// The forge answered the [question](Output::AskMergedFrom) about `branches` that was asked for the request `id`, or
    /// gave no answer in time. An answer that arrives after that is taken too: review keeps what it says.
    MergedFromAnswered {
        id: Ticket,
        host: ForgeHost,
        branches: Vec<ChangeId>,
        answer: Result<Vec<MergedBranch>, FeedError>,
    },
    /// Someone asks what has `number` in each of `repositories`, under a number that the
    /// [answer](Output::AnswerLookUp) names.
    LookUpAsked {
        id: Ticket,
        number: ItemNumber,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
    },
    /// The forge of `host` answered the [question](Output::AskItems) that was asked for the request `id`, or gave no
    /// answer in time.
    ItemsAnswered {
        id: Ticket,
        host: ForgeHost,
        repositories: Vec<Repository>,
        answer: Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError>,
    },
    /// Someone asks which open pull requests and issues of `repositories` have every one of `words` in their titles,
    /// under a number that the [answer](Output::AnswerTitles) names.
    TitlesAsked {
        id: Ticket,
        words: TitleWords,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
    },
    /// The forge of `host` answered the [question](Output::AskTitles) that was asked for the request `id`, or gave no
    /// answer in time.
    TitlesAnswered {
        id: Ticket,
        host: ForgeHost,
        answer: Result<FoundTitles, FeedError>,
    },
    /// The forge answered the [question](Output::AskItemText) that was asked for the request `id`, or gave no answer in
    /// time.
    ItemTextAnswered {
        id: Ticket,
        repository: Repository,
        number: ItemNumber,
        answer: Result<Option<ItemText>, FeedError>,
    },
    /// The forge answered whether a pull request can be merged, as it was [asked](Output::AskMergeable) for the request
    /// `id`, or gave no answer in time.
    MergeableAnswered {
        id: Ticket,
        answer: Result<Mergeable, MergeableError>,
    },
    /// The [merge](Output::Merge) for the request `id` takes longer than whoever asked can wait, for this reason. It goes
    /// on.
    MergeIsLate { id: Ticket, reason: String },
    /// What came of the [merge](Output::Merge) for the request `id`, once it ended.
    MergeAnswered { id: Ticket, answer: MergeEnded },
    /// The forge answered what `pull_request` says in full, as it was [asked](Output::ReadContent), or gave no answer.
    ContentRead {
        pull_request: PullRequestId,
        answer: Result<ForgeContent, ContentError>,
    },
    /// Of which pull requests a store keeps what a forge said, once at the start.
    KnownContentListed { kept: Vec<KeptContent> },
    /// What a store keeps of `pull_request`, as it was [asked](Output::LoadKnownContent). None when it could not be read.
    KnownContentLoaded {
        pull_request: PullRequestId,
        content: Option<Box<KnownContent>>,
    },
    /// Someone does something with my draft on `change`, under a number that the [answer](Output::AnswerDraft) names.
    DraftAsked {
        id: Ticket,
        change: ChangeId,
        request: DraftRequest,
    },
    /// The store answered what it keeps of `change`, as it was [asked](Output::LoadReviewLog): none when I wrote nothing.
    ReviewLogLoaded {
        change: ChangeId,
        log: Result<Option<Box<ReviewLog>>, ReviewLogNotLoaded>,
    },
    /// Which review logs the store keeps, once, when review starts.
    ReviewLogsListed(ListedReviewLogs),
    /// It could not be read which review logs are kept.
    ReviewLogsNotListed,
    /// The store kept what it was [handed](Output::SaveReviewLog) of `change`, or could not.
    ReviewLogSaved {
        change: ChangeId,
        saved: Result<(), ReviewLogNotSaved>,
    },
    /// The clones read what `change` holds at `range`, as they were [asked](Output::ReadDiff).
    DiffRead {
        change: ChangeId,
        range: CommitRange,
        diff: Result<PatchUpTo, ReadError>,
    },
    /// The store kept the diff `state` that it was [handed](Output::SaveDiff) for `change`, or could not.
    DiffSaved {
        change: ChangeId,
        state: DiffState,
        saved: Result<(), DiffNotSaved>,
    },
    /// The diffs that are kept, as the store was [asked](Output::ListDiffs).
    DiffsListed { diffs: Vec<DiffState> },
    /// The clones read the files that they were [asked](Output::ReadFiles) for: every one, or why it was not read.
    FilesRead {
        change: ChangeId,
        range: CommitRange,
        files: FilesRead,
    },
    /// A client asks something, under a number that its answer names.
    Requested { id: Ticket, request: Request },
}

/// Whether review asks a forge anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeSwitch {
    On,
    /// Nothing is asked of it and nothing is fetched from it, whoever looks or asks. What it last said stays.
    Off,
}

/// Where the commits of a head may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchFrom {
    /// The clone, and otherwise where the head is.
    Anywhere,
    /// Where the head is, also when the clone holds it: the branch that it is compared with can have moved there.
    WhereItIs,
    /// The clone alone: its forge is switched off.
    TheCloneAlone,
}

/// What the edge does, in order, after an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Ask the feed of the forge of `host` to bring itself up to date at once.
    AskNow { host: ForgeHost },
    /// The feed of the forge of `host` works: someone follows review, and that forge is on.
    FeedWorks { host: ForgeHost },
    /// The feed of the forge of `host` rests: nobody follows review, or that forge is off.
    FeedRests { host: ForgeHost },
    /// Hand the feed of the forge of `host` the pull requests of that forge that someone looks at:
    /// the whole set, which replaces the one it was handed before.
    LookAt {
        host: ForgeHost,
        pull_requests: Vec<PullRequestId>,
    },
    /// Hand the feed of the forge of `host` the branches that checkouts have at a commit that no pull request was
    /// merged at, as far as review knows: the whole set, which replaces the one it was handed before.
    LookForMerges {
        host: ForgeHost,
        branches: Vec<ChangeId>,
    },
    /// Ask the feed of the forge of `host` at once what was merged from `branches`, all of that forge, also while it
    /// rests, for the one who asked under the number `id`, and hand the answer back as [`Input::MergedFromAnswered`].
    /// Someone waits, so the edge gives the forge a short time.
    AskMergedFrom {
        id: Ticket,
        host: ForgeHost,
        branches: Vec<ChangeId>,
    },
    /// Answer the one who asked whether a commit was merged, under that number.
    AnswerMergedAt { id: Ticket, answer: MergedAt },
    /// Ask the feed of the forge of `host` at once what has `number` in `repositories`, all of that forge, also while it
    /// rests, for the one who asked under the number `id`, and hand the answer back as [`Input::ItemsAnswered`].
    /// Someone waits, so the edge gives the forge a short time.
    AskItems {
        id: Ticket,
        host: ForgeHost,
        number: ItemNumber,
        repositories: Vec<Repository>,
    },
    /// Ask the feed of the forge of `host` at once which open pull requests and issues of `repositories`, all of that
    /// forge, have `words` in their titles, also while it rests, for the one who asked under the number `id`, and hand
    /// the answer back as [`Input::TitlesAnswered`]. Someone waits, so the edge gives the forge a short time.
    AskTitles {
        id: Ticket,
        host: ForgeHost,
        words: TitleWords,
        repositories: Vec<Repository>,
    },
    /// Answer the one who asked which titles have some words, under their number.
    AnswerTitles { id: Ticket, answer: TitlesKnown },
    /// Ask the feed of the forge of `host` at once for the text of what has `number` in `repository`, also while it rests,
    /// for the request `id`, and hand the answer back as [`Input::ItemTextAnswered`]. Someone waits, so the edge gives
    /// the forge a short time.
    AskItemText {
        id: Ticket,
        host: ForgeHost,
        repository: Repository,
        number: ItemNumber,
    },
    /// Ask the forge of `host` at once whether `pull_request` can be merged, for the request `id`, and hand the answer back
    /// as [`Input::MergeableAnswered`]. Someone waits, so the edge gives the forge a short time.
    AskMergeable {
        id: Ticket,
        host: ForgeHost,
        pull_request: PullRequestId,
    },
    /// Have the forge of `host` merge `pull_request` as I saw it, once, for the request `id`, and hand back what came of it
    /// as [`Input::MergeAnswered`]. A merge is never dropped halfway: one that takes too long [is late](Input::MergeIsLate).
    Merge {
        id: Ticket,
        host: ForgeHost,
        pull_request: PullRequestId,
        what: MergeWhat,
    },
    /// Ask the forge of `host` at once what `pull_request`, which somebody looks at, says in full, and hand the answer back
    /// as [`Input::ContentRead`]: one for each question, also when there is none.
    ReadContent {
        host: ForgeHost,
        pull_request: PullRequestId,
    },
    /// Load what a store keeps of `pull_request`, and hand it back as [`Input::KnownContentLoaded`].
    LoadKnownContent { pull_request: PullRequestId },
    /// Keep this in place of what was kept of its pull request.
    SaveKnownContent(Arc<KnownContent>),
    /// Note that the forge said at `now` what is kept of its pull request already, without writing all of that again.
    NoteSaidAgain { kept: KeptContent, now: Timestamp },
    /// Remove what is kept of this pull request.
    RemoveKnownContent(PullRequestId),
    /// Answer the one who asked what has a number, under theirs: for each repository that they asked about.
    AnswerLookUp {
        id: Ticket,
        answer: BTreeMap<Repository, LookedUp>,
    },
    /// Ask review's clones for the commits and the diff of one head of `change`, fetching it when it is not there,
    /// and for how many commits it has past `count_from`, the read mark, when there is one to count from,
    /// and hand the answer back as [`Input::Fetched`] or [`Input::FetchFailed`].
    Fetch {
        change: ChangeId,
        head: HeadToFetch,
        from: FetchFrom,
        count_from: BTreeSet<CommitId>,
    },
    /// Have review's clones fetch a head of `change` that nobody looks at yet, when it is not there, and count how many
    /// commits it has past each of `count_from`, as for one that [somebody looks at](Output::Fetch), and hand the answer back as
    /// [`Input::FetchedAhead`] or [`Input::FetchAheadFailed`]. What it changes is read once someone looks.
    FetchAhead {
        change: ChangeId,
        head: HeadToFetch,
        count_from: BTreeSet<CommitId>,
    },
    /// Hand [`Input::WaitedToFetchAhead`] back after a while, since `head` could not be fetched ahead: longer each time for
    /// the same head. A change that is opened meanwhile has its head fetched at once.
    WaitToFetchAhead { change: ChangeId, head: CommitId },
    /// Ask review's clone of `repository` whether it holds both ends of `range`, with no network, and hand what it counts from
    /// the one to the other back
    /// as [`Input::CommitsLookedFor`].
    LookForCommits {
        repository: Repository,
        range: CommitRange,
    },
    /// Say as [`Input::HeadsListed`] which heads review's clone of `repository` keeps.
    ListHeads { repository: Repository },
    /// Have review's clone of `repository` let go of `heads`, which no mark names and no change is at.
    LetGoOfHeads {
        repository: Repository,
        heads: Vec<CommitId>,
    },
    /// Read in review's clone what `change` was as `seen` has it, with no network, work out
    /// [what is new](FilesAtHead::new_since) in `files` since then, and hand it back as [`Input::Compared`].
    Compare {
        change: ChangeId,
        seen: CommitRange,
        files: Arc<FilesAtHead>,
    },
    /// Keep this root in place of the one that is kept of its forge: what the forge last said, whole,
    /// and how the last question to it ended. The next run starts from it.
    SaveKnownPullRequests(KnownPullRequests),
    /// Keep these marks in place of the ones that are kept of their change.
    SaveChangeMarks(ChangeMarks),
    /// The change has no marks any more: remove the ones that are kept of it.
    RemoveChangeMarks(ChangeId),
    /// What was asked would have made a log that nobody can read again, so it was not done. That is a fault of review's own:
    /// say why.
    ReviewLogNotOne {
        change: ChangeId,
        error: ReviewLogError,
    },
    /// Say which review logs are kept, as [`Input::ReviewLogsListed`] or [`Input::ReviewLogsNotListed`].
    ListReviewLogs,
    /// Load what is kept of what I wrote about `change`, and hand it back as [`Input::ReviewLogLoaded`].
    LoadReviewLog { change: ChangeId },
    /// Keep this review log in place of the one that is kept of its change, and say how that went as
    /// [`Input::ReviewLogSaved`]: until then nobody is told that it is there.
    SaveReviewLog(Box<ReviewLog>),
    /// Read what `change` holds at `range` in review's clone, for a review that is made on it, up to `most_bytes`, and hand
    /// it back as [`Input::DiffRead`].
    ReadDiff {
        change: ChangeId,
        range: CommitRange,
        most_bytes: usize,
    },
    /// Keep this diff for a review of `change`, and say how that went as [`Input::DiffSaved`]: the review is not finished
    /// before.
    SaveDiff {
        change: ChangeId,
        diff: Box<KeptDiff>,
    },
    /// Say which diffs are kept, as [`Input::DiffsListed`]. When they cannot be listed, nothing is removed.
    ListDiffs,
    /// Remove this diff: no review names it.
    RemoveDiff(DiffState),
    /// Keep with the review log of a change since when that is gone, or that it is back.
    NoteReviewLogGone(KeptReviewLog),
    /// The change is gone for good: remove what is kept of what I wrote about it, but for [its last
    /// numbers](ReviewLog::emptied).
    EmptyReviewLog(ChangeId),
    /// Ask review's clones for the text of `files` at the commits of `range`, which they hold, and hand them back as
    /// [`Input::FilesRead`].
    ReadFiles {
        change: ChangeId,
        range: CommitRange,
        files: BTreeSet<FileOf>,
    },
    /// Answer the one who did something with a draft, under their number.
    AnswerDraft {
        id: Ticket,
        answer: Result<DraftAnswer, DraftError>,
    },
    /// Send what became of one change to the ones that follow it with `unread` as the head that counts.
    PublishChange {
        change: ChangeId,
        unread: ChangeHead,
        update: ChangeUpdate,
    },
    /// Hand on an event, to whoever hears review.
    Emit(ReviewEvent),
    /// Answer the request of that number.
    Answer { id: Ticket, answer: Answer },
}

/// Review: the changes it knows, with what its forges deliver of each, and how they are stacked.
///
/// A change is known while a checkout has its branch, or a forge has an open pull request of it:
/// a source of checkouts states the branches that its checkouts have, and a forge delivers its pull requests.
/// Review holds one set of changes, worked out from what it holds of both, so the same input twice leaves it as it is.
/// It says what happened to each change as an [event](ReviewEvent), and knows nothing of who shows them:
/// it has no row, no group and no inbox.
///
/// What a forge last said outlives the run: review says when to keep it, each time a forge delivers and each time
/// the answer to a question changes how current it is, and starts from what was kept.
/// What a source of checkouts states is not kept: a source states it again.
///
/// A client looks at a change by following it, and review says what [became](ChangeUpdate) of each followed change,
/// and tells each forge which of its pull requests someone looks at.
/// While a change is followed, review asks its clones for the head that it is followed with, or for the only one it has:
/// when someone starts to look at it, and when it moves.
/// What a forge says of its pull request in full is [read](Output::ReadContent) when the change gets its first follower,
/// when its forge says that it is another one than it was, on the first delivery after it was not read, and on a refresh.
/// While someone follows review itself, it has the heads of a few unread changes fetched before anyone opens them.
/// It keeps what they read after the last follower left, for as many changes as its configuration says.
///
/// It reads no clock, sets no timer and asks nobody: the edge hands it what happened at `now`,
/// and carries out what [`handle`](Self::handle) returns.
#[derive(Debug, Clone)]
pub struct Review {
    config: ReviewConfig,
    /// The branches that the checkouts of each source have, as the source last stated them.
    stated: BTreeMap<SourceId, StatedBranches>,
    /// What each forge last said, by its host. A host has a forge when it has a key here.
    known: BTreeMap<ForgeHost, KnownPullRequests>,
    /// The forges that delivered: in this run, or in one before it of which that was kept.
    delivered: BTreeSet<ForgeHost>,
    /// The changes that are not known any more, while a checkout of them may not have been found yet: no event said that
    /// they left. Each is as it was last known, without the pull requests, which an event said went.
    may_be_there: BTreeMap<ChangeId, Known>,
    /// How current each forge is, as the last event about it said.
    statuses: BTreeMap<ForgeHost, SourceStatus>,
    /// The forges that I switched off, each since when.
    switched_off: BTreeMap<ForgeHost, Timestamp>,
    followers: u32,
    /// How many follow each change that anyone follows, by the head that counts for them.
    change_followers: BTreeMap<(ChangeId, ChangeHead), u32>,
    /// What the followers of each change were last told it is, by the head that counts for them.
    told: BTreeMap<(ChangeId, ChangeHead), ChangeContent>,
    /// The marks of each change that has any.
    marks: BTreeMap<ChangeId, ChangeMarks>,
    /// Whether the marks that are kept are known, and which could not be read.
    kept_marks: KeptMarks,
    /// What was asked about the read mark and the seen mark of each change and has no answer yet, in that order. None goes
    /// before another, so the last one asked is the one that stays.
    about_marks: BTreeMap<ChangeId, VecDeque<(Ticket, AboutMark)>>,
    /// The changes whose seen mark I set or took back in this run by itself, and not by finishing a review.
    seen_by_hand: BTreeSet<ChangeId>,
    /// The repositories whose clone was asked in this run which heads it keeps.
    heads_asked: BTreeSet<Repository>,
    /// What the clones counted to a head, by the change and the head.
    counted: BTreeMap<(ChangeId, CommitId), CountedFrom>,
    /// The pull requests that the feed of each forge was last told someone looks at.
    looked_at: BTreeMap<ForgeHost, BTreeSet<PullRequestId>>,
    /// The branches that the feed of each forge was last told to look for merges of.
    looked_for: BTreeMap<ForgeHost, BTreeSet<ChangeId>>,
    /// The changes whose forge said in this run what was merged from their branch, as long as nothing says that it may
    /// be another answer now.
    answered: BTreeSet<ChangeId>,
    /// When this run took its first input: what was merged before is no news.
    started: Option<Timestamp>,
    /// Every pull request that a forge named as open, in this run or in what was kept of it, and that is not known as
    /// merged since: the merge of one is news, though the clock of this machine may say that it is from before the start.
    seen_open: BTreeSet<PullRequestId>,
    /// The head of each pull request whose checks had ended when its forge last said them. It is news once, also when the
    /// forge does not say them for a while.
    ended: BTreeMap<PullRequestId, CommitId>,
    /// Every merge that this run said. One is said again when its branch comes back after its merges were let go.
    said_merged: BTreeSet<PullRequestId>,
    /// Who waits for their forge to say whether a commit was merged: the change and the commit that they asked about.
    ask_merged: BTreeMap<Ticket, (ChangeId, CommitId)>,
    /// Who waits for the forges to say how the pull requests of some branches stand.
    checks: BTreeMap<Ticket, Check>,
    /// Who waits for the forges to say what has a number.
    look_ups: BTreeMap<Ticket, LookUp>,
    /// Those who wait to hear which titles have some words.
    title_searches: BTreeMap<Ticket, TitleSearch>,
    /// Who waits for something to be merged.
    merging: Merging,
    /// The changes review knows: what its events are about.
    changes: KnownChanges,
    /// What each known change is now, with no head that counts, so with no read state.
    contents: BTreeMap<ChangeId, ChangeContent>,
    /// How the commits and the files stand of each head that review asked its clones about.
    /// One that is not here has none: nobody was shown it.
    files: HeldFiles,
    /// The followed changes that I refreshed with the input that is being taken.
    refreshed: BTreeSet<ChangeId>,
    /// Which head the one who began to follow each change last followed it with. What I write on the change is about that one.
    followed_last: BTreeMap<ChangeId, ChangeHead>,
    /// What is new in the files of each head since the seen mark of its change, or that it is being worked out.
    compared: BTreeMap<(ChangeId, ChangeHead), Comparison>,
    /// The heads that were fetched before anyone opened their change, and the ones that are due.
    ahead: FetchingAhead,
    /// The changes whose files are held and that nobody follows any more, the one that was let go last at the end.
    let_go: VecDeque<ChangeId>,
    /// What the forges say of the pull requests in full.
    on_forge: Contents,
    /// What I wrote about each change.
    drafts: Drafts,
}

/// What the clones counted to a head, by the commit it is counted from. None while they were only asked, or could not.
type CountedFrom = BTreeMap<CommitId, Option<CommitsSince>>;

/// A request that asks the forges how the pull requests of some branches stand, until each of them answered.
#[derive(Debug, Clone)]
struct Check {
    branches: Vec<ChangeId>,
    /// The branches that a forge was asked about and gave no answer for yet, nor failed to.
    waits_for: BTreeSet<ChangeId>,
    /// What is known by now. A branch that is not here is on a host with no forge, once nobody is waited for.
    checked: BTreeMap<ChangeId, CheckedPullRequest>,
}

/// What review knows of its changes, to read: a view that changes nothing.
///
/// It is what whoever hears an event reads the rest from: an event says that something happened to a change.
#[derive(Debug, Clone, Copy)]
pub struct Changes<'a> {
    review: &'a Review,
}

impl<'a> Changes<'a> {
    /// Every change review knows, by its repository and then by its branch.
    pub fn ids(self) -> impl Iterator<Item = &'a ChangeId> {
        self.review.changes.iter().map(|(change, _)| change)
    }

    /// What review knows of `change`: its base, its pull request, its place in its stack and its forge.
    /// `None` for a change that review does not know.
    pub fn summary(self, change: &ChangeId) -> Option<&'a ChangeSummary> {
        self.review
            .contents
            .get(change)
            .map(|content| &content.summary)
    }

    /// The changes that `change` is stacked on, the nearest first.
    pub fn below(self, change: &ChangeId) -> Vec<&'a ChangeId> {
        self.review.changes.below(change)
    }

    /// The changes that are stacked on `change` itself:
    /// by the number of their pull request, and the ones without after them, by branch.
    pub fn stacked_on(self, change: &ChangeId) -> Vec<&'a ChangeId> {
        self.review.changes.stacked_on(change)
    }

    /// The heads of `change`, each with when it moved there. `None` for a change that review does not know.
    pub fn heads(self, change: &ChangeId) -> Option<&'a ChangeHeads> {
        self.review
            .contents
            .get(change)
            .map(|content| &content.heads)
    }

    /// How I stand with `change`, for the head `unread`, or the other one when the change has only that.
    /// `None` for a change that review does not know, or that has no head to read.
    pub fn read_state(self, change: &ChangeId, unread: ChangeHead) -> Option<ReadState> {
        let content = self.review.contents.get(change)?;
        self.review.read_state(change, &content.heads, unread)
    }

    /// How many threads of `change` [wait for me](ReviewLog::answered_threads).
    pub fn answered(self, change: &ChangeId) -> usize {
        self.review.drafts.answered(change)
    }

    /// My last verdict on `change`, with what came after it for the head `unread`, or the other one when the change has only
    /// that.
    pub fn verdict(self, change: &ChangeId, unread: ChangeHead) -> Option<VerdictNow> {
        let content = self.review.contents.get(change)?;
        self.review.verdict_now(change, &content.heads, unread)
    }

    /// When I finished my last review of `change`.
    pub fn reviewed_at(self, change: &ChangeId) -> Option<Timestamp> {
        self.review.drafts.last_verdict(change).map(|it| it.at)
    }

    /// The pull requests that were merged from the branch of `change`, and the one that was not, as far as its forge
    /// said. `None` when review never heard of one, which does not say that there is none.
    pub fn merged(self, change: &ChangeId) -> Option<&'a MergedBranch> {
        let host = ForgeHost::of(&change.repository);
        self.review.known.get(&host)?.merged_from(change)
    }

    /// The pull request of `change` as its row shows it: the open one that concerns me, and else what
    /// [`MergedBranch::current`] says, merged or not. `None` when none is known.
    pub fn pull_request(self, change: &ChangeId) -> Option<PullRequestNumber> {
        let concerns_me = self.review.changes.pull_request(change).map(|it| it.number);
        concerns_me.or_else(|| {
            let of_branch = self.merged(change)?;
            let merged = of_branch.current().map(|it| it.number);
            merged.or_else(|| of_branch.unmerged.as_ref().map(|it| it.number))
        })
    }

    /// The pull request of `change` that was merged with its head at exactly `commit`: the commit that is checked out
    /// now, which can be a later one than a source of checkouts last stated. `None` when no such merge is known.
    pub fn merged_at(self, change: &ChangeId, commit: &CommitId) -> Option<&'a MergedPullRequest> {
        self.merged(change)?.at(commit)
    }

    /// Every branch that review knows a merged pull request of. It is what whoever may have missed a
    /// [`PullRequestMerged`](ReviewEvent::PullRequestMerged) reads.
    pub fn merges(self) -> impl Iterator<Item = &'a MergedBranch> {
        self.review
            .known
            .values()
            .flat_map(KnownPullRequests::merges)
            .map(|known| &known.branch)
            .filter(|branch| !branch.pull_requests.is_empty())
    }

    /// What I wrote about `change`, with where its threads sit now, as far as their files were read.
    /// `None` while it is not loaded.
    pub fn review_log(self, change: &ChangeId) -> Option<(&'a ReviewLog, &'a Places)> {
        self.review.drafts.get(change)
    }

    /// Each forge, by its host, with how current what it said is.
    pub fn forges(self) -> impl Iterator<Item = Source> + 'a {
        let review = self.review;
        review
            .known
            .iter()
            .map(|(host, known)| review.forge_source(host, known))
    }
}

impl Review {
    /// Review before anything happened: no source said anything, so no change is known,
    /// and nobody follows, so every feed rests.
    pub fn new(config: ReviewConfig) -> Self {
        let known: BTreeMap<ForgeHost, KnownPullRequests> = config
            .forges
            .keys()
            .map(|host| (host.clone(), KnownPullRequests::waiting(host.clone())))
            .collect();
        Self {
            stated: BTreeMap::new(),
            statuses: known
                .iter()
                .map(|(host, known)| (host.clone(), known.status().clone()))
                .collect(),
            known,
            config,
            delivered: BTreeSet::new(),
            may_be_there: BTreeMap::new(),
            switched_off: BTreeMap::new(),
            followers: 0,
            change_followers: BTreeMap::new(),
            told: BTreeMap::new(),
            marks: BTreeMap::new(),
            kept_marks: KeptMarks::default(),
            seen_by_hand: BTreeSet::new(),
            heads_asked: BTreeSet::new(),
            about_marks: BTreeMap::new(),
            counted: BTreeMap::new(),
            looked_at: BTreeMap::new(),
            looked_for: BTreeMap::new(),
            started: None,
            seen_open: BTreeSet::new(),
            ended: BTreeMap::new(),
            said_merged: BTreeSet::new(),
            answered: BTreeSet::new(),
            ask_merged: BTreeMap::new(),
            checks: BTreeMap::new(),
            look_ups: BTreeMap::new(),
            title_searches: BTreeMap::new(),
            merging: Merging::default(),
            changes: KnownChanges::default(),
            contents: BTreeMap::new(),
            files: BTreeMap::new(),
            refreshed: BTreeSet::new(),
            followed_last: BTreeMap::new(),
            compared: BTreeMap::new(),
            ahead: FetchingAhead::default(),
            let_go: VecDeque::new(),
            on_forge: Contents::default(),
            drafts: Drafts::default(),
        }
    }

    /// Takes one thing that happened at `now`, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        self.started.get_or_insert(now);
        let mut outputs = Vec::new();
        let known_since = self.news_since(&input);
        let is_delivery = matches!(input, Input::Delivered(_));
        match input {
            Input::BranchesStated { source, stated } => {
                self.stated.entry(source).or_default().stated(stated);
            }
            Input::KnownPullRequestsLoaded { known } => {
                for kept in known {
                    if let Some(held) = self.known.get_mut(kept.host())
                        && *held.status() == SourceStatus::Waiting
                    {
                        if kept.was_delivered() {
                            self.delivered.insert(kept.host().clone());
                        }
                        self.seen_open.extend(kept.pull_requests().map(id_of));
                        *held = kept;
                    }
                }
            }
            Input::ChangeMarksLoaded(kept) => self.marks_loaded(kept),
            Input::ChangeMarksNotLoaded => self.kept_marks = KeptMarks::NotRead,
            Input::Delivered(Delivery {
                host,
                pull_requests,
            }) => {
                // How an open one ends is asked once it is gone.
                for open in pull_requests.iter().filter(|it| !it.from_fork) {
                    self.answered.remove(&ChangeId {
                        repository: open.repository.clone(),
                        branch: open.head.clone(),
                    });
                }
                self.seen_open.extend(pull_requests.iter().map(id_of));
                if let Some(before) = self.known.get(&host) {
                    note_ended(&mut self.ended, before.pull_requests());
                }
                self.told_by(&host, &mut outputs, |known| {
                    known.delivered(pull_requests, now);
                });
                self.ask_after_a_failure(&host);
                self.delivered.insert(host);
            }
            Input::MergesFound(MergesFound { host, branches }) => {
                let checked_out = self.checked_out_at();
                // A branch that no checkout has any more was asked after too late.
                let found = branches
                    .into_iter()
                    .filter_map(|branch| {
                        let commits = checked_out.get(&branch.change)?.clone();
                        Some((branch, commits))
                    })
                    .collect();
                self.merged(&host, found, &mut outputs);
            }
            Input::MergedAtAsked { id, change, commit } => {
                self.asked_whether_merged(id, change, commit, &mut outputs);
            }
            Input::MergedFromAnswered {
                id,
                host,
                branches,
                answer,
            } => {
                self.merged_from_answered(id, &host, branches, answer, &mut outputs);
            }
            Input::LookUpAsked {
                id,
                number,
                repositories,
                ask,
            } => self.asked_to_look_up(id, number, repositories, ask, &mut outputs),
            Input::ItemsAnswered {
                id,
                host,
                repositories,
                answer,
            } => {
                self.items_answered(id, &host, repositories, answer);
                self.answer_look_up(id, &mut outputs);
            }
            Input::TitlesAsked {
                id,
                words,
                repositories,
                ask,
            } => self.asked_for_titles(id, words, repositories, ask, &mut outputs),
            Input::TitlesAnswered { id, host, answer } => {
                self.titles_answered(id, &host, answer);
                self.answer_titles(id, &mut outputs);
            }
            Input::ItemTextAnswered {
                id,
                repository,
                number,
                answer,
            } => {
                let read = match answer {
                    Ok(Some(text)) => Ok(text),
                    Ok(None) => Err(ItemTextError::NoItem { repository, number }),
                    Err(error) => Err(ItemTextError::NotAnswered { error }),
                };
                let answer = Answer::ItemTextRead(read);
                outputs.push(Output::Answer { id, answer });
            }
            Input::MergeableAnswered { id, answer } => {
                self.mergeable_answered(id, answer, &mut outputs);
            }
            Input::MergeIsLate { id, reason } => self.merge_is_late(id, reason, &mut outputs),
            Input::MergeAnswered { id, answer } => self.merge_answered(id, answer, &mut outputs),
            Input::ContentRead {
                pull_request,
                answer,
            } => self.content_was_read(&pull_request, answer, now, &mut outputs),
            Input::KnownContentListed { kept } => self.on_forge.are_kept(kept),
            Input::KnownContentLoaded {
                pull_request,
                content,
            } => self.on_forge.loaded(&pull_request, content),
            Input::ForgeAsked(asked) => {
                return vec![Output::Emit(ReviewEvent::ForgeAsked(asked))];
            }
            Input::FeedFailed { host, error } => {
                self.told_by(&host, &mut outputs, |known| known.failed(error, now));
            }
            Input::FollowersChanged { followers } => {
                if (self.followers > 0) != (followers > 0) {
                    outputs.extend(self.asked_forges().cloned().map(|host| {
                        if followers > 0 {
                            Output::FeedWorks { host }
                        } else {
                            Output::FeedRests { host }
                        }
                    }));
                }
                self.followers = followers;
            }
            Input::BringUpToDate => {
                let hosts = self.asked_forges().cloned();
                outputs.extend(hosts.map(|host| Output::AskNow { host }));
            }
            Input::ForgeSwitched { host, switch } => {
                self.switched(host, switch, now, &mut outputs);
            }
            Input::ChangeFollowersChanged {
                change,
                unread,
                followers,
            } => {
                self.followed_by(change, unread, followers);
            }
            Input::Fetched {
                change,
                which,
                against,
                range,
                base,
                diff,
                counted,
            } => {
                let head = range.head.clone();
                self.clone_has(&change, &head, counted, &mut outputs);
                let files = if diff.patch.len() > self.config.largest_shown {
                    ChangeFiles::TooLarge { head: head.clone() }
                } else {
                    match FilesAtHead::read(range, diff) {
                        Some(files) => ChangeFiles::Ready(Arc::new(files)),
                        // What the clone wrote is no diff that review reads.
                        None => ChangeFiles::Unavailable {
                            head: head.clone(),
                            error: FetchError::Failed,
                        },
                    }
                };
                let answer = FilesAnswer { files, base };
                self.fetched(change, which, &head, &against, answer, now);
            }
            Input::FetchFailed {
                change,
                which,
                against,
                head,
                error,
            } => {
                let was_amended =
                    which == ChangeHead::Local && matches!(error, FetchError::HeadNotFound);
                let head_of_it = head.clone();
                let files = match was_amended {
                    // Its checkout is at another commit by now, and states it in a moment: that is fetched.
                    true => ChangeFiles::Fetching { head: head_of_it },
                    false => ChangeFiles::Unavailable {
                        head: head_of_it,
                        error,
                    },
                };
                let base = BaseRead::Done;
                let answer = FilesAnswer { files, base };
                self.fetched(change, which, &head, &against, answer, now);
            }
            Input::FetchedAhead {
                change,
                head,
                counted,
            } => {
                self.clone_has(&change, &head, counted, &mut outputs);
                self.was_fetched_ahead(&change, &head, Became::Fetched);
            }
            Input::FetchAheadFailed { change, head } => {
                self.was_fetched_ahead(&change, &head, Became::NotFetched);
                outputs.push(Output::WaitToFetchAhead { change, head });
            }
            Input::WaitedToFetchAhead { change, head } => {
                self.may_fetch_ahead_again(&change, &head);
            }
            Input::DraftAsked {
                id,
                change,
                request,
            } => {
                // What is on its way can end, and an agent that is through is heard, also once the change is merged. I
                // take off what I did not send. A new reply of mine would be stuck: nothing is sent from there. A review that is
                // finished already is said once more, and the draft refuses any other.
                let goes_on_without_the_change = matches!(
                    request,
                    DraftRequest::TakeCommentsToSend { .. }
                        | DraftRequest::EndSending { .. }
                        | DraftRequest::DeleteComment { .. }
                        | DraftRequest::Finish { .. }
                        | DraftRequest::ReadAsText { .. }
                        | DraftRequest::Reply {
                            by: Caller::Session { .. },
                            ..
                        }
                        | DraftRequest::ResolveThread { .. }
                );
                if self.changes.get(&change).is_some() || goes_on_without_the_change {
                    let about = about(
                        &self.config,
                        &self.contents,
                        &self.files,
                        &self.followed_last,
                        &change,
                    );
                    self.drafts
                        .asked(id, &change, request, &about, now, &mut outputs);
                } else {
                    let answer = Err(DraftError::UnknownChange { change });
                    outputs.push(Output::AnswerDraft { id, answer });
                }
            }
            Input::ReviewLogLoaded { change, log } => {
                let about = about(
                    &self.config,
                    &self.contents,
                    &self.files,
                    &self.followed_last,
                    &change,
                );
                self.drafts.loaded(&change, log, &about, now, &mut outputs);
                self.set_owed_seen_mark(&change, &mut outputs);
            }
            Input::ReviewLogsNotListed => self.drafts.not_listed(),
            Input::ReviewLogsListed(logs) => {
                let (kept, marks) = (&self.kept_marks, &self.marks);
                let owes = |change: &ChangeId, last| owes_seen_mark(kept, marks, change, last);
                self.drafts.listed(logs, owes, &mut outputs);
            }
            Input::ReviewLogSaved { change, saved } => {
                // The seen mark and the event come after the log, and before I hear that it is finished.
                if let (Ok(()), Some(review)) = (saved, self.drafts.finishing(&change)) {
                    let reviewed = ReviewEvent::ChangeReviewed {
                        change: change.clone(),
                        review: review.id,
                        head: review.on.head.clone(),
                        verdict: review.verdict,
                        at: review.finished_at,
                    };
                    let (id, on) = (review.id, review.on.clone());
                    self.mark_reviewed(&change, id, on, &mut outputs);
                    outputs.push(Output::Emit(reviewed));
                }
                let about = about(
                    &self.config,
                    &self.contents,
                    &self.files,
                    &self.followed_last,
                    &change,
                );
                self.drafts.saved(&change, saved, &about, now, &mut outputs);
            }
            Input::DiffRead {
                change,
                range,
                diff,
            } => {
                let about = about(
                    &self.config,
                    &self.contents,
                    &self.files,
                    &self.followed_last,
                    &change,
                );
                self.drafts
                    .diff_read(&change, &range, diff, &about, now, &mut outputs);
            }
            Input::DiffSaved {
                change,
                state,
                saved,
            } => {
                let about = about(
                    &self.config,
                    &self.contents,
                    &self.files,
                    &self.followed_last,
                    &change,
                );
                self.drafts
                    .diff_saved(&change, &state, saved, &about, now, &mut outputs);
            }
            Input::DiffsListed { diffs } => self.drafts.diffs_listed(diffs, &mut outputs),
            Input::FilesRead {
                change,
                range,
                files,
            } => {
                let about = about(
                    &self.config,
                    &self.contents,
                    &self.files,
                    &self.followed_last,
                    &change,
                );
                self.drafts
                    .files_read(&change, &range, &files, &about, now, &mut outputs);
            }
            Input::CommitsLookedFor {
                repository,
                range,
                held,
            } => self.commits_looked_for(&repository, &range, &held, &mut outputs),
            Input::HeadsListed { repository, heads } => {
                self.heads_listed(repository, heads, &mut outputs);
            }
            Input::Compared {
                change,
                seen,
                now,
                since,
            } => self.was_compared(&change, &seen, &now, since),
            Input::Requested { id, request } => {
                let answer = match request {
                    Request::Refresh { repository } => {
                        self.drafts.list_again(&mut outputs);
                        let refreshed = self.refresh(repository.clone(), &mut outputs);
                        if refreshed.is_ok() {
                            let is_meant = |change: &ChangeId| {
                                repository
                                    .as_ref()
                                    .is_none_or(|repository| change.repository == *repository)
                            };
                            self.ask_again_for_missing_files(is_meant);
                            self.read_contents_again(is_meant);
                            self.refreshed = self.followed();
                            self.refreshed.retain(is_meant);
                        }
                        Some(Answer::Refreshed(refreshed))
                    }
                    Request::MarkRead {
                        change,
                        head,
                        moves,
                    } => {
                        let asked = AboutMark::Read { head, moves };
                        self.asked_about_a_mark(id, change, asked, &mut outputs);
                        None
                    }
                    Request::MarkUnread { change, from } => {
                        let asked = AboutMark::NotRead { from };
                        self.asked_about_a_mark(id, change, asked, &mut outputs);
                        None
                    }
                    Request::MarkSeen { change, seen } => {
                        let asked = AboutMark::Seen(seen);
                        self.asked_about_a_mark(id, change, asked, &mut outputs);
                        None
                    }
                    Request::UnmarkSeen { change } => {
                        self.asked_about_a_mark(id, change, AboutMark::NotSeen, &mut outputs);
                        None
                    }
                    Request::MarkViewed { change, at, path } => Some(Answer::MarkedViewed(
                        self.mark_viewed(change, &at, path, &mut outputs),
                    )),
                    Request::UnmarkViewed { change, path } => Some(Answer::UnmarkedViewed(
                        self.unmark_viewed(change, path, &mut outputs),
                    )),
                    Request::CheckPullRequests { branches } => {
                        self.asked_to_check(id, branches, &mut outputs);
                        None
                    }
                    Request::CanMerge { change } => self
                        .asked_whether_it_can_be_merged(id, change, now, &mut outputs)
                        .err()
                        .map(|error| Answer::CanMerge(Err(error))),
                    Request::Merge { change, what } => self
                        .asked_to_merge(id, change, what, now, &mut outputs)
                        .err()
                        .map(|error| Answer::Merged(Err(error))),
                    Request::ReadItemText { repository, number } => {
                        match self.forge_to_ask(&repository) {
                            Ok(host) => {
                                outputs.push(Output::AskItemText {
                                    id,
                                    host,
                                    repository,
                                    number,
                                });
                                None
                            }
                            Err(error) => Some(Answer::ItemTextRead(Err(error))),
                        }
                    }
                };
                outputs.extend(answer.map(|answer| Output::Answer { id, answer }));
            }
        }
        self.follow_up(known_since, now, &mut outputs);
        if is_delivery {
            self.say_what_is_due();
        }
        self.fetch_ahead(&mut outputs);
        outputs
    }

    /// Since when what `input` makes known is known. It is asked before the input is taken.
    fn news_since(&self, input: &Input) -> KnownSince {
        match input {
            Input::KnownPullRequestsLoaded { .. } => KnownSince::BeforeTheStart,
            Input::BranchesStated { source, stated } => {
                let held = self.stated.get(source);
                held.map_or(KnownSince::BeforeTheStart, |it| it.news_since(stated))
            }
            Input::Delivered(delivery) if !self.delivered.contains(&delivery.host) => {
                KnownSince::BeforeTheStart
            }
            // Nothing else than these makes a change or its pull request known.
            _ => KnownSince::ThisRun,
        }
    }

    /// What review knows of its changes, to read.
    pub fn changes(&self) -> Changes<'_> {
        Changes { review: self }
    }

    /// What `change` is now, with how I stand with it for the head `unread`, or `None` when review does not know
    /// it: no checkout has its branch, and no forge an open pull request of it.
    pub fn content(&self, change: &ChangeId, unread: ChangeHead) -> Option<ChangeContent> {
        let content = self.contents.get(change)?;
        let files = self.files_shown(change, content, unread);
        Some(ChangeContent {
            state: self.read_state(change, &content.heads, unread),
            last_verdict: self.verdict_now(change, &content.heads, unread),
            marks: self.file_marks(change, &files),
            threads: self.drafts.threads(change, range_of(&files)),
            fetched_at: self.local_fetched_at(change, content, unread),
            files,
            ..content.clone()
        })
    }

    /// How I stand with `change` for the head `unread` of `heads`, or the other one when it has only that.
    fn read_state(
        &self,
        change: &ChangeId,
        heads: &ChangeHeads,
        unread: ChangeHead,
    ) -> Option<ReadState> {
        let head = &heads.counted(unread)?.commit;
        let mark = self.marks.get(change).and_then(ChangeMarks::read);
        let counted = mark.and_then(|mark| self.counted_from(change, head, mark));
        Some(ReadState::of(head, mark, counted))
    }

    /// What the clones counted from `mark` to `head`, once they did.
    fn counted_from(
        &self,
        change: &ChangeId,
        head: &CommitId,
        mark: &CommitId,
    ) -> Option<CommitsSince> {
        let of_head = self.counted.get(&(change.clone(), head.clone()))?;
        of_head.get(mark).copied().flatten()
    }

    /// My last verdict on `change`, with what came after it for the head `unread` of `heads`.
    fn verdict_now(
        &self,
        change: &ChangeId,
        heads: &ChangeHeads,
        unread: ChangeHead,
    ) -> Option<VerdictNow> {
        let last = self.drafts.last_verdict(change)?.clone();
        let since = heads.counted(unread).map(|head| {
            let counted = self.counted_from(change, &head.commit, &last.head);
            ReadState::of(&head.commit, Some(&last.head), counted)
        });
        let since = match since {
            Some(ReadState::Read) => SinceVerdict::Nothing,
            Some(ReadState::Unread { new }) => SinceVerdict::Commits { new },
            // It is at no commit that is known.
            None => SinceVerdict::Commits { new: None },
        };
        Some(VerdictNow { last, since })
    }

    /// The forge of `host` said something, which `take` takes into what review holds of it.
    /// What is held is kept when that changed it. A host that has no forge here said nothing.
    fn told_by(
        &mut self,
        host: &ForgeHost,
        outputs: &mut Vec<Output>,
        take: impl FnOnce(&mut KnownPullRequests),
    ) {
        let Some(known) = self.known.get_mut(host) else {
            return;
        };
        let before = known.clone();
        take(known);
        if *known != before {
            outputs.push(Output::SaveKnownPullRequests(known.clone()));
        }
    }

    /// `change` has `followers` followers now.
    ///
    /// Someone who starts to look at a change whose commits were not there has them asked for again.
    /// A change that nobody follows any more keeps its files, until too many others were let go after it.
    fn followed_by(&mut self, change: ChangeId, unread: ChangeHead, followers: u32) {
        let was_followed = self.is_followed(&change);
        let key = (change.clone(), unread);
        if followers > 0 {
            if !was_followed {
                self.let_go.retain(|held| *held != change);
                self.drafts.try_again(&change);
                self.compare_again(|compared| *compared == change);
                self.read_contents_again(|read| *read == change);
                self.count_again(|counted| *counted == change);
            }
            let before = self.change_followers.get(&key).copied().unwrap_or(0);
            if followers > before {
                self.followed_last.insert(change.clone(), unread);
            }
            if before == 0 {
                self.look_again(&change, unread);
                if let Some(content) = self.content(&change, unread) {
                    // A follower that starts gets what the change is now as its snapshot.
                    self.told.insert(key.clone(), content);
                }
            }
            self.change_followers.insert(key, followers);
            return;
        }
        self.change_followers.remove(&key);
        self.told.remove(&key);
        if !was_followed {
            return;
        }
        let other = (change.clone(), unread.other());
        if self.change_followers.contains_key(&other) {
            self.followed_last.insert(change, unread.other());
        } else if self.has_files(&change) {
            self.let_go.push_back(change);
            while self.let_go.len() > self.config.kept_changes {
                if let Some(oldest) = self.let_go.pop_front() {
                    self.let_go_of_files(&oldest);
                }
            }
        } else {
            self.followed_last.remove(&change);
        }
    }

    /// Review's clone has the head `head` of `change` now, and `counted` its commits past each commit that it was handed, where
    /// it could.
    fn clone_has(
        &mut self,
        change: &ChangeId,
        head: &CommitId,
        counted: Vec<SinceMark>,
        outputs: &mut Vec<Output>,
    ) {
        if let Some(asked) = self.counted.get_mut(&(change.clone(), head.clone())) {
            for SinceMark { mark, commits } in counted {
                if let Some(since) = asked.get_mut(&mark) {
                    *since = Some(commits);
                }
            }
        }
        if self.changes.get(change).is_some() {
            outputs.push(Output::Emit(ReviewEvent::HeadFetched {
                change: change.clone(),
                head: head.clone(),
            }));
        }
    }

    /// Every forge that is not switched off.
    fn asked_forges(&self) -> impl Iterator<Item = &ForgeHost> {
        let hosts = self.known.keys();
        hosts.filter(|host| !self.is_off(host))
    }

    fn is_off(&self, host: &ForgeHost) -> bool {
        self.switched_off.contains_key(host)
    }

    /// The forge of `host` is on or off now. One that is on again is asked at once, by its feed that works again while
    /// someone follows review, and once otherwise: its feed goes on resting. The commits that were not there of its changes are asked for again.
    fn switched(
        &mut self,
        host: ForgeHost,
        switch: ForgeSwitch,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if !self.known.contains_key(&host) {
            return;
        }
        match switch {
            ForgeSwitch::Off if !self.is_off(&host) => {
                // At rest too: a round that was asked for once may still have questions to ask.
                outputs.push(Output::FeedRests { host: host.clone() });
                self.switched_off.insert(host, now);
            }
            ForgeSwitch::On if self.switched_off.remove(&host).is_some() => {
                outputs.push(match self.followers {
                    0 => Output::AskNow { host: host.clone() },
                    _ => Output::FeedWorks { host: host.clone() },
                });
                let is_its = |change: &ChangeId| ForgeHost::of(&change.repository) == host;
                self.ask_again_for_missing_files(is_its);
                self.read_contents_again(is_its);
            }
            ForgeSwitch::On | ForgeSwitch::Off => {}
        }
    }

    /// How current what the forge of `host` said is. One that is off is as old as what it last said.
    fn status(&self, host: &ForgeHost, known: &KnownPullRequests) -> SourceStatus {
        let Some(switched_off) = self.switched_off.get(host) else {
            return known.status().clone();
        };
        SourceStatus::Old {
            since: match known.status() {
                SourceStatus::Waiting => *switched_off,
                SourceStatus::Current { at } => *at,
                SourceStatus::Old { since, .. } => *since,
            },
            error: FeedError::SwitchedOff,
        }
    }

    /// The forge of the repository, or every forge, is asked now, unless it is switched off.
    /// A repository is known while review knows a change of it, and one whose host has no forge asks nobody.
    fn refresh(
        &self,
        repository: Option<Repository>,
        outputs: &mut Vec<Output>,
    ) -> Result<(), RefreshError> {
        let hosts: Vec<ForgeHost> = match repository {
            Some(repository) => {
                let known = self
                    .changes
                    .iter()
                    .any(|(change, _)| change.repository == repository);
                if !known {
                    return Err(RefreshError::UnknownRepository { repository });
                }
                let host = ForgeHost::of(&repository);
                let of_it = self.asked_forges().filter(|asked| **asked == host);
                of_it.cloned().collect()
            }
            None => self.asked_forges().cloned().collect(),
        };
        outputs.extend(hosts.into_iter().map(|host| Output::AskNow { host }));
        Ok(())
    }

    /// The files that are not there of the followed changes that `are_meant` are asked for again.
    fn ask_again_for_missing_files(&mut self, are_meant: impl Fn(&ChangeId) -> bool) {
        let followed = self.followed();
        let asked = |change: &ChangeId| followed.contains(change) && are_meant(change);
        self.files.retain(|(change, _), held| {
            !(asked(change) && matches!(held.files, ChangeFiles::Unavailable { .. }))
        });
        self.count_again(asked);
        self.compare_again(asked);
    }

    /// The commits of the changes that `are_meant` are counted again where the clones could not. What they counted stays.
    fn count_again(&mut self, are_meant: impl Fn(&ChangeId) -> bool) {
        for ((change, _), from) in &mut self.counted {
            if are_meant(change) {
                from.retain(|_, commits| commits.is_some());
            }
        }
    }

    /// Whether anyone follows `change`, whichever head counts for them.
    fn is_followed(&self, change: &ChangeId) -> bool {
        self.change_followers
            .keys()
            .any(|(followed, _)| followed == change)
    }

    /// Every change that anyone follows.
    fn followed(&self) -> BTreeSet<ChangeId> {
        self.change_followers
            .keys()
            .map(|(change, _)| change.clone())
            .collect()
    }

    /// Works out the changes that are known now, says what became of the followed ones,
    /// notes which marks are of a change that is gone, and says what happened as events: what came is `known_since` then.
    fn follow_up(&mut self, known_since: KnownSince, now: Timestamp, outputs: &mut Vec<Output>) {
        let changes = KnownChanges::new(
            self.known
                .values()
                .flat_map(KnownPullRequests::pull_requests),
            self.stated.values().flat_map(StatedBranches::iter),
        );
        let before = std::mem::replace(&mut self.changes, changes);
        self.follow_up_changes(outputs);
        let ready = self.files.iter().filter(|(_, held)| held.ready().is_some());
        let mut with_drafts: BTreeSet<ChangeId> = self.drafts.changes().cloned().collect();
        with_drafts.extend(ready.map(|((change, _), _)| change.clone()));
        // One whose diff is too large never has files, and what I wrote on it is shown and sent all the same.
        with_drafts.extend(self.followed());
        for change in with_drafts {
            let about = about(
                &self.config,
                &self.contents,
                &self.files,
                &self.followed_last,
                &change,
            );
            self.drafts.follow(&change, &about, now, outputs);
        }
        self.follow_up_threads(outputs);
        self.follow_up_looks(outputs);
        self.follow_up_merges(now, outputs);
        self.follow_up_gone(now, outputs);
        let mut events = self.change_events(&before, known_since);
        events.extend(self.forge_status_events());
        outputs.extend(events.into_iter().map(Output::Emit));
    }

    /// What happened between the changes that were known `before` and the ones that are known now. What came is `known`
    /// since then.
    fn change_events(&mut self, before: &KnownChanges, known: KnownSince) -> Vec<ReviewEvent> {
        let mut events = Vec::new();
        for (id, now) in self.changes.iter() {
            let gone = self.may_be_there.remove(id);
            match before.get(id).or(gone.as_ref()) {
                Some(was) => events.extend(what_changed(id, was, now, &self.ended, known)),
                None => {
                    events.push(ReviewEvent::ChangeAppeared {
                        change: id.clone(),
                        known,
                    });
                    if known == KnownSince::ThisRun {
                        events.extend(pull_requests_changed(
                            id,
                            &Known::default(),
                            now,
                            &self.ended,
                            known,
                        ));
                    }
                }
            }
        }
        for (id, was) in before.iter() {
            if self.changes.get(id).is_none() {
                events.extend(pull_requests_changed(
                    id,
                    was,
                    &Known::default(),
                    &self.ended,
                    known,
                ));
                let without_any = Known {
                    pull_request: None,
                    others: Vec::new(),
                    ..was.clone()
                };
                self.may_be_there.insert(id.clone(), without_any);
            }
        }
        if self.every_checkout_is_found() {
            let left = std::mem::take(&mut self.may_be_there).into_keys();
            events.extend(left.map(|change| ReviewEvent::ChangeLeft { change }));
        }
        events
    }

    /// Every source of checkouts looked at everything it has.
    fn every_checkout_is_found(&self) -> bool {
        let mut sources = self.stated.values();
        !self.stated.is_empty() && sources.all(|it| it.looked() == Looked::Everywhere)
    }

    /// When each forge last said which pull requests are open, unless that was not in this run or it cannot be asked now.
    /// What was kept of one does not count: a pull request may have been opened since.
    fn heard_forges(&self) -> BTreeMap<ForgeHost, Option<Timestamp>> {
        let heard = self.known.iter().map(|(host, known)| {
            let at = match (self.status(host, known), self.started) {
                (SourceStatus::Current { at }, Some(started)) if at >= started => Some(at),
                (
                    SourceStatus::Current { .. } | SourceStatus::Waiting | SourceStatus::Old { .. },
                    _,
                ) => None,
            };
            (host.clone(), at)
        });
        heard.collect()
    }

    /// Notes which changes are gone with what is kept of each, its marks and its review log, and lets go of what is kept for
    /// longer than review keeps it. A change can have one without the other.
    fn follow_up_gone(&mut self, now: Timestamp, outputs: &mut Vec<Output>) {
        let gone = Gone {
            changes: &self.changes,
            found: self.found(),
            keep: self.config.keep_marks,
            now,
        };
        let marks = self.marks.iter();
        let marks = marks.map(|(change, marks)| {
            let keeping = gone.keeping(change, marks.gone_since());
            (change.clone(), keeping)
        });
        let marks = marks
            .filter(|(_, keeping)| *keeping != Keeping::AsItWas)
            .collect();
        self.drafts.follow_up_gone(&gone, outputs);
        let found = gone.found;
        self.follow_up_marks(marks, outputs);
        self.ask_for_held_heads(&found, outputs);
    }

    fn found(&self) -> Found {
        Found {
            looked: match self.every_checkout_is_found() {
                true => Looked::Everywhere,
                false => Looked::NotEverywhere,
            },
            forges: self.heard_forges(),
        }
    }

    /// An event for each forge that is not as current as the last event about it said, and holds what they say.
    fn forge_status_events(&mut self) -> Vec<ReviewEvent> {
        let mut events = Vec::new();
        for (host, known) in &self.known {
            let status = self.status(host, known);
            if self.statuses.get(host) != Some(&status) {
                self.statuses.insert(host.clone(), status.clone());
                events.push(ReviewEvent::ForgeStatusChanged {
                    host: host.clone(),
                    status,
                });
            }
        }
        events
    }

    /// Asks for the head of each followed change that review does not hold, with what it has past the read mark,
    /// says what became of each change to the ones that follow it, part by part, and holds what every change is now.
    fn follow_up_changes(&mut self, outputs: &mut Vec<Output>) {
        self.contents = self.contents();
        let mut looked_at = BTreeSet::new();
        for change in self.followed() {
            let Some(content) = self.contents.get(&change) else {
                continue;
            };
            let pull_request = content.summary.pull_request.clone();
            self.ask_for_heads(&change, outputs);
            if let Some(pull_request) = &pull_request {
                self.ask_for_the_content(pull_request, outputs);
                looked_at.insert(pull_request.id());
            }
            self.ask_what_is_new(&change, outputs);
        }
        self.refreshed.clear();
        self.let_go_of_contents(&looked_at, outputs);
        let mut contents = std::mem::take(&mut self.contents);
        for content in contents.values_mut() {
            content.on_forge = self.content_now(&content.summary);
        }
        self.contents = contents;
        self.let_go_of_comparisons();
        self.counted.retain(|(change, head), _| {
            self.contents.get(change).is_some_and(|content| {
                [&content.heads.pushed, &content.heads.local]
                    .into_iter()
                    .flatten()
                    .any(|at| at.commit == *head)
            })
        });
        let followers: Vec<(ChangeId, ChangeHead)> =
            self.change_followers.keys().cloned().collect();
        for (change, unread) in followers {
            let mut now = self.content(&change, unread);
            let key = (change.clone(), unread);
            let was = self.told.get(&key);
            if let Some(now) = &mut now {
                // Its files are followed first: `follow_up_threads` says what became of them.
                now.threads = was.map(|was| was.threads.clone()).unwrap_or_default();
            }
            let mut updates = Vec::new();
            match &now {
                Some(now) => {
                    if was.map(|was| &was.summary) != Some(&now.summary) {
                        updates.push(ChangeUpdate::Summary(Box::new(now.summary.clone())));
                    }
                    let on_forge = was.map(|was| &was.on_forge);
                    if on_forge != Some(&now.on_forge) {
                        updates.push(ChangeUpdate::OnForge {
                            now: now.on_forge.clone(),
                            last: LastSaid::between(
                                on_forge.and_then(Option::as_ref),
                                now.on_forge.as_ref(),
                            ),
                        });
                    }
                    if was.map(|was| (&was.heads, was.state, &was.last_verdict))
                        != Some((&now.heads, now.state, &now.last_verdict))
                    {
                        updates.push(ChangeUpdate::Heads {
                            heads: now.heads.clone(),
                            state: now.state,
                            last_verdict: now.last_verdict.clone(),
                        });
                    }
                    if was.map(|was| &was.files) != Some(&now.files) {
                        updates.push(ChangeUpdate::Files {
                            files: now.files.clone(),
                            fetched_at: now.fetched_at,
                            marks: now.marks.clone(),
                        });
                    } else if was.map(|was| (&was.marks, was.fetched_at))
                        != Some((&now.marks, now.fetched_at))
                        && let Some(files) = now.files.ready()
                    {
                        updates.push(ChangeUpdate::FilesMarked {
                            at: files.range.clone(),
                            fetched_at: now.fetched_at,
                            marks: now.marks.clone(),
                        });
                    }
                }
                None if was.is_some() => updates.push(ChangeUpdate::Left),
                None => {}
            }
            outputs.extend(updates.into_iter().map(|update| Output::PublishChange {
                change: change.clone(),
                unread,
                update,
            }));
            match now {
                Some(now) => self.told.insert(key, now),
                None => self.told.remove(&key),
            };
        }
    }

    /// Tells the followers of each change what I wrote on it, where that or a place of it is another one than they were
    /// told.
    fn follow_up_threads(&mut self, outputs: &mut Vec<Output>) {
        for ((change, unread), told) in &mut self.told {
            let threads = self.drafts.threads(change, range_of(&told.files));
            if told.threads != threads {
                told.threads.clone_from(&threads);
                outputs.push(Output::PublishChange {
                    change: change.clone(),
                    unread: *unread,
                    update: ChangeUpdate::Threads(threads),
                });
            }
        }
    }

    /// The commits to count those of the head `head` of `change` from: my read mark and the commit of my last verdict. From
    /// the head itself there is nothing to count.
    fn commits_to_count_from(&self, change: &ChangeId, head: &CommitId) -> BTreeSet<CommitId> {
        let read = self.marks.get(change).and_then(ChangeMarks::read);
        let decided = self.drafts.last_verdict(change).map(|it| &it.head);
        let wanted = read.into_iter().chain(decided);
        wanted.filter(|it| *it != head).cloned().collect()
    }

    /// Those of them that the head is not counted from yet, and that nobody was asked for. They are noted as asked for.
    /// It notes that the clones are asked.
    fn count_from(&mut self, change: &ChangeId, head: &CommitId) -> BTreeSet<CommitId> {
        let wanted = self.commits_to_count_from(change, head);
        if wanted.is_empty() {
            return wanted;
        }
        let missing = self.not_counted_from(change, head);
        let from = self.counted.entry((change.clone(), head.clone()));
        let from = from.or_default();
        from.retain(|mark, _| wanted.contains(mark));
        from.extend(missing.iter().map(|mark| (mark.clone(), None)));
        missing
    }

    /// The same, without noting anything.
    fn not_counted_from(&self, change: &ChangeId, head: &CommitId) -> BTreeSet<CommitId> {
        let mut missing = self.commits_to_count_from(change, head);
        if let Some(from) = self.counted.get(&(change.clone(), head.clone())) {
            missing.retain(|mark| !from.contains_key(mark));
        }
        missing
    }

    /// Hands each forge the pull requests of the followed changes, when they are not the ones it was handed last.
    fn follow_up_looks(&mut self, outputs: &mut Vec<Output>) {
        let followed = self.followed();
        for host in self.known.keys() {
            // One that is off is handed nothing, so that it is asked for them once it is on again.
            let is_off = self.switched_off.contains_key(host);
            let looked_at: BTreeSet<PullRequestId> = followed
                .iter()
                .filter(|_| !is_off)
                .filter(|change| ForgeHost::of(&change.repository) == *host)
                .filter_map(|change| self.contents.get(change)?.summary.pull_request.as_ref())
                .map(PullRequestSummary::id)
                .collect();
            let held = self.looked_at.entry(host.clone()).or_default();
            if *held == looked_at {
                continue;
            }
            outputs.push(Output::LookAt {
                host: host.clone(),
                pull_requests: looked_at.iter().cloned().collect(),
            });
            *held = looked_at;
        }
    }

    /// The forge of `host` named what was merged from these branches, each with the commits that a merge is kept for
    /// however old it is. Says each merge that was not known.
    fn merged(
        &mut self,
        host: &ForgeHost,
        found: Vec<(MergedBranch, BTreeSet<CommitId>)>,
        outputs: &mut Vec<Output>,
    ) {
        for (branch, _) in &found {
            if let Some(open) = branch.unmerged.as_ref().filter(|it| it.is_open()) {
                self.seen_open.insert(PullRequestId {
                    repository: branch.change.repository.clone(),
                    number: open.number,
                });
            }
        }
        let mut learned = Vec::new();
        self.told_by(host, outputs, |known| {
            for (branch, commits) in found {
                let change = branch.change.clone();
                learned.push((change, known.found(branch, &commits)));
            }
        });
        for (change, learned) in learned {
            self.answered.insert(change.clone());
            if learned.unmerged_changed {
                let change = change.clone();
                outputs.push(Output::Emit(ReviewEvent::UnmergedChanged { change }));
            }
            outputs.extend(learned.merged.into_iter().map(|merged| {
                Output::Emit(ReviewEvent::PullRequestMerged {
                    known: self.count_merge_as_said(&change, &merged),
                    change: change.clone(),
                    pull_request: merged.number,
                    head: merged.head,
                    at: merged.at,
                })
            }));
            outputs.extend(learned.described.into_iter().map(|pull_request| {
                Output::Emit(ReviewEvent::MergeDescribed {
                    change: change.clone(),
                    pull_request,
                })
            }));
        }
    }

    /// Takes that `merged`, a pull request of `change` that was not known as merged, is said now, and returns whether it
    /// is news: it is no news the next time.
    fn count_merge_as_said(&mut self, change: &ChangeId, merged: &MergedPullRequest) -> KnownSince {
        let id = PullRequestId {
            repository: change.repository.clone(),
            number: merged.number,
        };
        let was_open = self.seen_open.remove(&id);
        let is_since_the_start = self.started.is_some_and(|started| merged.at >= started);
        let is_said_first = self.said_merged.insert(id);
        if is_said_first && (was_open || is_since_the_start) {
            KnownSince::ThisRun
        } else {
            KnownSince::BeforeTheStart
        }
    }

    /// Answers from what is known when that says that `commit` was merged, and asks the forge otherwise.
    ///
    /// Everyone who asks has a question of their own: an older one can have been answered before the merge that they
    /// ask about, and has used up a part of its time.
    fn asked_whether_merged(
        &mut self,
        id: Ticket,
        change: ChangeId,
        commit: CommitId,
        outputs: &mut Vec<Output>,
    ) {
        if let Some(merged) = self.changes().merged_at(&change, &commit) {
            let answer = MergedAt::Merged(merged.clone());
            outputs.push(Output::AnswerMergedAt { id, answer });
        } else if self.known.contains_key(&ForgeHost::of(&change.repository)) {
            let host = ForgeHost::of(&change.repository);
            self.ask_merged.insert(id, (change.clone(), commit));
            self.ask_merged_from(id, host, vec![change], outputs);
        } else {
            let answer = MergedAt::NoForge;
            outputs.push(Output::AnswerMergedAt { id, answer });
        }
    }

    /// Asks each forge of `branches` once about the ones that it has, for the one who asked under the number `id`: some
    /// of them in each question, so that one with no answer is one for its own branches alone.
    fn asked_to_check(&mut self, id: Ticket, branches: Vec<ChangeId>, outputs: &mut Vec<Output>) {
        let mut by_forge: BTreeMap<ForgeHost, BTreeSet<ChangeId>> = BTreeMap::new();
        for change in &branches {
            let host = ForgeHost::of(&change.repository);
            if self.known.contains_key(&host) {
                by_forge.entry(host).or_default().insert(change.clone());
            }
        }
        self.checks.insert(
            id,
            Check {
                branches,
                waits_for: by_forge.values().flatten().cloned().collect(),
                checked: BTreeMap::new(),
            },
        );
        for (host, branches) in by_forge {
            let branches: Vec<ChangeId> = branches.into_iter().collect();
            for asked in branches.chunks(ReviewConfig::CHECKED_AT_ONCE) {
                self.ask_merged_from(id, host.clone(), asked.to_vec(), outputs);
            }
        }
        self.answer_check(id, outputs);
    }

    /// Asks the forge of `host` what was merged from `branches`, for the one who asked under the number `id`.
    /// One that is switched off gives no answer.
    fn ask_merged_from(
        &mut self,
        id: Ticket,
        host: ForgeHost,
        branches: Vec<ChangeId>,
        outputs: &mut Vec<Output>,
    ) {
        if self.is_off(&host) {
            let answer = Err(FeedError::SwitchedOff);
            self.merged_from_answered(id, &host, branches, answer, outputs);
            return;
        }
        outputs.push(Output::AskMergedFrom { id, host, branches });
    }

    /// The forge of `repository`, when there is one and it is switched on.
    fn forge_to_ask(&self, repository: &Repository) -> Result<ForgeHost, ItemTextError> {
        let host = ForgeHost::of(repository);
        if !self.known.contains_key(&host) {
            let repository = repository.clone();
            return Err(ItemTextError::NoForge { repository });
        }
        if self.is_off(&host) {
            let error = FeedError::SwitchedOff;
            return Err(ItemTextError::NotAnswered { error });
        }
        Ok(host)
    }

    /// The open pull request of `change`, whose forge can be asked now.
    ///
    /// # Errors
    ///
    /// There is none, or its forge is not to be asked.
    fn to_merge(
        &self,
        change: &ChangeId,
        now: Timestamp,
    ) -> Result<&PullRequestSummary, CanMergeError> {
        if !self.contents.contains_key(change) {
            let change = change.clone();
            return Err(CanMergeError::UnknownChange { change });
        }
        let Some(open) = self.changes.pull_request(change) else {
            let change = change.clone();
            return Err(CanMergeError::NoPullRequest { change });
        };
        let host = ForgeHost::of(&change.repository);
        if self.is_off(&host) {
            let error = FeedError::SwitchedOff;
            return Err(CanMergeError::NotAnswered { error });
        }
        // Its feed may have been asked to wait, and so may a question about a merge.
        let of_feed = match self.known.get(&host).map(KnownPullRequests::status) {
            Some(SourceStatus::Old {
                error: FeedError::AskedToWait { until },
                ..
            }) => Some(*until).filter(|until| now < *until),
            Some(
                SourceStatus::Old { .. } | SourceStatus::Current { .. } | SourceStatus::Waiting,
            )
            | None => None,
        };
        match of_feed.max(self.merging.waits_until(&host, now)) {
            Some(until) => {
                let error = FeedError::AskedToWait { until };
                Err(CanMergeError::NotAnswered { error })
            }
            None => Ok(open),
        }
    }

    /// Asks the forge of `change` whether its pull request can be merged, for the one who asked under `id`.
    fn asked_whether_it_can_be_merged(
        &mut self,
        id: Ticket,
        change: ChangeId,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) -> Result<(), CanMergeError> {
        let pull_request = self.to_merge(&change, now)?.id();
        outputs.push(Output::AskMergeable {
            id,
            host: ForgeHost::of(&change.repository),
            pull_request,
        });
        self.merging.asked(id, change);
        Ok(())
    }

    /// Has the forge of `change` merge its pull request, for the one who asked under `id`.
    ///
    /// # Errors
    ///
    /// What is known already: there is nothing to merge, or not what I saw.
    fn asked_to_merge(
        &mut self,
        id: Ticket,
        change: ChangeId,
        what: MergeWhat,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) -> Result<(), MergeError> {
        let open = self.to_merge(&change, now).map_err(merging::not_asked)?;
        if open.head_commit != what.head {
            return Err(MergeError::AnotherHead {
                head: what.head,
                now: Some(open.head_commit.clone()),
            });
        }
        if open.base != what.base {
            return Err(MergeError::AnotherBase {
                base: what.base,
                now: open.base.clone(),
            });
        }
        let pull_request = open.id();
        if self.merging.is_on_its_way(&pull_request) {
            return Err(MergeError::OnItsWay);
        }
        outputs.push(Output::Merge {
            id,
            host: ForgeHost::of(&change.repository),
            pull_request: pull_request.clone(),
            what: what.clone(),
        });
        let merges = Merges {
            change,
            pull_request,
            what,
        };
        self.merging.sent(id, merges);
        Ok(())
    }

    /// The forge said whether a pull request can be merged. When it says something else of it than review knows, the feed
    /// asks: a merge of what I see now would be refused here until then.
    fn mergeable_answered(
        &mut self,
        id: Ticket,
        answer: Result<Mergeable, MergeableError>,
        outputs: &mut Vec<Output>,
    ) {
        let Some(change) = self.merging.answered(id) else {
            return;
        };
        let host = ForgeHost::of(&change.repository);
        let is_known = match &answer {
            Ok(said) => {
                let is_open = match said.stands {
                    MergeStands::Merged
                    | MergeStands::Stopped {
                        by: StopsMerge::Closed,
                    } => false,
                    MergeStands::Ready { .. } | MergeStands::Stopped { .. } => true,
                };
                let known = self.changes.pull_request(&change);
                known
                    .is_none_or(|it| is_open && it.head_commit == said.head && it.base == said.base)
            }
            Err(MergeableError::NoPullRequest) => false,
            Err(MergeableError::CannotMerge) => true,
            Err(MergeableError::NotAnswered { error }) => {
                self.merging.heard(&host, error);
                true
            }
        };
        let said = answer.map_err(|error| merging::not_said(change, error));
        let answer = Answer::CanMerge(said);
        outputs.push(Output::Answer { id, answer });
        if !is_known && !self.is_off(&host) {
            outputs.push(Output::AskNow { host });
        }
    }

    /// Whoever asked is told that it is not known. The pull request stays on its way: a second merge of it could overlap.
    fn merge_is_late(&mut self, id: Ticket, reason: String, outputs: &mut Vec<Output>) {
        let Some(change) = self.merging.is_late(id) else {
            return;
        };
        let answer = Answer::Merged(Err(MergeError::NotKnown { reason }));
        outputs.push(Output::Answer { id, answer });
        let host = ForgeHost::of(&change.repository);
        if !self.is_off(&host) {
            outputs.push(Output::AskNow { host });
        }
    }

    /// The forge merged, or did not. When what review knows of the pull request may be old now, the feed asks: that it is
    /// merged is said by the forge alone.
    fn merge_answered(&mut self, id: Ticket, answer: MergeEnded, outputs: &mut Vec<Output>) {
        let MergeEnded {
            came_to: answer,
            wait_until,
        } = answer;
        let Some(ended) = self.merging.ended(id) else {
            return;
        };
        let host = ForgeHost::of(match &ended {
            Ended::InTime(merges) => &merges.pull_request.repository,
            Ended::Late(pull_request) => &pull_request.repository,
        });
        if let Some(until) = wait_until {
            self.merging.wait_until(&host, until);
        }
        let is_old = match &answer {
            Ok(())
            | Err(
                NotMerged::NoPullRequest
                | NotMerged::MergedAlready { .. }
                | NotMerged::AnotherHead { .. }
                | NotMerged::AnotherBase { .. }
                | NotMerged::Stopped { .. }
                | NotMerged::OtherChecks { .. }
                | NotMerged::OtherReviews { .. }
                | NotMerged::Refused { .. }
                | NotMerged::NotKnown { .. },
            ) => true,
            Err(NotMerged::CannotMerge) => false,
            Err(NotMerged::NotAnswered { error }) => {
                self.merging.heard(&host, error);
                false
            }
        };
        match ended {
            Ended::InTime(Merges { change, what, .. }) => {
                let answer = answer.map_err(|error| merging::not_merged(change, what, error));
                let answer = Answer::Merged(answer);
                outputs.push(Output::Answer { id, answer });
            }
            // I have my answer.
            Ended::Late(_) => {}
        }
        if is_old && !self.is_off(&host) {
            outputs.push(Output::AskNow { host });
        }
    }

    /// Asks each forge of `repositories` what has `number` in those that it has, for the one who asked under `id`.
    /// One that is switched off is not asked.
    fn asked_to_look_up(
        &mut self,
        id: Ticket,
        number: ItemNumber,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
        outputs: &mut Vec<Output>,
    ) {
        let mut found = BTreeMap::new();
        let mut by_forge: BTreeMap<ForgeHost, Vec<Repository>> = BTreeMap::new();
        for repository in repositories {
            let host = ForgeHost::of(&repository);
            if !self.known.contains_key(&host) {
                found.insert(repository, LookedUp::NoForge);
            } else if ask != AskForge::Once && self.is_off(&host) {
                let error = FeedError::SwitchedOff;
                let known = self.known_item(&repository, number);
                found.insert(repository, known.unwrap_or(LookedUp::NotAnswered { error }));
            } else if ask == AskForge::Known {
                let known = self.known_item(&repository, number);
                found.insert(repository, known.unwrap_or(LookedUp::NotAsked));
            } else {
                by_forge.entry(host).or_default().push(repository);
            }
        }
        let look_up = LookUp {
            number,
            waits_for: by_forge.keys().cloned().collect(),
            found,
        };
        self.look_ups.insert(id, look_up);
        let asked = by_forge.into_iter();
        outputs.extend(asked.map(|(host, repositories)| Output::AskItems {
            id,
            host,
            number,
            repositories,
        }));
        self.answer_look_up(id, outputs);
    }

    /// What the forge of `host` answered, or what is known of the number when it gave no answer.
    fn items_answered(
        &mut self,
        id: Ticket,
        host: &ForgeHost,
        repositories: Vec<Repository>,
        answer: Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError>,
    ) {
        let Some(mut look_up) = self.look_ups.remove(&id) else {
            return;
        };
        if look_up.waits_for.remove(host) {
            for repository in repositories {
                let said = match &answer {
                    Ok(found) => match found.get(&repository) {
                        Some(Some(item)) => Ok(LookedUp::Item(item.clone())),
                        Some(None) => Ok(LookedUp::Nothing),
                        None => Err(LookedUp::NotShown),
                    },
                    Err(error) => Err(LookedUp::NotAnswered {
                        error: error.clone(),
                    }),
                };
                let found = said.unwrap_or_else(|nothing| {
                    let known = self.known_item(&repository, look_up.number);
                    known.unwrap_or(nothing)
                });
                look_up.found.insert(repository, found);
            }
        }
        self.look_ups.insert(id, look_up);
    }

    /// The open pull request `number` of `repository` as its forge last said it, which gives no answer now.
    fn known_item(&self, repository: &Repository, number: ItemNumber) -> Option<LookedUp> {
        let known = self.known.get(&ForgeHost::of(repository))?;
        let as_of = match known.status() {
            SourceStatus::Waiting => return None,
            SourceStatus::Current { at } => *at,
            SourceStatus::Old { since, .. } => *since,
        };
        let mut open = known.pull_requests();
        let summary =
            open.find(|it| it.repository == *repository && it.number.get() == number.get())?;
        let item = ForgeItem::of(number, summary);
        Some(LookedUp::KnownItem { item, as_of })
    }

    /// Answers the look up of the number `id` once no forge is waited for any more.
    fn answer_look_up(&mut self, id: Ticket, outputs: &mut Vec<Output>) {
        let is_done = |look_up: &LookUp| look_up.waits_for.is_empty();
        if self.look_ups.get(&id).is_some_and(is_done)
            && let Some(LookUp { found: answer, .. }) = self.look_ups.remove(&id)
        {
            outputs.push(Output::AnswerLookUp { id, answer });
        }
    }

    /// Asks each forge of `repositories` for the titles that have `words` in those that it has, for the one who asked
    /// under `id`. One that is switched off is not asked.
    fn asked_for_titles(
        &mut self,
        id: Ticket,
        words: TitleWords,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
        outputs: &mut Vec<Output>,
    ) {
        let mut silent = BTreeSet::new();
        let mut by_forge: BTreeMap<ForgeHost, Vec<Repository>> = BTreeMap::new();
        for repository in &repositories {
            let host = ForgeHost::of(repository);
            if !self.known.contains_key(&host) {
                continue;
            }
            if ask != AskForge::Once && self.is_off(&host) {
                silent.insert(host);
            } else if ask != AskForge::Known {
                by_forge.entry(host).or_default().push(repository.clone());
            }
        }
        let is_whole = ask != AskForge::Known && silent.is_empty();
        let search = TitleSearch {
            words: words.clone(),
            repositories,
            waits_for: by_forge.keys().cloned().collect(),
            silent,
            items: Vec::new(),
            extent: is_whole.then_some(Extent::Everything),
        };
        self.title_searches.insert(id, search);
        let asked = by_forge.into_iter();
        outputs.extend(asked.map(|(host, repositories)| Output::AskTitles {
            id,
            host,
            words: words.clone(),
            repositories,
        }));
        self.answer_titles(id, outputs);
    }

    /// What the forge of `host` found, or that it gave no answer.
    fn titles_answered(
        &mut self,
        id: Ticket,
        host: &ForgeHost,
        answer: Result<FoundTitles, FeedError>,
    ) {
        let Some(search) = self.title_searches.get_mut(&id) else {
            return;
        };
        if !search.waits_for.remove(host) {
            return;
        }
        match answer {
            Ok(FoundTitles { items, extent }) => {
                // A forge may match words in its own way, and find a title that lacks one.
                let (words, repositories) = (&search.words, &search.repositories);
                let is_meant = |it: &ForgeItem| {
                    repositories.contains(&it.repository) && words.are_in(&it.title)
                };
                search.items.extend(items.into_iter().filter(is_meant));
                if extent == Extent::Newest && search.extent.is_some() {
                    search.extent = Some(Extent::Newest);
                }
            }
            Err(_) => {
                search.silent.insert(host.clone());
                search.extent = None;
            }
        }
    }

    /// Answers the search of the number `id` once no forge is waited for any more: what the forges found, and then the
    /// open pull requests that are known and that they did not name.
    fn answer_titles(&mut self, id: Ticket, outputs: &mut Vec<Output>) {
        let is_done = |search: &TitleSearch| search.waits_for.is_empty();
        if !self.title_searches.get(&id).is_some_and(is_done) {
            return;
        }
        let Some(search) = self.title_searches.remove(&id) else {
            return;
        };
        let mut items: Vec<(ForgeItem, Option<Timestamp>)> =
            search.items.into_iter().map(|item| (item, None)).collect();
        for (host, known) in &self.known {
            let as_of = match known.status() {
                SourceStatus::Waiting => continue,
                SourceStatus::Current { at } => search.silent.contains(host).then_some(*at),
                SourceStatus::Old { since, .. } => Some(*since),
            };
            for summary in known.pull_requests() {
                let is_meant = search.repositories.contains(&summary.repository)
                    && search.words.are_in(&summary.title);
                let Ok(number) = ItemNumber::new(summary.number.get()) else {
                    continue;
                };
                let is_named = items
                    .iter()
                    .any(|(it, _)| it.repository == summary.repository && it.number == number);
                if is_meant && !is_named {
                    items.push((ForgeItem::of(number, summary), as_of));
                }
            }
        }
        let extent = search.extent;
        let answer = TitlesKnown { items, extent };
        outputs.push(Output::AnswerTitles { id, answer });
    }

    /// Answers the check of the number `id` once no branch is waited for any more.
    fn answer_check(&mut self, id: Ticket, outputs: &mut Vec<Output>) {
        if !self
            .checks
            .get(&id)
            .is_some_and(|check| check.waits_for.is_empty())
        {
            return;
        }
        let Some(Check {
            branches, checked, ..
        }) = self.checks.remove(&id)
        else {
            return;
        };
        let checked = branches
            .into_iter()
            .map(|change| CheckedBranch {
                pull_request: checked
                    .get(&change)
                    .cloned()
                    .unwrap_or(CheckedPullRequest::NoForge),
                change,
            })
            .collect();
        outputs.push(Output::Answer {
            id,
            answer: Answer::PullRequestsChecked(checked),
        });
    }

    /// Keeps what the forge of `host` said was merged from `branches`, whether a checkout is known to have one or not,
    /// and answers the one whose question it was, and everyone else who asked about a commit that is known to be
    /// merged now: a merge is never taken back. What is kept is saved before anyone is answered.
    fn merged_from_answered(
        &mut self,
        id: Ticket,
        host: &ForgeHost,
        branches: Vec<ChangeId>,
        answer: Result<Vec<MergedBranch>, FeedError>,
        outputs: &mut Vec<Output>,
    ) {
        // What each branch that the forge did not answer for is told.
        let not_answered: BTreeMap<ChangeId, FeedError> = match answer {
            Ok(found) => {
                let named: BTreeSet<ChangeId> = found.iter().map(|it| it.change.clone()).collect();
                let checked_out = self.checked_out_at();
                let found = found
                    .into_iter()
                    .map(|branch| {
                        let mut commits =
                            checked_out.get(&branch.change).cloned().unwrap_or_default();
                        commits.extend(
                            self.ask_merged
                                .values()
                                .filter(|(asked, _)| *asked == branch.change)
                                .map(|(_, commit)| commit.clone()),
                        );
                        (branch, commits)
                    })
                    .collect();
                self.merged(host, found, outputs);
                let unnamed = branches.iter().filter(|change| !named.contains(*change));
                unnamed
                    .map(|change| {
                        let reason = format!("it said nothing of {}", change.repository);
                        (change.clone(), FeedError::Unreachable { reason })
                    })
                    .collect()
            }
            Err(error) => branches
                .iter()
                .map(|change| (change.clone(), error.clone()))
                .collect(),
        };
        self.answer_whether_merged(id, &branches, &not_answered, outputs);
        if let Some(check) = self.checks.get_mut(&id) {
            for change in branches {
                if !check.waits_for.remove(&change) {
                    continue;
                }
                let known = self.known.get(host).and_then(|it| it.merged_from(&change));
                let pull_request = match (not_answered.get(&change), known) {
                    (Some(error), _) => CheckedPullRequest::NotAnswered {
                        error: error.clone(),
                    },
                    (None, Some(branch)) => CheckedPullRequest::of(branch),
                    (None, None) => CheckedPullRequest::NoPullRequest,
                };
                check.checked.insert(change, pull_request);
            }
        }
        self.answer_check(id, outputs);
    }

    /// Answers everyone who asked about a commit of `branches` that is known to be merged now, and the one whose
    /// question `id` was, whatever is known.
    fn answer_whether_merged(
        &mut self,
        id: Ticket,
        branches: &[ChangeId],
        not_answered: &BTreeMap<ChangeId, FeedError>,
        outputs: &mut Vec<Output>,
    ) {
        let answers: Vec<(Ticket, MergedAt)> = self
            .ask_merged
            .iter()
            .filter(|(_, (asked, _))| branches.contains(asked))
            .filter_map(|(waiting, (asked, commit))| {
                if let Some(merged) = self.changes().merged_at(asked, commit) {
                    return Some((*waiting, MergedAt::Merged(merged.clone())));
                }
                let without_a_merge = match not_answered.get(asked) {
                    Some(error) => MergedAt::NotAnswered {
                        error: error.clone(),
                    },
                    None => MergedAt::NotMerged,
                };
                (*waiting == id).then_some((id, without_a_merge))
            })
            .collect();
        for (id, answer) in answers {
            self.ask_merged.remove(&id);
            outputs.push(Output::AnswerMergedAt { id, answer });
        }
    }

    /// Every branch that a checkout has, with the commits that its checkouts are at, as far as their sources know.
    fn checked_out_at(&self) -> BTreeMap<ChangeId, BTreeSet<CommitId>> {
        let mut checked_out: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for branch in self.stated.values().flat_map(StatedBranches::iter) {
            let commits = checked_out.entry(branch.change.clone()).or_default();
            commits.extend(branch.head.as_ref().map(|head| head.commit.clone()));
        }
        checked_out
    }

    /// Every branch that a checkout has.
    fn checked_out(&self) -> BTreeSet<ChangeId> {
        self.stated
            .values()
            .flat_map(StatedBranches::iter)
            .map(|branch| branch.change.clone())
            .collect()
    }

    /// Lets go of what was merged from branches that no checkout has for long enough, and hands each forge the
    /// branches to look for merges of, when they are not the ones it was handed last.
    ///
    /// A branch is looked for until its forge answered in this run, a pull request is known that was merged at the
    /// commit it is at, and none of it is open. One that several checkouts have is looked for until that holds for each
    /// of them. So one whose merge was kept from before is looked for once more, whatever was kept of it.
    fn follow_up_merges(&mut self, now: Timestamp, outputs: &mut Vec<Output>) {
        if self.stated.is_empty() {
            // No source of checkouts said anything yet, so nothing is known to be gone.
            return;
        }
        let checked_out = self.checked_out();
        self.answered.retain(|change| checked_out.contains(change));
        let keep = chrono::TimeDelta::days(ReviewConfig::KEEP_MERGES_DAYS);
        for known in self.known.values_mut() {
            let before = known.clone();
            known.follow_checkouts(&checked_out, keep, now);
            if *known != before {
                outputs.push(Output::SaveKnownPullRequests(known.clone()));
            }
        }
        for (host, known) in &self.known {
            let looked_for: BTreeSet<ChangeId> = self
                .stated
                .values()
                .flat_map(StatedBranches::iter)
                .filter(|branch| ForgeHost::of(&branch.change.repository) == *host)
                .filter(|branch| {
                    let of_branch = known.merged_from(&branch.change);
                    let is_settled =
                        of_branch
                            .zip(branch.head.as_ref())
                            .is_some_and(|(merged, local)| {
                                merged.at(&local.commit).is_some()
                                    && !merged.unmerged.as_ref().is_some_and(Unmerged::is_open)
                            });
                    !is_settled || !self.answered.contains(&branch.change)
                })
                .map(|branch| branch.change.clone())
                .collect();
            let held = self.looked_for.entry(host.clone()).or_default();
            if *held == looked_for {
                continue;
            }
            outputs.push(Output::LookForMerges {
                host: host.clone(),
                branches: looked_for.iter().cloned().collect(),
            });
            *held = looked_for;
        }
    }

    /// What each known change is now, with no head that counts, so with no read state, and without what its forge says in full.
    fn contents(&self) -> BTreeMap<ChangeId, ChangeContent> {
        self.changes
            .iter()
            .map(|(change, known)| {
                let host = ForgeHost::of(&change.repository);
                let forge = self
                    .known
                    .get(&host)
                    .map(|known| self.forge_source(&host, known));
                let heads = ChangeHeads {
                    local: known.local.as_ref().map(|local| HeadAt {
                        commit: local.commit.clone(),
                        at: local.at,
                    }),
                    pushed: known.pull_request.as_ref().map(|pull_request| HeadAt {
                        commit: pull_request.head_commit.clone(),
                        at: pull_request.updated_at,
                    }),
                };
                let (stack, stack_changes) = self.changes.stack(change).unzip();
                let summary = ChangeSummary {
                    base: known.base.clone(),
                    pull_request: known.pull_request.clone(),
                    stack,
                    stack_changes: stack_changes.unwrap_or_default(),
                    forge,
                };
                let content = ChangeContent {
                    summary,
                    on_forge: None,
                    heads,
                    state: None,
                    // They depend on the head that somebody follows with.
                    files: ChangeFiles::default(),
                    fetched_at: None,
                    marks: FileMarks::default(),
                    // It is worked out for those that somebody follows alone.
                    last_verdict: None,
                    threads: ChangeThreads::Loading,
                };
                (change.clone(), content)
            })
            .collect()
    }

    /// The forge of `host` as a source, with what it is called and how current it is.
    fn forge_source(&self, host: &ForgeHost, known: &KnownPullRequests) -> Source {
        Source {
            id: SourceId::new(host.as_str()),
            title: self.config.forges.get(host).cloned().unwrap_or_default(),
            kind: SourceKind::Forge,
            status: self.status(host, known),
        }
    }
}

/// The head that review's clones are asked for of `change`: the one of its pull request, with where git finds it
/// and the branch it merges into. `None` for a change with no pull request.
fn pushed_head_to_fetch(change: &ChangeId, summary: &ChangeSummary) -> Option<HeadToFetch> {
    let pull_request = summary.pull_request.as_ref()?;
    Some(HeadToFetch {
        repository: change.repository.clone(),
        source: pull_request.fetch.clone(),
        which: ChangeHead::Pushed,
        head: pull_request.head_commit.clone(),
        base: pull_request.base.clone(),
    })
}

/// The local head of `change`, which is in the git directory of its checkout, as something to fetch. `None` when it is
/// compared with no branch: git fetches a head with the branch it is compared with.
fn local_head_to_fetch(
    change: &ChangeId,
    known: &Known,
    summary: &ChangeSummary,
) -> Option<HeadToFetch> {
    let local = known.local.as_ref()?;
    Some(HeadToFetch {
        repository: change.repository.clone(),
        source: local.source.clone(),
        which: ChangeHead::Local,
        head: local.commit.clone(),
        base: summary.base.clone()?,
    })
}

/// Of which commits `files` are, once they are there.
fn range_of(files: &ChangeFiles) -> Option<&CommitRange> {
    files.ready().map(|files| &files.range)
}

fn id_of(pull_request: &PullRequestSummary) -> PullRequestId {
    PullRequestId {
        repository: pull_request.repository.clone(),
        number: pull_request.number,
    }
}

/// What happened to the change `id`, which `was` known, and is `now`. A pull request that came is `known` since then.
///
/// `ended` has the heads whose checks had ended before.
fn what_changed(
    id: &ChangeId,
    was: &Known,
    now: &Known,
    ended: &BTreeMap<PullRequestId, CommitId>,
    known: KnownSince,
) -> Vec<ReviewEvent> {
    let mut events = Vec::new();
    let was_local = was.local.as_ref().map(|was| &was.commit);
    if let Some(local) = &now.local
        && was_local != Some(&local.commit)
    {
        events.push(ReviewEvent::ChangeMoved {
            change: id.clone(),
            head: ChangeHead::Local,
            from: was_local.cloned(),
            commit: local.commit.clone(),
            at: local.at,
        });
    }
    if let (Some(was), Some(now)) = (&was.pull_request, &now.pull_request)
        && was.head_commit != now.head_commit
    {
        events.push(ReviewEvent::ChangeMoved {
            change: id.clone(),
            head: ChangeHead::Pushed,
            from: Some(was.head_commit.clone()),
            commit: now.head_commit.clone(),
            at: now.updated_at,
        });
    }
    events.extend(pull_requests_changed(id, was, now, ended, known));
    if was.base != now.base {
        events.push(ReviewEvent::BaseChanged {
            change: id.clone(),
            base: now.base.clone(),
        });
    }
    events
}

/// What became of each open pull request of `change`, by its number. One that came is `known` since then.
fn pull_requests_changed(
    change: &ChangeId,
    was: &Known,
    now: &Known,
    ended: &BTreeMap<PullRequestId, CommitId>,
    known: KnownSince,
) -> Vec<ReviewEvent> {
    let by_number = |it: &Known| -> BTreeMap<PullRequestNumber, PullRequestSummary> {
        it.open().map(|it| (it.number, it.clone())).collect()
    };
    let (was, now) = (by_number(was), by_number(now));
    let numbers: BTreeSet<PullRequestNumber> = was.keys().chain(now.keys()).copied().collect();
    let changed = numbers.into_iter().filter_map(|number| {
        let now = now.get(&number);
        Some(ReviewEvent::PullRequestChanged {
            change: change.clone(),
            news: became(number, was.get(&number), now, ended, known)?,
            at: now.map(|it| it.updated_at),
        })
    });
    changed.collect()
}

/// Notes in `ended` which of `pull_requests`, as their forge last said them, have checks that ended. Those that it did not
/// say stay as they were.
fn note_ended<'a>(
    ended: &mut BTreeMap<PullRequestId, CommitId>,
    pull_requests: impl Iterator<Item = &'a PullRequestSummary>,
) {
    for pull_request in pull_requests {
        let id = id_of(pull_request);
        match pull_request.checks {
            Checks::NotSaid => {}
            said if said.ended().is_some() => {
                ended.insert(id, pull_request.head_commit.clone());
            }
            Checks::Counted(_) => {
                ended.remove(&id);
            }
        }
    }
}

/// What became of the pull request `number`, if anything.
fn became(
    number: PullRequestNumber,
    was: Option<&PullRequestSummary>,
    now: Option<&PullRequestSummary>,
    ended: &BTreeMap<PullRequestId, CommitId>,
    known: KnownSince,
) -> Option<PullRequestNews> {
    match (was, now) {
        (None, None) => None,
        (None, Some(_)) => Some(PullRequestNews::Came { number, known }),
        (Some(_), None) => Some(PullRequestNews::Went { number }),
        (Some(was), Some(now)) if was == now => None,
        (Some(_), Some(now)) => {
            let had_ended = ended.get(&id_of(now)) == Some(&now.head_commit);
            Some(match now.checks.ended() {
                Some(checks) if !had_ended => PullRequestNews::ChecksEnded { number, checks },
                _ => PullRequestNews::Edited { number },
            })
        }
    }
}

/// What a draft on `change` needs to know of it.
fn about<'a>(
    config: &ReviewConfig,
    contents: &'a BTreeMap<ChangeId, ChangeContent>,
    files: &'a HeldFiles,
    followed_last: &BTreeMap<ChangeId, ChangeHead>,
    change: &ChangeId,
) -> About<'a> {
    let content = contents.get(change);
    let head = content.map_or(ChangeHead::Pushed, |content| {
        written_on(content, followed_last.get(change))
    });
    let files = files.get(&(change.clone(), head));
    let files = files.filter(|_| content.is_some()).map(|held| &held.files);
    let other_head = content.and_then(|content| content.heads.get(head.other()));
    let pull_request = content.and_then(|it| it.summary.pull_request.as_ref());
    let name = change.repository.name();
    About {
        change: match content {
            Some(_) => KnownChange::Known,
            None => KnownChange::Unknown,
        },
        head,
        other_head: other_head.map(|head| &head.commit),
        files: files.and_then(ChangeFiles::ready),
        without_files: match files {
            Some(ChangeFiles::Fetching { head }) => WithoutFiles::Waits { head },
            Some(ChangeFiles::TooLarge { head }) => WithoutFiles::TooLarge { head },
            Some(
                ChangeFiles::NoPullRequest
                | ChangeFiles::NoBase { .. }
                | ChangeFiles::Ready(_)
                | ChangeFiles::Unavailable { .. },
            )
            | None => WithoutFiles::Refused,
        },
        title: match pull_request {
            Some(pull_request) => format!("{name}{}", pull_request.number),
            None => format!("{name}, branch {}", change.branch),
        },
        longest_message: config.longest_message,
        largest_diff: config.largest_diff,
    }
}
