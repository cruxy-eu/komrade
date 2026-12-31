//! My drafts: the review log of each change, with where its threads sit in the files that the change has now.

mod finishing;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use komrade_kernel::{Address, Repository, RequestId};
use komrade_review_diff::{Anchor, AnchorError, FileSides, FileStatus, Patch, Sided, Span};

use crate::change::ChangeId;
use crate::commits::{CommitRange, PatchUpTo};
use crate::content::{ChangeThreads, ThreadNow};
use crate::contracts::ReadError;
use crate::event::{ChangeHead, ReviewEvent};
use crate::files::{ChangedFile, FilesAtHead};
use crate::gone::{Gone, Keeping};
use crate::request::Ticket;
use crate::review::Output;
use crate::review_log::{
    Caller, Changed, CommentError, CommentId, DiffAtHead, EndError, FileHash, FinishError,
    FinishedReview, LastVerdict, NamedThread, NewComment, OnThePlace, PlacedAt, Places, ReviewId,
    ReviewLog, ReviewText, Sending, SendingEnded, Sits, TakeError, Thread, ThreadId, ToSend,
    Verdict,
};
use crate::stamp::{Says, Words};
use crate::vocabulary::{CommitId, DiffState, Timestamp};
use crate::whole_file::FileAtHead;

use self::finishing::DiffToKeep;

/// What someone does with my draft on a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftRequest {
    /// Say something on a place of the file at `path`, as the change has it at `head`: what I had on the screen.
    AddComment {
        path: String,
        place: Sided<Span>,
        head: CommitId,
        says: Says,
        saw: OnThePlace,
    },
    ChangeComment {
        comment: CommentId,
        says: Says,
        /// What it said when I saw it.
        saw: Says,
    },
    DeleteComment {
        comment: CommentId,
        saw: Says,
    },
    /// Put back a thread that went, as it was.
    RestoreComment {
        thread: Box<Thread>,
        saw: OnThePlace,
    },
    /// Say `words` under the comment of a thread that was sent.
    Reply {
        thread: NamedThread,
        by: Caller,
        words: Words,
    },
    ResolveThread {
        thread: NamedThread,
        by: Caller,
    },
    /// Ask again for what the comment of a resolved thread asked for.
    AskAgain {
        thread: ThreadId,
        saw: OnThePlace,
    },
    /// Put what was not sent on its way to `to`, under `request`. Without one, only say what is on its way already.
    TakeCommentsToSend {
        request: RequestId,
        to: Option<Address>,
    },
    EndSending {
        request: RequestId,
        how: SendingEnded,
    },
    /// Read a finished review, or the draft without one, as text.
    ReadAsText {
        review: Option<ReviewId>,
    },
    /// Finish the draft as a review made on `on`: the commits I had on the screen, which the change may have left since. The
    /// same `request` finishes one review, however often it is asked.
    Finish {
        request: RequestId,
        verdict: Verdict,
        words: Option<Words>,
        on: CommitRange,
    },
}

/// How a request stands to one of a session that comes after it, while a review waits for its diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Passes {
    /// It is of a session, and goes ahead.
    AheadOfAReview,
    /// It is about what no session was sent, or changes nothing.
    NothingToWaitFor,
    /// A session may answer to it, or it is about a thread that one has.
    Never,
}

impl DraftRequest {
    fn passes(&self) -> Passes {
        match self {
            Self::Reply { by, .. } | Self::ResolveThread { by, .. } => match by {
                Caller::Session { .. } => Passes::AheadOfAReview,
                Caller::Me => Passes::Never,
            },
            Self::AddComment { .. }
            | Self::ChangeComment { .. }
            | Self::DeleteComment { .. }
            | Self::RestoreComment { .. }
            | Self::ReadAsText { .. }
            | Self::Finish { .. } => Passes::NothingToWaitFor,
            Self::AskAgain { .. } | Self::TakeCommentsToSend { .. } | Self::EndSending { .. } => {
                Passes::Never
            }
        }
    }
}

/// What became of a [`DraftRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftAnswer {
    Changed(Box<Changed>),
    Deleted(Box<Thread>),
    Resolved(Box<Thread>),
    /// What is on its way now.
    Taken {
        sending: Sending,
        /// How many comments had no room in the message, and wait for the next one.
        left: usize,
    },
    /// The threads that were on their way.
    Ended(Vec<Thread>),
    Finished(Box<FinishedReview>),
    AsText(ReviewText),
}

/// Why nothing was done with my draft.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DraftError {
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
    /// What is kept stays as it is.
    #[error("what I wrote about `{change}` could not be read where it is kept")]
    NotLoaded { change: ChangeId },
    /// Nothing was done: what is kept is as it was.
    #[error("what I did on `{change}` could not be kept, so it was not done")]
    NotSaved { change: ChangeId },
    #[error("review does not hold the files of `{change}` now")]
    NoFiles { change: ChangeId },
    #[error("the change is at `{now}` now, and not at `{head}` any more")]
    AnotherHead { head: CommitId, now: CommitId },
    /// Two clients look at one head each.
    #[error(
        "what is written now is about the head at `{now}`, and `{head}` is the other head of the change"
    )]
    OtherHead { head: CommitId, now: CommitId },
    #[error("the change has no file `{path}`")]
    NoSuchFile { path: String },
    #[error("`{path}` could not be read as text")]
    FileNotRead { path: String },
    #[error("{error}")]
    NoPlace { error: AnchorError },
    #[error("{error}")]
    Comment { error: CommentError },
    #[error("{error}")]
    NotTaken { error: TakeError },
    #[error("{error}")]
    NotEnded { error: EndError },
    #[error("{error}")]
    NotFinished { error: FinishError },
    #[error("there is no review {} on this change", review.0)]
    NoSuchReview { review: ReviewId },
    #[error("nothing was written since the last review")]
    NothingWritten,
    #[error("the diff that the review is made on, up to `{head}`, could not be read: {error}")]
    DiffNotRead { head: CommitId, error: ReadError },
    /// Nothing was finished: the draft is as it was.
    #[error(
        "the diff that the review is made on could not be kept, so the review was not finished"
    )]
    DiffNotSaved,
}

/// A file of a change on one of its sides.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileOf {
    /// At the commit that the head is compared with.
    Base {
        path: String,
    },
    Head {
        path: String,
    },
}

/// What the clones read of files: none when there is no file at its path.
pub type FilesRead = BTreeMap<FileOf, Result<Option<FileAtHead>, ReadError>>;

/// What becomes of a request that needs the files of a change while review holds none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WithoutFiles<'a> {
    /// Those of this head were asked for: it waits.
    Waits {
        head: &'a CommitId,
    },
    /// The diff of this head is too large to show, for as long as the change is at it. What needs a place in it is refused.
    TooLarge {
        head: &'a CommitId,
    },
    Refused,
}

/// Whether review knows a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KnownChange {
    Known,
    /// It is gone, or never was: only a log that is kept is one of a change.
    Unknown,
}

/// What review knows of a change where its draft is about it.
pub(crate) struct About<'a> {
    pub(crate) change: KnownChange,
    /// The head that what I write is about.
    pub(crate) head: ChangeHead,
    /// The commit of the other one, when the change has both.
    pub(crate) other_head: Option<&'a CommitId>,
    /// The files that review holds at that head.
    pub(crate) files: Option<&'a Arc<FilesAtHead>>,
    /// Whether they come, while it holds none.
    pub(crate) without_files: WithoutFiles<'a>,
    /// What the change is called where an agent reads it.
    pub(crate) title: String,
    pub(crate) longest_message: usize,
    pub(crate) largest_diff: usize,
}

impl About<'_> {
    /// The commit that the change is at, when review holds its files, waits for them, or knows that its diff is too large.
    fn now_at(&self) -> Option<&CommitId> {
        match (self.files, self.without_files) {
            (Some(files), _) => Some(&files.range.head),
            (None, WithoutFiles::Waits { head } | WithoutFiles::TooLarge { head }) => Some(head),
            (None, WithoutFiles::Refused) => None,
        }
    }

    /// Which head the threads are placed at.
    fn placed_at(&self) -> PlacedAt {
        let commit = self.files.map(|files| &files.range.head);
        match commit.is_some() && commit == self.other_head {
            true => PlacedAt::BothHeads,
            false => PlacedAt::Head(self.head),
        }
    }
}

/// The review log of each change that review looked for.
#[derive(Debug, Clone, Default)]
pub(crate) struct Drafts {
    held: BTreeMap<ChangeId, Held>,
    /// Since when the change of each log that is kept is gone, while it is. Also of those that are not held.
    kept: BTreeMap<ChangeId, Option<Timestamp>>,
    /// How many threads of a change wait for me, as was last said. Changes with none are not in it.
    answered: BTreeMap<ChangeId, usize>,
    /// My last verdict on each change that has one, as was last said.
    verdicts: BTreeMap<ChangeId, LastVerdict>,
    listing: Listing,
    listed: Listed,
    /// The diffs that the logs name, while the store is asked which it keeps.
    named_diffs: Option<BTreeSet<DiffState>>,
}

/// What the store said of the logs that it keeps.
#[derive(Debug, Clone, Default)]
enum Listed {
    #[default]
    Not,
    Logs {
        /// The heads that the reviews of each change need, as they were listed.
        heads: BTreeMap<ChangeId, BTreeSet<CommitId>>,
        /// The changes whose log could not be read.
        but: BTreeSet<ChangeId>,
        /// How many logs there are besides, of which not even the change is known.
        nameless: usize,
    },
}

/// Whether the store said which logs it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Listing {
    /// It did, or was asked.
    #[default]
    Asked,
    /// It could not, so the threads that wait in logs nobody opened are not known.
    Failed,
}

/// A review log that is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptReviewLog {
    pub change: ChangeId,
    /// Since when its change is gone, while it is.
    pub gone_since: Option<Timestamp>,
}

/// A review log that the store lists, without loading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedReviewLog {
    pub log: KeptReviewLog,
    /// None of a log that cannot be read.
    pub says: Option<ReviewLogSummary>,
}

/// What a review log says, as far as review has to know it before anybody looks at the change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReviewLogSummary {
    /// How many of its threads [wait for me](ReviewLog::answered_threads).
    pub answered: usize,
    /// The diffs that its reviews name.
    pub diffs: BTreeSet<DiffState>,
    pub last_review: Option<ReviewId>,
    /// The heads of its reviews whose diff was [too large](ReviewLog::heads_without_diff) to keep.
    pub heads: BTreeSet<CommitId>,
    pub last_verdict: Option<LastVerdict>,
}

impl ReviewLogSummary {
    pub fn of(log: &ReviewLog) -> Self {
        Self {
            answered: log.answered_threads(),
            diffs: log.diffs().cloned().collect(),
            last_review: log.last_review().map(|it| it.id),
            heads: log.heads_without_diff().cloned().collect(),
            last_verdict: log.last_verdict(),
        }
    }
}

/// What a [`ReviewStore`](crate::ReviewStore) lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListedReviewLogs {
    pub logs: Vec<ListedReviewLog>,
    /// How many are kept besides, of which not even the change can be read. What they name is not known.
    pub nameless: usize,
}

#[derive(Debug, Clone)]
enum Held {
    /// The store was asked for it, and what came meanwhile waits.
    Loading {
        waiting: Vec<(Ticket, DraftRequest)>,
    },
    /// It could not be loaded. It is asked for again when somebody wants something of it, and nothing is written over
    /// what is kept.
    NotLoaded,
    Loaded(Box<Draft>),
}

#[derive(Debug, Clone)]
struct Draft {
    log: ReviewLog,
    placing: Placing,
    /// What was asked and has no answer yet, in that order. None goes before another, so each finds what the ones
    /// before it left.
    queue: VecDeque<(Ticket, DraftRequest)>,
    /// What the first of them waits for.
    reading: Option<(CommitRange, BTreeSet<FileOf>)>,
    /// The diff of the review that the first of them finishes.
    diff: Option<DiffToKeep>,
    /// What is being saved. Nothing else is done until it is known whether it was.
    saving: Option<Saving>,
}

#[derive(Debug, Clone)]
struct Saving {
    /// What is kept, and where its threads sit.
    before: ReviewLog,
    places: Places,
    /// The range that they sit in.
    placed_in: Option<CommitRange>,
    then: ThenAnswer,
}

/// Who hears that a log was saved.
#[derive(Debug, Clone)]
enum ThenAnswer {
    Nobody,
    One(Ticket, Result<DraftAnswer, DraftError>),
}

/// Where the threads of a draft sit in the files of one range, as far as those were read. A place in the files of
/// another head decides nothing, so none of them is here.
#[derive(Debug, Clone, Default)]
struct Placing {
    /// Which files that are: the ones that review holds.
    range: Option<CommitRange>,
    places: Places,
    /// Which head the files were of when the threads were last settled in them.
    settled_at: Option<PlacedAt>,
    /// The threads whose files were asked for.
    asked: BTreeSet<ThreadId>,
    /// The threads whose files could not be read.
    not_read: BTreeSet<ThreadId>,
}

/// Whether threads got a place that had none.
enum Newly {
    Placed,
    NonePlaced,
}

impl Placing {
    /// Whether nothing more is to come of `thread`.
    fn is_done(&self, thread: ThreadId) -> bool {
        self.places.contains_key(&thread) || self.not_read.contains(&thread)
    }

    /// Has what could not be read asked for once more.
    fn try_again(&mut self) {
        for thread in std::mem::take(&mut self.not_read) {
            self.asked.remove(&thread);
        }
    }

    /// Notes where those of `threads` sit in the change of `patch` whose files are all in `read`.
    fn place<'a>(
        &mut self,
        threads: impl Iterator<Item = &'a Thread>,
        patch: &Patch,
        read: &FilesRead,
    ) -> Newly {
        let mut placed = Newly::NonePlaced;
        for thread in threads {
            if self.places.contains_key(&thread.id) {
                continue;
            }
            let mut files = files_at(paths_of(&thread.anchor, patch));
            if !files.all(|file| read.contains_key(&file)) {
                // It was not asked for with these.
                continue;
            }
            match sits_in(&thread.anchor, thread.written_in, patch, read) {
                Some(sits) => {
                    self.not_read.remove(&thread.id);
                    self.places.insert(thread.id, sits);
                    placed = Newly::Placed;
                }
                None => {
                    self.not_read.insert(thread.id);
                }
            }
        }
        placed
    }
}

impl Drafts {
    /// What is held of `change`: its log, and where its threads sit.
    pub(crate) fn get(&self, change: &ChangeId) -> Option<(&ReviewLog, &Places)> {
        match self.held.get(change)? {
            // What is being saved is not said to be there.
            Held::Loaded(draft) => Some(match &draft.saving {
                Some(saving) => (&saving.before, &saving.places),
                None => (&draft.log, &draft.placing.places),
            }),
            Held::Loading { .. } | Held::NotLoaded => None,
        }
    }

    /// The threads of `change` for whoever looks at its files at `range`. A thread has a place for them alone: what sits in
    /// the files of the other head of the change is nowhere in these.
    pub(crate) fn threads(&self, change: &ChangeId, range: Option<&CommitRange>) -> ChangeThreads {
        if let Some(Held::NotLoaded) = self.held.get(change) {
            return ChangeThreads::NotRead;
        }
        let Some((log, places)) = self.get(change) else {
            return ChangeThreads::Loading;
        };
        let placed_in = match self.held.get(change) {
            Some(Held::Loaded(draft)) => match &draft.saving {
                Some(saving) => saving.placed_in.as_ref(),
                None => draft.placing.range.as_ref(),
            },
            Some(Held::Loading { .. } | Held::NotLoaded) | None => None,
        };
        let threads = log.threads().map(|thread| ThreadNow {
            thread: thread.clone(),
            stands: log.stands(thread),
            reply_waits: log.reply_waits(thread),
            sits: places
                .get(&thread.id)
                .filter(|_| placed_in == range)
                .cloned(),
        });
        ChangeThreads::Ready(threads.collect())
    }

    /// The store said which logs it keeps. `owes` says whether the seen mark of the last review of a change is still to be
    /// set, and the log is loaded for that.
    pub(crate) fn listed(
        &mut self,
        listed: ListedReviewLogs,
        owes: impl Fn(&ChangeId, ReviewId) -> bool,
        outputs: &mut Vec<Output>,
    ) {
        let (mut heads, mut but) = (BTreeMap::new(), BTreeSet::new());
        let nameless = listed.nameless;
        // One that cannot be read may name any diff.
        let mut named = (listed.nameless == 0).then(BTreeSet::new);
        for ListedReviewLog { log, says } in listed.logs {
            let is_newer_here = self.get(&log.change).is_some();
            let Some(says) = says else {
                named = None;
                but.insert(log.change.clone());
                self.kept.entry(log.change).or_insert(log.gone_since);
                continue;
            };
            if let Some(named) = &mut named {
                named.extend(says.diffs);
            }
            if !is_newer_here {
                self.now_answered(&log.change, says.answered, outputs);
                self.now_decided(&log.change, says.last_verdict, outputs);
            }
            if !says.heads.is_empty() {
                heads.insert(log.change.clone(), says.heads);
            }
            let owed = says.last_review.is_some_and(|last| owes(&log.change, last));
            if owed && !self.held.contains_key(&log.change) {
                self.load(&log.change, Vec::new(), outputs);
            }
            self.kept.entry(log.change).or_insert(log.gone_since);
        }
        if named.is_some() {
            outputs.push(Output::ListDiffs);
        }
        self.named_diffs = named;
        self.listed = Listed::Logs {
            heads,
            but,
            nameless,
        };
    }

    /// The store said which diffs it keeps: has those removed that no review names. One of a review that is being
    /// finished is named already.
    pub(crate) fn diffs_listed(&mut self, diffs: Vec<DiffState>, outputs: &mut Vec<Output>) {
        let Some(mut named) = self.named_diffs.take() else {
            return;
        };
        for held in self.held.values() {
            if let Held::Loaded(draft) = held {
                named.extend(draft.diffs().cloned());
            }
        }
        let unnamed = diffs.into_iter().filter(|it| !named.contains(it));
        outputs.extend(unnamed.map(Output::RemoveDiff));
    }

    /// The review of `change` that is finished once its log is kept, which is being saved.
    pub(crate) fn finishing(&self, change: &ChangeId) -> Option<&FinishedReview> {
        let Held::Loaded(draft) = self.held.get(change)? else {
            return None;
        };
        match &draft.saving.as_ref()?.then {
            ThenAnswer::One(_, Ok(DraftAnswer::Finished(review))) => Some(review),
            ThenAnswer::One(..) | ThenAnswer::Nobody => None,
        }
    }

    /// The last review of `change` that is kept, and the commits it was made on.
    pub(crate) fn last_review(&self, change: &ChangeId) -> Option<(ReviewId, &CommitRange)> {
        let last = self.get(change)?.0.last_review()?;
        Some((last.id, &last.on))
    }

    /// Whether review knows every head that a review of a change of `repository` was made on without its diff.
    pub(crate) fn knows_heads_of(&self, repository: &Repository) -> bool {
        match &self.listed {
            Listed::Not => false,
            Listed::Logs { but, nameless, .. } => {
                *nameless == 0 && !but.iter().any(|it| it.repository == *repository)
            }
        }
    }

    /// The heads that reviews of the changes of `repository` have to be read at, or are counted from: those whose diff was
    /// too large to keep, the one of a review that is being finished, and the one of my last verdict.
    pub(crate) fn heads_of(&self, repository: &Repository) -> impl Iterator<Item = &CommitId> {
        let listed = match &self.listed {
            Listed::Not => None,
            Listed::Logs { heads, .. } => Some(heads),
        };
        let listed = listed.into_iter().flatten();
        let listed = listed.filter(move |(change, _)| change.repository == *repository);
        let held = self.held.iter();
        let held = held.filter(move |(change, _)| change.repository == *repository);
        let held = held.filter_map(|(_, held)| match held {
            Held::Loaded(draft) => Some(draft),
            Held::Loading { .. } | Held::NotLoaded => None,
        });
        let held = held.flat_map(|draft| {
            let asked = draft.queue.iter().filter_map(|(_, request)| {
                let DraftRequest::Finish { on, .. } = request else {
                    return None;
                };
                Some(&on.head)
            });
            draft.log.heads_without_diff().chain(asked)
        });
        let decided = self.verdicts.iter();
        let decided = decided.filter(move |(change, _)| change.repository == *repository);
        let decided = decided.map(|(_, last)| &last.head);
        listed
            .flat_map(|(_, heads)| heads)
            .chain(held)
            .chain(decided)
    }

    /// The clones read the diff of `change` at `range`, or could not.
    pub(crate) fn diff_read(
        &mut self,
        change: &ChangeId,
        range: &CommitRange,
        diff: Result<PatchUpTo, ReadError>,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if let Some(Held::Loaded(draft)) = self.held.get_mut(change) {
            draft.diff_read(range, diff, about, outputs);
            draft.go_on(about, now, outputs);
        }
    }

    /// The store kept the diff `state` for `change`, or could not.
    pub(crate) fn diff_saved(
        &mut self,
        change: &ChangeId,
        state: &DiffState,
        saved: Result<(), DiffNotSaved>,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if let Some(Held::Loaded(draft)) = self.held.get_mut(change) {
            draft.diff_saved(state, saved);
            draft.go_on(about, now, outputs);
        }
    }

    /// The store could not say which logs it keeps.
    pub(crate) fn not_listed(&mut self) {
        self.listing = Listing::Failed;
    }

    /// The store may answer now: asks once more which logs it keeps, when it could not say.
    pub(crate) fn list_again(&mut self, outputs: &mut Vec<Output>) {
        if std::mem::take(&mut self.listing) == Listing::Failed {
            outputs.push(Output::ListReviewLogs);
        }
    }

    /// How many threads of `change` wait for me, also when nobody looked at it in this run.
    pub(crate) fn answered(&self, change: &ChangeId) -> usize {
        self.answered.get(change).copied().unwrap_or_default()
    }

    /// My last verdict on `change`, also when nobody looked at it in this run.
    pub(crate) fn last_verdict(&self, change: &ChangeId) -> Option<&LastVerdict> {
        self.verdicts.get(change)
    }

    /// Says how many wait and what I decided last, when what is held of `change` says something else than was said.
    fn tell_summary(&mut self, change: &ChangeId, outputs: &mut Vec<Output>) {
        if let Some((log, _)) = self.get(change) {
            let (answered, last) = (log.answered_threads(), log.last_verdict());
            self.now_answered(change, answered, outputs);
            self.now_decided(change, last, outputs);
        }
    }

    fn now_decided(
        &mut self,
        change: &ChangeId,
        last: Option<LastVerdict>,
        outputs: &mut Vec<Output>,
    ) {
        if self.verdicts.get(change) == last.as_ref() {
            return;
        }
        match last {
            Some(last) => self.verdicts.insert(change.clone(), last),
            None => self.verdicts.remove(change),
        };
        outputs.push(Output::Emit(ReviewEvent::LastVerdictChanged {
            change: change.clone(),
        }));
    }

    fn now_answered(&mut self, change: &ChangeId, answered: usize, outputs: &mut Vec<Output>) {
        if self.answered(change) == answered {
            return;
        }
        match answered {
            0 => self.answered.remove(change),
            _ => self.answered.insert(change.clone(), answered),
        };
        outputs.push(Output::Emit(ReviewEvent::ThreadsAnswered {
            change: change.clone(),
            answered,
        }));
    }

    /// Notes which logs are of a change that is gone, or back, and removes those of one that is for too long.
    pub(crate) fn follow_up_gone(&mut self, gone: &Gone<'_>, outputs: &mut Vec<Output>) {
        let mut expired = Vec::new();
        for (change, gone_since) in &mut self.kept {
            match gone.keeping(change, *gone_since) {
                Keeping::AsItWas => {}
                Keeping::Noted { gone_since: since } => {
                    *gone_since = since;
                    outputs.push(Output::NoteReviewLogGone(KeptReviewLog {
                        change: change.clone(),
                        gone_since: since,
                    }));
                }
                Keeping::Over => expired.push(change.clone()),
            }
        }
        for change in expired {
            self.kept.remove(&change);
            if let Listed::Logs { heads, .. } = &mut self.listed {
                heads.remove(&change);
            }
            self.forget(&change, outputs);
            self.now_answered(&change, 0, outputs);
            self.now_decided(&change, None, outputs);
            outputs.push(Output::EmptyReviewLog(change));
        }
    }

    /// Lets go of what is held of `change`, so that nothing of it comes back when its branch does.
    fn forget(&mut self, change: &ChangeId, outputs: &mut Vec<Output>) {
        let ids: Vec<Ticket> = match self.held.remove(change) {
            Some(Held::Loading { waiting }) => waiting.into_iter().map(|(id, _)| id).collect(),
            Some(Held::Loaded(draft)) => {
                let saving = draft.saving.into_iter();
                let saving = saving.filter_map(|it| match it.then {
                    ThenAnswer::One(id, _) => Some(id),
                    ThenAnswer::Nobody => None,
                });
                saving
                    .chain(draft.queue.iter().map(|(id, _)| *id))
                    .collect()
            }
            Some(Held::NotLoaded) | None => Vec::new(),
        };
        refuse_unknown(change, ids, outputs);
    }

    /// Nothing is kept of `change`, which review does not know: holds no log of it, or any name would leave one.
    fn forget_unknown(
        &mut self,
        change: &ChangeId,
        waiting: Vec<(Ticket, DraftRequest)>,
        outputs: &mut Vec<Output>,
    ) {
        self.held.remove(change);
        self.kept.remove(change);
        refuse_unknown(change, waiting.into_iter().map(|(id, _)| id), outputs);
    }

    /// The store kept what it was handed of `change`, or could not.
    pub(crate) fn saved(
        &mut self,
        change: &ChangeId,
        saved: Result<(), ReviewLogNotSaved>,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if saved.is_ok() {
            self.list_again(outputs);
        }
        if let Some(Held::Loaded(draft)) = self.held.get_mut(change) {
            if saved.is_ok() {
                self.kept.entry(change.clone()).or_insert(None);
            }
            draft.saved(saved, about, now, outputs);
            self.tell_summary(change, outputs);
        }
    }

    /// Somebody asks something about `change`, which review knows.
    pub(crate) fn asked(
        &mut self,
        id: Ticket,
        change: &ChangeId,
        request: DraftRequest,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        match self.held.get_mut(change) {
            Some(Held::Loaded(draft)) => draft.asked(id, request, about, now, outputs),
            Some(Held::Loading { waiting }) => waiting.push((id, request)),
            Some(Held::NotLoaded) | None => {
                let waiting = vec![(id, request)];
                self.load(change, waiting, outputs);
            }
        }
    }

    fn load(
        &mut self,
        change: &ChangeId,
        waiting: Vec<(Ticket, DraftRequest)>,
        outputs: &mut Vec<Output>,
    ) {
        self.held.insert(change.clone(), Held::Loading { waiting });
        let change = change.clone();
        outputs.push(Output::LoadReviewLog { change });
    }

    /// The store answered what it keeps of `change`.
    pub(crate) fn loaded(
        &mut self,
        change: &ChangeId,
        log: Result<Option<Box<ReviewLog>>, ReviewLogNotLoaded>,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        let Some(Held::Loading { waiting }) = self.held.get_mut(change) else {
            return;
        };
        let waiting = std::mem::take(waiting);
        let Ok(log) = log else {
            self.held.insert(change.clone(), Held::NotLoaded);
            outputs.extend(waiting.into_iter().map(|(id, _)| Output::AnswerDraft {
                id,
                answer: Err(DraftError::NotLoaded {
                    change: change.clone(),
                }),
            }));
            return;
        };
        if let Listed::Logs { but, .. } = &mut self.listed {
            but.remove(change);
        }
        self.list_again(outputs);
        if log.is_none() && about.change == KnownChange::Unknown {
            self.forget_unknown(change, waiting, outputs);
            return;
        }
        let log = log.map_or_else(|| ReviewLog::new(change.clone()), |log| *log);
        let mut draft = Box::new(Draft {
            diff: None,
            log,
            placing: Placing::default(),
            queue: waiting.into(),
            reading: None,
            saving: None,
        });
        draft.go_on(about, now, outputs);
        self.held.insert(change.clone(), Held::Loaded(draft));
        self.tell_summary(change, outputs);
    }

    /// The clones read files of `change` at `range`.
    pub(crate) fn files_read(
        &mut self,
        change: &ChangeId,
        range: &CommitRange,
        read: &FilesRead,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if let Some(Held::Loaded(draft)) = self.held.get_mut(change) {
            draft.files_read(range, read, about, now, outputs);
        }
    }

    /// Every change whose log is held or was asked for.
    pub(crate) fn changes(&self) -> impl Iterator<Item = &ChangeId> {
        self.held.keys()
    }

    /// What review holds of `change` may be other files now: asks for its log, and for the files of the threads that
    /// were not placed in them.
    ///
    /// Of a change that is gone, only a log that is kept is asked for: with nothing to hold after it, the answer would
    /// lead to the same question again.
    pub(crate) fn follow(
        &mut self,
        change: &ChangeId,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        match self.held.get_mut(change) {
            None => {
                if about.change == KnownChange::Known || self.kept.contains_key(change) {
                    self.load(change, Vec::new(), outputs);
                }
            }
            Some(Held::Loaded(draft)) => draft.go_on(about, now, outputs),
            Some(Held::Loading { .. } | Held::NotLoaded) => {}
        }
    }

    /// Somebody looks at `change` again: what could not be read is asked for once more.
    pub(crate) fn try_again(&mut self, change: &ChangeId) {
        match self.held.get_mut(change) {
            Some(Held::NotLoaded) => {
                self.held.remove(change);
            }
            Some(Held::Loaded(draft)) => draft.placing.try_again(),
            Some(Held::Loading { .. }) | None => {}
        }
    }
}

fn refuse_unknown(
    change: &ChangeId,
    ids: impl IntoIterator<Item = Ticket>,
    outputs: &mut Vec<Output>,
) {
    outputs.extend(ids.into_iter().map(|id| Output::AnswerDraft {
        id,
        answer: Err(DraftError::UnknownChange {
            change: change.clone(),
        }),
    }));
}

/// The store could not say what it keeps of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewLogNotLoaded;

/// The store could not keep what was written about a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewLogNotSaved;

/// The store could not keep the diff of a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffNotSaved;

/// Whether a request can be carried out.
enum Next {
    Now,
    /// Once files are read that were asked for.
    Later,
}

impl Draft {
    fn asked(
        &mut self,
        id: Ticket,
        request: DraftRequest,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if self.queue.is_empty() {
            self.placing.try_again();
        }
        self.queue.push_back((id, request));
        self.go_on(about, now, outputs);
    }

    fn files_read(
        &mut self,
        range: &CommitRange,
        read: &FilesRead,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        if self.saving.is_some() {
            // It is read again after that, which almost never happens: a save takes a moment.
            self.forget_places();
            return;
        }
        let of_the_first = self.reading.take_if(|(of, files)| {
            *of == *range && files.iter().all(|file| read.contains_key(file))
        });
        self.follow_files(about, now, outputs);
        if self.saving.is_some() {
            self.forget_places();
            return;
        }
        let nothing = FilesRead::new();
        let read = match about.files {
            Some(files) if files.range == *range => {
                self.place(&patch_of(files), read, about.placed_at(), now, outputs);
                match of_the_first {
                    Some(_) => read,
                    None => &nothing,
                }
            }
            // It is of another head, and is read again.
            Some(_) | None => &nothing,
        };
        self.answer(read, about, now, outputs);
    }

    fn go_on(&mut self, about: &About<'_>, now: Timestamp, outputs: &mut Vec<Output>) {
        if self.saving.is_some() {
            return;
        }
        self.follow_files(about, now, outputs);
        self.answer(&FilesRead::new(), about, now, outputs);
    }

    /// Asks for the files of the threads that have no place yet in those that `about` has, and places those at once that
    /// need none.
    fn follow_files(&mut self, about: &About<'_>, now: Timestamp, outputs: &mut Vec<Output>) {
        let (files, placed_at) = (about.files, about.placed_at());
        let range = files.map(|files| &files.range);
        if self.placing.range.as_ref() != range {
            self.placing = Placing {
                range: range.cloned(),
                ..Placing::default()
            };
        }
        let Some(files) = files else {
            return;
        };
        let settled_at = self.placing.settled_at.replace(placed_at);
        if settled_at.is_some_and(|it| it != placed_at) {
            // The other head came to this commit, or left it, and the files stay as they are.
            self.settle(placed_at, now, outputs);
            if self.saving.is_some() {
                return;
            }
        }
        let placing = &self.placing;
        let threads = self.log.threads();
        let threads: Vec<&Thread> = threads
            .filter(|it| !placing.asked.contains(&it.id) && !placing.is_done(it.id))
            .collect();
        if threads.is_empty() {
            return;
        }
        let patch = patch_of(files);
        let wanted: BTreeSet<FileOf> = threads
            .iter()
            .flat_map(|it| files_at(paths_of(&it.anchor, &patch)))
            .collect();
        self.placing.asked.extend(threads.iter().map(|it| it.id));
        if !wanted.is_empty() {
            outputs.push(Output::ReadFiles {
                change: self.log.change().clone(),
                range: files.range.clone(),
                files: wanted,
            });
        }
        // Its file is not there any more on the side that it is on.
        self.place(&patch, &FilesRead::new(), placed_at, now, outputs);
    }

    /// Places the threads whose files are in `read`, and resolves what is done by that.
    fn place(
        &mut self,
        patch: &Patch,
        read: &FilesRead,
        placed_at: PlacedAt,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        match self.placing.place(self.log.threads(), patch, read) {
            Newly::NonePlaced => {}
            Newly::Placed => self.settle(placed_at, now, outputs),
        }
    }

    fn settle(&mut self, placed_at: PlacedAt, now: Timestamp, outputs: &mut Vec<Output>) {
        let before = (self.log.clone(), self.placing.places.clone());
        self.log.settle(&mut self.placing.places, placed_at, now);
        self.save(before, ThenAnswer::Nobody, outputs);
    }

    /// Carries out what was asked, as far as the files for it are here: `read` are those that the first one waited for.
    fn answer(
        &mut self,
        read: &FilesRead,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        while self.saving.is_none()
            && let Some((id, request)) = self.queue.pop_front()
        {
            let before = (self.log.clone(), self.placing.places.clone());
            let answer = match self.wait_for_files(&request, read, about, outputs) {
                Ok(Next::Later) => {
                    let waits_for_diff = matches!(request, DraftRequest::Finish { .. });
                    self.queue.push_front((id, request));
                    if waits_for_diff && self.let_a_session_pass(read, about, now, outputs) {
                        continue;
                    }
                    return;
                }
                Ok(Next::Now) => self.carry_out(request, read, about, now),
                Err(error) => Err(error),
            };
            // It was for this one, also when that was refused.
            self.diff = None;
            self.save(before, ThenAnswer::One(id, answer), outputs);
        }
    }

    /// While the first request finishes a review and waits for its diff, carries out the first one that a session made: what
    /// it says or resolves is no part of my review, and a diff can take seconds. It passes nothing of mine that it may hang
    /// on, and no other session. Returns whether it did.
    fn let_a_session_pass(
        &mut self,
        read: &FilesRead,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) -> bool {
        let mut after = self.queue.iter().enumerate().skip(1);
        let first = after.find(|(_, (_, request))| request.passes() != Passes::NothingToWaitFor);
        let Some((at, (_, request))) = first else {
            return false;
        };
        if request.passes() != Passes::AheadOfAReview {
            return false;
        }
        let Some((id, request)) = self.queue.remove(at) else {
            return false;
        };
        let before = (self.log.clone(), self.placing.places.clone());
        let answer = match self.wait_for_files(&request, read, about, outputs) {
            Ok(Next::Later) => {
                self.queue.insert(at, (id, request));
                return false;
            }
            Ok(Next::Now) => self.carry_out(request, read, about, now),
            Err(error) => Err(error),
        };
        self.save(before, ThenAnswer::One(id, answer), outputs);
        true
    }

    /// Saves the log when it is another one than `before`, and answers once it is kept. Otherwise it answers at once.
    fn save(
        &mut self,
        (before, places): (ReviewLog, Places),
        then: ThenAnswer,
        outputs: &mut Vec<Output>,
    ) {
        if self.log == before {
            if let ThenAnswer::One(id, answer) = then {
                outputs.push(Output::AnswerDraft { id, answer });
            }
            return;
        }
        // Nobody could read such a log after a restart, so nothing is done.
        if let Err(error) = self.log.check() {
            let change = before.change().clone();
            (self.log, self.placing.places) = (before, places);
            outputs.push(Output::ReviewLogNotOne {
                change: change.clone(),
                error,
            });
            if let ThenAnswer::One(id, _) = then {
                let answer = Err(DraftError::NotSaved { change });
                outputs.push(Output::AnswerDraft { id, answer });
            }
            return;
        }
        outputs.push(Output::SaveReviewLog(Box::new(self.log.clone())));
        self.saving = Some(Saving {
            before,
            places,
            placed_in: self.placing.range.clone(),
            then,
        });
    }

    fn saved(
        &mut self,
        saved: Result<(), ReviewLogNotSaved>,
        about: &About<'_>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        let Some(Saving {
            before,
            places,
            placed_in: _,
            then,
        }) = self.saving.take()
        else {
            return;
        };
        match (then, saved) {
            // What resolved by itself does so again after a restart, and goes along with the next save.
            (ThenAnswer::Nobody, Ok(()) | Err(ReviewLogNotSaved)) => {}
            (ThenAnswer::One(id, answer), Ok(())) => {
                outputs.push(Output::AnswerDraft { id, answer });
            }
            (ThenAnswer::One(id, _), Err(ReviewLogNotSaved)) => {
                let change = before.change().clone();
                self.log = before;
                if self.placing.range.is_some() {
                    // Otherwise the places were forgotten meanwhile, and are read again.
                    self.placing.places = places;
                }
                self.reading = None;
                let answer = Err(DraftError::NotSaved { change });
                outputs.push(Output::AnswerDraft { id, answer });
            }
        }
        self.go_on(about, now, outputs);
    }

    /// Has the files of every thread asked for again.
    fn forget_places(&mut self) {
        self.placing = Placing::default();
        self.reading = None;
    }

    /// Whether `request` has every thread on its place and the files that it needs itself. Asks for those when it has not.
    fn wait_for_files(
        &mut self,
        request: &DraftRequest,
        read: &FilesRead,
        about: &About<'_>,
        outputs: &mut Vec<Output>,
    ) -> Result<Next, DraftError> {
        if let DraftRequest::Finish {
            request,
            verdict,
            words,
            on,
        } = request
        {
            let not_finished = |error| DraftError::NotFinished { error };
            let finished = self
                .log
                .finished_with(request, (*verdict, words.as_ref(), on));
            if finished.map_err(not_finished)?.is_some() {
                return Ok(Next::Now);
            }
            // One whose diff is being kept is finished, also when the change leaves meanwhile.
            if about.change == KnownChange::Unknown && self.diff.is_none() {
                let change = self.log.change().clone();
                return Err(DraftError::UnknownChange { change });
            }
            let may = self.log.may_finish(*verdict, words.as_ref());
            may.map_err(not_finished)?;
            return Ok(self.wait_for_diff(on, about, outputs));
        }
        if matches!(request, DraftRequest::ReadAsText { .. }) {
            // Each comment has the code that it was written on.
            return Ok(Next::Now);
        }
        if matches!(request, DraftRequest::TakeCommentsToSend { .. })
            && self.log.sending().is_some()
        {
            // Its text is written already. The files may never come back, and without it nobody can end the sending.
            return Ok(Next::Now);
        }
        if matches!(request, DraftRequest::TakeCommentsToSend { to: None, .. }) {
            // It takes nothing, so it needs no file either.
            return Ok(Next::Now);
        }
        if matches!(request, DraftRequest::TakeCommentsToSend { .. })
            && matches!(about.without_files, WithoutFiles::TooLarge { .. })
        {
            // Each comment has the code that it was written on, and no wait gives it a place.
            return Ok(Next::Now);
        }
        let wanted = match (self.files_for(request, about), about.without_files) {
            (Err(DraftError::NoFiles { .. }), WithoutFiles::Waits { .. }) => {
                return Ok(Next::Later);
            }
            (
                wanted,
                WithoutFiles::Waits { .. } | WithoutFiles::TooLarge { .. } | WithoutFiles::Refused,
            ) => wanted?,
        };
        let Some(files) = about.files else {
            return Ok(Next::Now);
        };
        if !self.log.threads().all(|it| self.placing.is_done(it.id)) {
            return Ok(Next::Later);
        }
        if wanted.iter().all(|file| read.contains_key(file)) {
            return Ok(Next::Now);
        }
        let reading = Some((files.range.clone(), wanted));
        if self.reading != reading {
            self.reading.clone_from(&reading);
            outputs.extend(reading.map(|(range, files)| Output::ReadFiles {
                change: self.log.change().clone(),
                range,
                files,
            }));
        }
        Ok(Next::Later)
    }

    /// The files that `request` puts a thread in, in the change as it is now.
    fn files_for(
        &self,
        request: &DraftRequest,
        about: &About<'_>,
    ) -> Result<BTreeSet<FileOf>, DraftError> {
        let files = about.files.ok_or_else(|| DraftError::NoFiles {
            change: self.log.change().clone(),
        });
        match request {
            DraftRequest::AddComment {
                path, place, head, ..
            } => {
                // Also while the files of now are on their way: no wait makes the head that I saw the one of now.
                if let Some(now) = about.now_at()
                    && head != now
                {
                    let (head, now) = (head.clone(), now.clone());
                    return Err(match about.other_head == Some(&head) {
                        true => DraftError::OtherHead { head, now },
                        false => DraftError::AnotherHead { head, now },
                    });
                }
                Ok(files_at(sides_for(place, file_of(files?, path)?)).collect())
            }
            DraftRequest::RestoreComment { thread, .. } => {
                Ok(files_at(paths_of(&thread.anchor, &patch_of(files?))).collect())
            }
            DraftRequest::TakeCommentsToSend { .. } => files.map(|_| BTreeSet::new()),
            DraftRequest::ChangeComment { .. }
            | DraftRequest::DeleteComment { .. }
            | DraftRequest::Reply { .. }
            | DraftRequest::ResolveThread { .. }
            | DraftRequest::AskAgain { .. }
            | DraftRequest::EndSending { .. }
            | DraftRequest::ReadAsText { .. }
            | DraftRequest::Finish { .. } => Ok(BTreeSet::new()),
        }
    }

    fn carry_out(
        &mut self,
        request: DraftRequest,
        read: &FilesRead,
        about: &About<'_>,
        now: Timestamp,
    ) -> Result<DraftAnswer, DraftError> {
        let files = about.files.ok_or_else(|| DraftError::NoFiles {
            change: self.log.change().clone(),
        });
        let not_done = |error| DraftError::Comment { error };
        let changed = |it| DraftAnswer::Changed(Box::new(it));
        let (log, places) = (&mut self.log, &mut self.placing.places);
        match request {
            DraftRequest::ReadAsText { review } => {
                let text = log.as_text(review, &about.title);
                text.map(DraftAnswer::AsText).ok_or(match review {
                    Some(review) => DraftError::NoSuchReview { review },
                    None => DraftError::NothingWritten,
                })
            }
            DraftRequest::Finish {
                request,
                verdict,
                words,
                on,
            } => {
                let not_finished = |error| DraftError::NotFinished { error };
                let finished = log.finished_with(&request, (verdict, words.as_ref(), &on));
                if let Some(finished) = finished.map_err(not_finished)? {
                    return Ok(DraftAnswer::Finished(Box::new(finished.clone())));
                }
                let diff = match self.diff.take() {
                    Some(DiffToKeep::Ready(diff)) => diff?,
                    Some(DiffToKeep::Reading(_) | DiffToKeep::Saving(_)) | None => {
                        return Err(DraftError::DiffNotSaved);
                    }
                };
                let finished = log.finish(request, verdict, words, (on, diff), now);
                let review = finished.map_err(not_finished)?;
                Ok(DraftAnswer::Finished(Box::new(review)))
            }
            DraftRequest::AddComment {
                path,
                place,
                says,
                saw,
                ..
            } => {
                let new = new_comment((files?, about.head), &path, place, says, read)?;
                log.add(new, &saw, places, now)
                    .map(changed)
                    .map_err(not_done)
            }
            DraftRequest::RestoreComment { thread, saw } => {
                let patch = patch_of(files?);
                let sits = sits_in(&thread.anchor, thread.written_in, &patch, read);
                let path = &thread.anchor.parts().path;
                let sits = sits.ok_or_else(|| DraftError::FileNotRead { path: path.clone() })?;
                let restored = log.restore(*thread, sits, &saw, places);
                restored.map(changed).map_err(not_done)
            }
            DraftRequest::ChangeComment { comment, says, saw } => {
                let done = log.change_comment(comment, says, &saw, places);
                done.map(changed).map_err(not_done)
            }
            DraftRequest::DeleteComment { comment, saw } => {
                let gone = log.delete(comment, &saw, places);
                let gone = gone.map_err(not_done)?;
                Ok(DraftAnswer::Deleted(Box::new(gone)))
            }
            DraftRequest::Reply { thread, by, words } => {
                let replied = log.reply(thread, &by, words, now);
                replied.map(changed).map_err(not_done)
            }
            DraftRequest::ResolveThread { thread, by } => {
                let resolved = log.resolve(thread, &by, now).map_err(not_done)?;
                Ok(DraftAnswer::Resolved(Box::new(resolved)))
            }
            DraftRequest::AskAgain { thread, saw } => {
                let again = log.ask_again(thread, &saw, places, now);
                again.map(changed).map_err(not_done)
            }
            DraftRequest::TakeCommentsToSend { request, to } => {
                if let Some(sending) = log.sending() {
                    let sending = sending.clone();
                    let left = log.left_to_send();
                    return Ok(DraftAnswer::Taken { sending, left });
                }
                let Some(to) = to else {
                    let error = TakeError::NothingToSend;
                    return Err(DraftError::NotTaken { error });
                };
                let (head, diff) = match about.without_files {
                    WithoutFiles::TooLarge { head } => (head, DiffAtHead::TooLarge),
                    WithoutFiles::Waits { .. } | WithoutFiles::Refused => {
                        (&files?.range.head, DiffAtHead::Read)
                    }
                };
                let send = ToSend {
                    request,
                    to,
                    title: about.title.clone(),
                    head: head.clone(),
                    diff,
                    placed_at: about.placed_at(),
                    most: about.longest_message,
                };
                let taken = log.take_to_send(send, places);
                let left = log.left_to_send();
                taken
                    .map(|sending| DraftAnswer::Taken { sending, left })
                    .map_err(|error| DraftError::NotTaken { error })
            }
            DraftRequest::EndSending { request, how } => {
                let ended = log.end_sending(&request, how, places, about.placed_at(), now);
                ended
                    .map(DraftAnswer::Ended)
                    .map_err(|error| DraftError::NotEnded { error })
            }
        }
    }
}

/// A comment on `place` of the file at `path` of `files`, the ones of `of_head`, whose text is in `read`.
fn new_comment(
    (files, of_head): (&FilesAtHead, ChangeHead),
    path: &str,
    place: Sided<Span>,
    says: Says,
    read: &FilesRead,
) -> Result<NewComment, DraftError> {
    if !says.fits(place) {
        let error = CommentError::NoSuggestionThere;
        return Err(DraftError::Comment { error });
    }
    let not_read = || DraftError::FileNotRead {
        path: path.to_owned(),
    };
    let texts = texts(sides_for(&place, file_of(files, path)?), read).ok_or_else(not_read)?;
    let patch = patch_of(files);
    let mut in_patch = patch.files().iter();
    let of_file = in_patch.find(|file| file.path() == path);
    let anchor = Anchor::new(of_file.ok_or_else(not_read)?, place, texts)
        .map_err(|error| DraftError::NoPlace { error })?;
    let written_in = FileHash::of(&anchor, texts);
    let sits = Sits::of(&anchor, written_in, &patch, texts);
    Ok(NewComment {
        anchor,
        written_on: files.range.clone(),
        of_head,
        written_in,
        sits,
        says,
    })
}

fn file_of<'a>(files: &'a FilesAtHead, path: &str) -> Result<&'a ChangedFile, DraftError> {
    let file = files.files.iter().find(|file| file.path == path);
    file.ok_or_else(|| DraftError::NoSuchFile {
        path: path.to_owned(),
    })
}

/// The path of `file` on each side of the change.
fn sides_of(file: &ChangedFile) -> FileSides<&str> {
    let path = file.path.as_str();
    let (old, new) = match &file.status {
        FileStatus::Added => (None, Some(path)),
        FileStatus::Deleted => (Some(path), None),
        FileStatus::Modified => (Some(path), Some(path)),
        FileStatus::Renamed { from } | FileStatus::Copied { from } => {
            (Some(from.as_str()), Some(path))
        }
    };
    FileSides { old, new }
}

/// The paths of `file` that writing on `place` of it takes. An old line that the change left is on the new side.
fn sides_for<'a>(place: &Sided<Span>, file: &'a ChangedFile) -> FileSides<&'a str> {
    let FileSides { old, new } = sides_of(file);
    match place {
        Sided::New(_) => FileSides { old: None, new },
        Sided::Old(_) | Sided::Both { .. } => FileSides { old, new },
    }
}

/// The paths of the file of `anchor` in the change of `patch`, on the sides that it is on.
fn paths_of<'a>(anchor: &'a Anchor, patch: &'a Patch) -> FileSides<&'a str> {
    let FileSides { old, new } = anchor.paths_in(patch);
    match anchor.place() {
        Sided::Old(_) => FileSides { old, new: None },
        Sided::New(_) => FileSides { old: None, new },
        Sided::Both { .. } => FileSides { old, new },
    }
}

fn files_at(paths: FileSides<&str>) -> impl Iterator<Item = FileOf> {
    let old = paths.old.map(|path| FileOf::Base { path: path.into() });
    let new = paths.new.map(|path| FileOf::Head { path: path.into() });
    old.into_iter().chain(new)
}

/// What the clones read under `paths`, or none when one of them is not there as text.
fn texts<'a>(paths: FileSides<&str>, read: &'a FilesRead) -> Option<FileSides<&'a str>> {
    let mut texts = FileSides::default();
    for file in files_at(paths) {
        let text = match read.get(&file)? {
            Ok(Some(FileAtHead::Text(text))) => Some(text.as_str()),
            Ok(None) => None,
            Ok(Some(_)) | Err(_) => return None,
        };
        match file {
            FileOf::Base { .. } => texts.old = text,
            FileOf::Head { .. } => texts.new = text,
        }
    }
    Some(texts)
}

/// Where `anchor` is in the change of `patch`, or none when its file could not be read.
fn sits_in(
    anchor: &Anchor,
    written_in: FileSides<FileHash>,
    patch: &Patch,
    read: &FilesRead,
) -> Option<Sits> {
    let texts = texts(paths_of(anchor, patch), read)?;
    Some(Sits::of(anchor, written_in, patch, texts))
}

/// The patch of the whole change.
fn patch_of(files: &FilesAtHead) -> Patch {
    let patches = files.files.iter().map(|file| file.patch.as_str());
    // Each was cut out of one patch that was read, so they read as one again.
    patches.collect::<String>().parse().unwrap_or_default()
}
