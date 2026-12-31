//! Everything I wrote about one change: my draft, with its threads and their comments.
//!
//! `docs/specs/domains/reviewing.md` has the rules, under "Stamps" and "Review log".

mod finished;
mod for_agent;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use komrade_kernel::{Address, MessageId, RequestId, SessionAddress, SessionId};
use komrade_review_diff::{Anchor, FilePatch, FileSides, Patch, Placed, Sided, Span};

use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::event::ChangeHead;
use crate::stamp::{Says, Stamp, StampKind, Words};
use crate::vocabulary::{CommitId, Timestamp};

pub use finished::{
    FinishError, FinishedReview, LastVerdict, ReviewId, ReviewText, ReviewedDiff, Verdict,
};

/// The number of a thread in the log of its change, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThreadId(pub u32);

/// The number of a comment in the log of its change, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommentId(pub u32);

/// What names a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedThread {
    Thread(ThreadId),
    /// The thread that a comment is in, whose number is the one that an agent reads.
    OfComment(CommentId),
}

/// Everything I wrote about one change. It is an aggregate root, named by its change.
///
/// Where a thread [sits](Sits) now is worked out from the files, and is no part of what is kept.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewLog {
    change: ChangeId,
    last_thread: u32,
    last_comment: u32,
    last_review: u32,
    threads: BTreeMap<ThreadId, Thread>,
    reviews: BTreeMap<ReviewId, FinishedReview>,
    sending: Option<Sending>,
    /// How the last sending ended, so that whoever asks again hears the same.
    ended: Option<Ended>,
}

/// One place of a change, with what I said there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub id: ThreadId,
    pub anchor: Anchor,
    /// The commits whose diff it was written on.
    pub written_on: CommitRange,
    /// Which head of the change that was. What is gone at the other one was never there, or is not pushed yet.
    pub of_head: ChangeHead,
    pub written_in: FileSides<FileHash>,
    pub comment: Comment,
    /// What was said under it, the oldest first. One of mine at most waits to be sent.
    pub replies: Vec<Reply>,
    /// The comment that this one asks for again: it was resolved, and not done.
    pub again: Option<CommentId>,
    pub resolved: Option<Resolved>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: CommentId,
    pub says: Says,
    pub written_at: Timestamp,
    /// None while it was not sent, also while it is on its way.
    pub sent: Option<Sent>,
}

/// Words under the comment of a thread. It has a number as a comment does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub id: CommentId,
    pub by: ReplyBy,
    pub words: Words,
    pub written_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyBy {
    Me {
        /// None while it was not sent, also while it is on its way.
        sent: Option<Sent>,
    },
    Session(SessionId),
}

/// What a comment was sent in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub request: RequestId,
    pub to: Address,
    /// None when the mail says that it was sent, and not in which message.
    pub message: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub by: ResolvedBy,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedBy {
    Me,
    Session(SessionId),
    /// Nothing is left to do for it.
    Itself,
}

/// Who replies in a thread, or resolves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    Me,
    /// A free one has no address, and nothing was sent to it.
    Session {
        id: SessionId,
        address: Option<SessionAddress>,
    },
}

/// Comments that are on their way to a session. None of it changes until it ended.
///
/// Its `Debug` does not say the text, which has my words in it.
#[derive(Clone, PartialEq, Eq)]
pub struct Sending {
    pub request: RequestId,
    pub to: Address,
    pub text: String,
    pub comments: BTreeSet<CommentId>,
}

/// The last sending of a log that ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub request: RequestId,
    pub to: Address,
    /// Those of its comments that still say what they said in it.
    pub comments: BTreeSet<CommentId>,
}

/// What a [`ReviewLog`] is made of, to keep it and to [make it again](ReviewLog::from_parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewLogParts {
    pub change: ChangeId,
    /// The last numbers that were handed out. None is used again.
    pub last_thread: u32,
    pub last_comment: u32,
    pub last_review: u32,
    pub threads: Vec<Thread>,
    pub reviews: Vec<FinishedReview>,
    pub sending: Option<Sending>,
    pub ended: Option<Ended>,
}

/// Parts that no [`ReviewLog`] has.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewLogError {
    #[error("a number in thread {} was never handed out, or is there twice", thread.0)]
    Number { thread: ThreadId },
    #[error("thread {} is resolved, and was never sent", thread.0)]
    ResolvedUnsent { thread: ThreadId },
    #[error("thread {} has a reply, and was never sent, or several that wait", thread.0)]
    Replies { thread: ThreadId },
    #[error("thread {} has a suggestion, and is not on whole lines of the new file", thread.0)]
    Suggestion { thread: ThreadId },
    #[error("comment {} is on its way, and was sent or is not there", comment.0)]
    NotOnItsWay { comment: CommentId },
    #[error(
        "the number of review {} was never handed out or is there twice, or it has a comment or a request that is not its own",
        review.0
    )]
    Review { review: ReviewId },
}

impl Reply {
    /// Whether it is mine and was not sent yet, also while it is on its way.
    pub fn waits(&self) -> bool {
        matches!(self.by, ReplyBy::Me { sent: None })
    }
}

impl Thread {
    /// As many replies as one has at most.
    pub const MOST_REPLIES: usize = 100;

    /// The one reply of mine that was not sent yet, if there is one.
    pub fn waiting_reply(&self) -> Option<&Reply> {
        self.replies.iter().find(|it| it.waits())
    }

    /// Refuses when `comment` of this thread says something else than somebody `saw`.
    fn still_says(&self, comment: CommentId, saw: &Says) -> Result<(), CommentError> {
        let reply = self.replies.iter().find(|it| it.id == comment);
        let is_seen = match reply {
            Some(reply) => saw.is_same_as(&Says::Words(reply.words.clone())),
            None => saw.is_same_as(&self.comment.says),
        };
        match is_seen {
            true => Ok(()),
            false => Err(CommentError::SaysAnother { comment }),
        }
    }

    /// Refuses when this thread, which somebody wants to replace, is not what they `saw` on its place.
    fn is_what_was_seen(&self, saw: &OnThePlace) -> Result<(), CommentError> {
        let there = self.comment.id;
        match saw {
            OnThePlace::Comment { comment, says } if *comment == there => {
                self.still_says(there, says)
            }
            OnThePlace::Nothing | OnThePlace::Comment { .. } => {
                Err(CommentError::SaysAnother { comment: there })
            }
        }
    }

    /// The numbers of its comment and its replies.
    fn numbers(&self) -> impl Iterator<Item = CommentId> {
        let replies = self.replies.iter().map(|it| it.id);
        std::iter::once(self.comment.id).chain(replies)
    }

    /// Whether `comment` is in it, is mine, and was not sent yet.
    fn waits(&self, comment: CommentId) -> bool {
        match self.replies.iter().find(|it| it.id == comment) {
            Some(reply) => reply.waits(),
            None => self.comment.id == comment && self.comment.sent.is_none(),
        }
    }

    /// What of mine in it was sent, and how.
    fn sent(&self) -> impl Iterator<Item = &Sent> {
        let replies = self.replies.iter().filter_map(|it| match &it.by {
            ReplyBy::Me { sent } => sent.as_ref(),
            ReplyBy::Session(_) => None,
        });
        self.comment.sent.iter().chain(replies)
    }
}

impl fmt::Debug for Sending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sending")
            .field("request", &self.request)
            .field("to", &self.to)
            .field("comments", &self.comments)
            .finish_non_exhaustive()
    }
}

/// How the sending of a request ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendingEnded {
    /// With the message, unless the mail cannot read which one it was.
    Sent {
        message: Option<MessageId>,
    },
    Refused,
}

/// How a comment of my draft stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    NotSent,
    OnItsWay,
    Sent,
    Resolved,
}

/// How the reply of mine stands that was not sent yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyWaits {
    /// I can change it and take it off.
    NotSent,
    OnItsWay,
}

/// Where a thread sits now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sits {
    /// The path of its file on the side that it is on.
    pub path: String,
    pub placed: Placed,
    /// The line that it is on a part of, when that is another one than it was written on.
    pub line: Option<String>,
    pub old_lines: OldLines,
}

/// What the change does with the old lines that a thread is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldLines {
    TakenOut,
    /// It takes some of them out.
    SomeTakenOut,
    /// It leaves them as they were. Also when it is on none, or on none that are there.
    Stay,
}

/// What a file held, to tell whether it is the same one again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileHash(pub [u8; 32]);

/// A text that is no [`FileHash`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the hash of a file is 64 hexadecimal digits")]
pub struct FileHashError;

impl fmt::Display for FileHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&blake3::Hash::from(self.0).to_hex())
    }
}

impl FromStr for FileHash {
    type Err = FileHashError;

    fn from_str(hash: &str) -> Result<Self, Self::Err> {
        let hash = blake3::Hash::from_hex(hash).map_err(|_| FileHashError)?;
        Ok(Self(*hash.as_bytes()))
    }
}

impl FileHash {
    /// The hash of the file of `anchor` on each side that it is on.
    pub fn of(anchor: &Anchor, texts: FileSides<&str>) -> FileSides<Self> {
        let hash =
            |text: Option<&str>| text.map(|it| Self(*blake3::hash(it.as_bytes()).as_bytes()));
        match anchor.place() {
            Sided::Old(_) => FileSides {
                old: hash(texts.old),
                new: None,
            },
            Sided::New(_) => FileSides {
                old: None,
                new: hash(texts.new),
            },
            Sided::Both { .. } => FileSides {
                old: hash(texts.old),
                new: hash(texts.new),
            },
        }
    }
}

impl Sits {
    /// Where `anchor`, which was written on a file with the hashes `written_in`, is in `texts`: its file at the base
    /// and at the head of the change of `patch`, under [its paths](Anchor::paths_in).
    ///
    /// In the file that it was written on it is where it was written, also when the lines alone do not tell its place
    /// from a copy of it. It goes by that file and by no head in between, so it comes out the same after a restart.
    pub fn of(
        anchor: &Anchor,
        written_in: FileSides<FileHash>,
        patch: &Patch,
        texts: FileSides<&str>,
    ) -> Self {
        let paths = anchor.paths_in(patch);
        let placed = match FileHash::of(anchor, texts) == written_in {
            true => Placed::At(anchor.place()),
            false => anchor.placed_in(patch, texts),
        };
        let path = match anchor.place() {
            Sided::Old(_) => paths.old.or(paths.new),
            Sided::New(_) | Sided::Both { .. } => paths.new.or(paths.old),
        };
        let line = match placed {
            Placed::At(Sided::New(span)) => line_of(anchor, span, texts.new),
            Placed::At(Sided::Old(span)) => line_of(anchor, span, texts.old),
            Placed::At(Sided::Both { .. }) | Placed::Outdated | Placed::Gone => None,
        };
        let old_lines = match placed {
            Placed::At(Sided::Old(span)) => {
                let file = patch
                    .files()
                    .iter()
                    .find(|file| Some(file.path()) == paths.new || Some(file.path()) == paths.old);
                match file.map_or(0, |file| file.removed_in(span.lines)) {
                    // It has no lines any more, and its patch does not say which it had.
                    _ if file.is_some_and(FilePatch::is_binary) => OldLines::TakenOut,
                    0 => OldLines::Stay,
                    out if out == span.lines.count => OldLines::TakenOut,
                    _ => OldLines::SomeTakenOut,
                }
            }
            Placed::At(_) | Placed::Outdated | Placed::Gone => OldLines::Stay,
        };
        Self {
            path: path.unwrap_or(&anchor.parts().path).to_owned(),
            placed,
            line,
            old_lines,
        }
    }
}

/// Whether mail to `to` is for the session at `address`: its own, or that of its workspace.
fn reaches(to: &Address, address: &SessionAddress) -> bool {
    match to {
        Address::Workspace { workspace } => *workspace == address.workspace,
        Address::Session { session, workspace } => {
            *session == address.session && *workspace == address.workspace
        }
        Address::Name { .. } => false,
    }
}

/// The line of `text` that `span` is a part of, when `anchor` was written on another one.
fn line_of(anchor: &Anchor, span: Span, text: Option<&str>) -> Option<String> {
    span.columns?;
    let (Sided::Old(on) | Sided::New(on)) = &anchor.parts().on else {
        return None;
    };
    let [was] = on.text.as_slice() else {
        return None;
    };
    let at = (span.lines.start as usize).checked_sub(1)?;
    let line = text?.lines().nth(at)?;
    let line = line.strip_suffix('\r').unwrap_or(line);
    (line != was).then(|| line.to_owned())
}

/// Where each thread sits in the files as they are now. Of one that is not in it that is not known, so it is on no
/// place: nothing takes it out, it resolves nothing, and it is not sent.
pub type Places = BTreeMap<ThreadId, Sits>;

/// Which head of the change the files are of that the threads are placed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacedAt {
    Head(ChangeHead),
    /// Both heads are this one commit, as after a push.
    BothHeads,
}

impl PlacedAt {
    /// Whether what became of `thread` in these files says that there is nothing left to do for it.
    fn decides(self, thread: &Thread) -> bool {
        match self {
            Self::Head(head) => thread.of_head == head,
            Self::BothHeads => true,
        }
    }

    /// Whether these are the files that were pushed, and `thread` is on commits that may not be.
    fn is_behind(self, thread: &Thread) -> bool {
        self == Self::Head(ChangeHead::Pushed) && thread.of_head == ChangeHead::Local
    }
}

/// A comment for a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewComment {
    pub anchor: Anchor,
    pub written_on: CommitRange,
    pub of_head: ChangeHead,
    pub written_in: FileSides<FileHash>,
    /// Where the anchor is now, which was made of the files as they are.
    pub sits: Sits,
    pub says: Says,
}

/// A thread that an operation was about, and the one of its place as it was before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub thread: Thread,
    pub before: Option<Thread>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommentError {
    #[error("a suggestion is on whole lines of the file as the change has it")]
    NoSuggestionThere,
    #[error("there is no comment {} on this change", comment.0)]
    NoSuchComment { comment: CommentId },
    /// An old message still names it.
    #[error("comment {} is not there any more, so nothing is left to do for it", comment.0)]
    CommentGone { comment: CommentId },
    #[error("there is no thread {} on this change", thread.0)]
    NoSuchThread { thread: ThreadId },
    #[error("comment {} is on its way to an agent, so it does not change now", comment.0)]
    OnItsWay { comment: CommentId },
    #[error("comment {} was sent, so it does not change any more", comment.0)]
    WasSent { comment: CommentId },
    #[error("comment {} is of a review that is finished, so it does not change any more", comment.0)]
    IsFinished { comment: CommentId },
    #[error("comment {} was not sent, so nobody resolves it or replies to it", comment.0)]
    NotSent { comment: CommentId },
    #[error("comment {} was sent to somebody else", comment.0)]
    SentToAnother { comment: CommentId },
    #[error("comment {} is not resolved", comment.0)]
    NotResolved { comment: CommentId },
    #[error("comment {} is resolved, so it takes no reply. Ask for it again instead", comment.0)]
    IsResolved { comment: CommentId },
    #[error("comment {} is a reply, which changes by replying again", comment.0)]
    IsAReply { comment: CommentId },
    /// My words there would be lost, or come after I was done with it.
    #[error("your reply {} there was not sent yet. Send it or take it off first", comment.0)]
    ReplyWaits { comment: CommentId },
    /// The same, and I cannot take it off now.
    #[error("your reply {} there is on its way to an agent. Wait until it was sent", comment.0)]
    ReplyOnItsWay { comment: CommentId },
    #[error("a thread has at most {most} replies, and that of comment {} has them", comment.0)]
    TooManyReplies { comment: CommentId, most: usize },
    /// The whole log is saved and sent with each reply.
    #[error(
        "the answers on one change have at most {most} characters together. Say the rest in the mail"
    )]
    AnswersFull { most: usize },
    #[error("comment {} did not go from this change, so it cannot come back", comment.0)]
    NeverWent { comment: CommentId },
    /// Whoever asks named what it saw, and something else was written there since.
    #[error("comment {} says something else by now, so it stays as it is", comment.0)]
    SaysAnother { comment: CommentId },
    #[error(
        "the file of comment {} could not be read, so it is not known where it is now",
        comment.0
    )]
    NotPlaced { comment: CommentId },
}

/// What somebody saw of my draft on the place where a thread comes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnThePlace {
    Nothing,
    Comment { comment: CommentId, says: Says },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TakeError {
    #[error("there is nothing to send")]
    NothingToSend,
    /// It asks for nothing, and goes along with the others.
    #[error("only Keep was set, which asks for nothing by itself")]
    OnlyKeep,
    /// The first comment that asks for something is, by itself.
    #[error("one message has at most {most} bytes, and this one would have {given}")]
    TooLong { most: usize, given: usize },
    #[error(
        "nothing was sent: the file of comment {} could not be read, so it is not known where it is now",
        comment.0
    )]
    NotPlaced { comment: CommentId },
    /// The mail takes each request once.
    #[error("the request `{request}` was used already")]
    RequestUsed { request: RequestId },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndError {
    #[error("nothing of this change is on its way with the request `{request}`")]
    NoSuchRequest { request: RequestId },
    /// Somebody else ended it, and it cannot count as this one says.
    #[error("somebody said already that the request `{request}` ended in another way")]
    EndedOtherwise { request: RequestId },
}

/// What comments are sent about, and to whom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToSend {
    pub request: RequestId,
    pub to: Address,
    /// What the change is called: `komrade#104`, or its branch.
    pub title: String,
    pub head: CommitId,
    pub diff: DiffAtHead,
    /// Which head of the change `head` is.
    pub placed_at: PlacedAt,
    /// How many bytes one message has at most.
    pub most: usize,
}

/// Whether comments can be placed in the diff of the head that they are sent about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffAtHead {
    /// One that has no place is of a file that could not be read, which may be read later.
    Read,
    /// It is not read however long I wait, so nothing has a place, and that holds up nothing.
    TooLarge,
}

/// Where a thread that is sent is in the change now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PlaceNow<'a> {
    Known(Cow<'a, Sits>),
    /// The diff is [too large](DiffAtHead::TooLarge) to say it: its code may stand there still.
    NotKnown,
}

/// Whether what is to be sent of `thread` is a Keep, which asks for nothing by itself.
fn only_keeps(thread: &Thread) -> bool {
    thread.waiting_reply().is_none() && thread.comment.says.kind() == Some(StampKind::Keep)
}

impl ReviewLog {
    pub fn new(change: ChangeId) -> Self {
        Self {
            change,
            last_thread: 0,
            last_comment: 0,
            last_review: 0,
            threads: BTreeMap::new(),
            reviews: BTreeMap::new(),
            sending: None,
            ended: None,
        }
    }

    /// As many characters as the answers of sessions have at most in one log. What I write does not count: it is never
    /// refused because agents wrote so much.
    pub const MOST_ANSWERED: usize = 200_000;

    /// Nothing but the numbers that were handed out, for a change that is gone for good. When its branch comes back, no
    /// comment on it has the number of one that an agent may still read of in an old message.
    #[must_use]
    pub fn emptied(self) -> Self {
        Self {
            last_thread: self.last_thread,
            last_comment: self.last_comment,
            last_review: self.last_review,
            ..Self::new(self.change)
        }
    }

    /// The log that `parts` are of.
    ///
    /// # Errors
    ///
    /// A [`ReviewLogError`] when they are of none.
    pub fn from_parts(parts: ReviewLogParts) -> Result<Self, ReviewLogError> {
        let ReviewLogParts {
            change,
            last_thread,
            last_comment,
            last_review,
            threads: all,
            reviews: finished,
            sending,
            ended,
        } = parts;
        let mut threads = BTreeMap::new();
        for it in all {
            let thread = it.id;
            if threads.insert(thread, it).is_some() {
                return Err(ReviewLogError::Number { thread });
            }
        }
        let mut reviews = BTreeMap::new();
        for it in finished {
            let review = it.id;
            if reviews.insert(review, it).is_some() {
                return Err(ReviewLogError::Review { review });
            }
        }
        let log = Self {
            change,
            last_thread,
            last_comment,
            last_review,
            threads,
            reviews,
            sending,
            ended,
        };
        log.check()?;
        Ok(log)
    }

    /// Whether it is a log that [its parts](Self::from_parts) make again. One that is not is never kept, because nobody
    /// could read it after a restart.
    pub(crate) fn check(&self) -> Result<(), ReviewLogError> {
        let mut comments = BTreeSet::new();
        for it in self.threads.values() {
            let (thread, comment) = (it.id, it.comment.id);
            let mut last = CommentId(0);
            let were_handed_out = it.numbers().all(|number| {
                let is_later = number > last;
                last = number;
                is_later && number.0 <= self.last_comment && comments.insert(number)
            });
            let was_handed_out = (1..=self.last_thread).contains(&thread.0)
                && it.again.is_none_or(|again| again < comment)
                && were_handed_out;
            let waiting = it.replies.iter().filter(|it| it.waits()).count();
            if waiting > 1 || (it.comment.sent.is_none() && !it.replies.is_empty()) {
                return Err(ReviewLogError::Replies { thread });
            }
            if it.resolved.is_some() && it.comment.sent.is_none() {
                return Err(ReviewLogError::ResolvedUnsent { thread });
            }
            if !it.comment.says.fits(it.anchor.place()) {
                return Err(ReviewLogError::Suggestion { thread });
            }
            if !was_handed_out {
                return Err(ReviewLogError::Number { thread });
            }
        }
        let on_its_way = self.sending.iter().flat_map(|it| &it.comments);
        for comment in on_its_way.copied() {
            let thread = self.thread_of(comment);
            if thread.is_none_or(|it| !it.waits(comment)) {
                return Err(ReviewLogError::NotOnItsWay { comment });
            }
        }
        self.check_reviews()
    }

    pub fn parts(&self) -> ReviewLogParts {
        ReviewLogParts {
            change: self.change.clone(),
            last_thread: self.last_thread,
            last_comment: self.last_comment,
            last_review: self.last_review,
            threads: self.threads.values().cloned().collect(),
            reviews: self.reviews.values().cloned().collect(),
            sending: self.sending.clone(),
            ended: self.ended.clone(),
        }
    }

    /// The change that it is about: what names the root.
    pub fn change(&self) -> &ChangeId {
        &self.change
    }

    /// Every thread, in the order they were made.
    pub fn threads(&self) -> impl Iterator<Item = &Thread> {
        self.threads.values()
    }

    /// How many threads wait for me: a session had the last word there, and nobody resolved them.
    pub fn answered_threads(&self) -> usize {
        let waits = |it: &&Thread| {
            let last = it.replies.last().map(|reply| &reply.by);
            it.resolved.is_none() && matches!(last, Some(ReplyBy::Session(_)))
        };
        self.threads().filter(waits).count()
    }

    /// The thread that `comment` is in, as its comment or as a reply.
    pub fn thread_of(&self, comment: CommentId) -> Option<&Thread> {
        let mut threads = self.threads.values();
        threads.find(|it| it.numbers().any(|number| number == comment))
    }

    fn named(&self, named: NamedThread) -> Result<&Thread, CommentError> {
        match named {
            NamedThread::Thread(thread) => {
                let held = self.threads.get(&thread);
                held.ok_or(CommentError::NoSuchThread { thread })
            }
            NamedThread::OfComment(comment) => {
                let was_there = (1..=self.last_comment).contains(&comment.0);
                self.thread_of(comment).ok_or(match was_there {
                    true => CommentError::CommentGone { comment },
                    false => CommentError::NoSuchComment { comment },
                })
            }
        }
    }

    pub fn sending(&self) -> Option<&Sending> {
        self.sending.as_ref()
    }

    pub fn stands(&self, thread: &Thread) -> Stands {
        if thread.resolved.is_some() {
            Stands::Resolved
        } else if thread.comment.sent.is_some() {
            Stands::Sent
        } else if self.is_on_its_way(thread.comment.id) {
            Stands::OnItsWay
        } else {
            Stands::NotSent
        }
    }

    /// How [the reply](Thread::waiting_reply) of mine in `thread` stands that was not sent yet, if there is one.
    pub fn reply_waits(&self, thread: &Thread) -> Option<ReplyWaits> {
        let reply = thread.waiting_reply()?;
        Some(match self.is_on_its_way(reply.id) {
            true => ReplyWaits::OnItsWay,
            false => ReplyWaits::NotSent,
        })
    }

    /// Why nothing ends the thread of `reply`, which was not sent yet.
    fn holds_back(&self, reply: CommentId) -> CommentError {
        match self.is_on_its_way(reply) {
            true => CommentError::ReplyOnItsWay { comment: reply },
            false => CommentError::ReplyWaits { comment: reply },
        }
    }

    fn is_on_its_way(&self, comment: CommentId) -> bool {
        let sending = self.sending.as_ref();
        sending.is_some_and(|it| it.comments.contains(&comment))
    }

    /// Adds a comment. One of mine on the same place that was not sent says that then too, or goes when the text there
    /// is another one than it was written on. It stays as it is when it is not what somebody `saw` there.
    /// When they saw one and the place is empty by now, this is a new one.
    pub fn add(
        &mut self,
        new: NewComment,
        saw: &OnThePlace,
        places: &mut Places,
        now: Timestamp,
    ) -> Result<Changed, CommentError> {
        let NewComment {
            anchor,
            written_on,
            of_head,
            written_in,
            sits,
            says,
        } = new;
        let before = self.not_sent_at(&sits, places, None).cloned();
        let says = match &before {
            Some(before) => says.or_else(&before.comment.says),
            None => says,
        };
        // A client that heard no answer asks again.
        if let Some(before) = &before
            && !before.comment.says.is_same_as(&says)
        {
            before.is_what_was_seen(saw)?;
        }
        if let Some(before) = &before
            && is_same_text(&before.anchor, &anchor)
        {
            let thread = Thread {
                comment: Comment {
                    says: on_these_lines(says, &sits),
                    ..before.comment.clone()
                },
                // Its text is at both, and it says now what I wrote at this one.
                of_head,
                ..before.clone()
            };
            self.says_now(before, &thread);
            self.threads.insert(thread.id, thread.clone());
            return Ok(Changed {
                thread,
                before: Some(before.clone()),
            });
        }
        if let Some(before) = &before {
            self.take_out(before.id, places);
        }
        let says = on_these_lines(says, &sits);
        let thread = self.write((anchor, written_on, of_head, written_in), says, None, now);
        places.insert(thread.id, sits);
        Ok(Changed { thread, before })
    }

    /// Has a comment that was not sent say something else, and returns its thread with what it was before.
    ///
    /// It stays when it says something else by now than somebody `saw`.
    pub fn change_comment(
        &mut self,
        comment: CommentId,
        says: Says,
        saw: &Says,
        places: &Places,
    ) -> Result<Changed, CommentError> {
        let before = self.not_sent(comment)?.clone();
        if before.comment.id != comment {
            return Err(CommentError::IsAReply { comment });
        }
        if !says.fits(before.anchor.place()) {
            return Err(CommentError::NoSuggestionThere);
        }
        let says = match (places.get(&before.id), says.kind()) {
            (Some(sits), _) => on_these_lines(says, sits),
            (None, Some(StampKind::Delete | StampKind::PutBack)) => {
                return Err(CommentError::NotPlaced { comment });
            }
            (None, _) => says,
        };
        // A client that heard no answer asks again.
        if !before.comment.says.is_same_as(&says) {
            before.still_says(comment, saw)?;
        }
        let mut thread = before.clone();
        thread.comment.says = says;
        self.says_now(&before, &thread);
        self.threads.insert(thread.id, thread.clone());
        Ok(Changed {
            thread,
            before: Some(before),
        })
    }

    /// Takes off a comment or a reply of mine that was not sent. Returns its thread as it was with it.
    ///
    /// It stays when it says something else by now than somebody `saw`.
    pub fn delete(
        &mut self,
        comment: CommentId,
        saw: &Says,
        places: &mut Places,
    ) -> Result<Thread, CommentError> {
        let thread = self.not_sent(comment)?.clone();
        thread.still_says(comment, saw)?;
        if thread.comment.id == comment {
            self.take_out(thread.id, places);
        } else if let Some(held) = self.threads.get_mut(&thread.id) {
            held.replies.retain(|it| it.id != comment);
        }
        Ok(thread)
    }

    /// Puts back a thread that went, under its own numbers. The one on its place that was not sent goes. A client that heard
    /// no answer asks again, so one that is back already stays.
    ///
    /// It replaces nothing but what somebody `saw` on the place.
    pub fn restore(
        &mut self,
        thread: Thread,
        sits: Sits,
        saw: &OnThePlace,
        places: &mut Places,
    ) -> Result<Changed, CommentError> {
        let comment = thread.comment.id;
        if self.threads.get(&thread.id) == Some(&thread) && self.not_sent(comment).is_ok() {
            return Ok(Changed {
                before: Some(thread.clone()),
                thread,
            });
        }
        let went = (1..=self.last_thread).contains(&thread.id.0)
            && (1..=self.last_comment).contains(&comment.0)
            && !self.threads.contains_key(&thread.id)
            && self.thread_of(comment).is_none()
            // A comment asks again for an earlier one.
            && thread.again.is_none_or(|again| (1..comment.0).contains(&again.0))
            // What was sent or resolved never went.
            && thread.comment.sent.is_none()
            && thread.replies.is_empty()
            && thread.comment.says.fits(thread.anchor.place())
            && thread.resolved.is_none();
        if !went {
            return Err(CommentError::NeverWent { comment });
        }
        let before = self.not_sent_at(&sits, places, None).cloned();
        if let Some(before) = &before {
            before.is_what_was_seen(saw)?;
            self.take_out(before.id, places);
        }
        places.insert(thread.id, sits);
        self.threads.insert(thread.id, thread.clone());
        Ok(Changed { thread, before })
    }

    /// Says `words` under the comment of a thread that was sent. What I said there and did not send yet says that then
    /// instead.
    ///
    /// It resolves nothing. A session replies where it may [resolve](Self::resolve), and what it says twice in a row
    /// is there once: it may not have heard that the first was kept.
    pub fn reply(
        &mut self,
        thread: NamedThread,
        by: &Caller,
        words: Words,
        now: Timestamp,
    ) -> Result<Changed, CommentError> {
        let before = self.sent_to(thread, by)?.clone();
        let comment = before.comment.id;
        let is_full = before.replies.len() >= Thread::MOST_REPLIES;
        let too_many = CommentError::TooManyReplies {
            comment,
            most: Thread::MOST_REPLIES,
        };
        let by = match by {
            Caller::Me => {
                if let Some(waits) = before.waiting_reply() {
                    let reply = waits.id;
                    self.not_sent(reply)?;
                    return Ok(self.reply_says(before.clone(), reply, words));
                }
                if before.resolved.is_some() {
                    return Err(CommentError::IsResolved { comment });
                }
                ReplyBy::Me { sent: None }
            }
            Caller::Session { id, .. } => ReplyBy::Session(id.clone()),
        };
        // A session knows nothing of what I did not send.
        let last = before.replies.iter().rfind(|it| !it.waits());
        let is_said = last.is_some_and(|it| it.by == by && it.words == words);
        if !is_said && is_full {
            return Err(too_many);
        }
        if let ReplyBy::Session(_) = by {
            let more = words.as_str().chars().count();
            if !is_said && self.answered() + more > Self::MOST_ANSWERED {
                return Err(CommentError::AnswersFull {
                    most: Self::MOST_ANSWERED,
                });
            }
            self.arrived(before.id, thread);
        }
        if !is_said {
            self.last_comment += 1;
            let reply = Reply {
                id: CommentId(self.last_comment),
                by,
                words,
                written_at: now,
            };
            if let Some(held) = self.threads.get_mut(&before.id) {
                held.replies.push(reply);
            }
        }
        let held = self.threads.get(&before.id).cloned();
        Ok(Changed {
            thread: held.unwrap_or_else(|| before.clone()),
            before: Some(before),
        })
    }

    /// How many characters the answers of all sessions have.
    fn answered(&self) -> usize {
        let replies = self.threads.values().flat_map(|it| &it.replies);
        let answers = replies.filter(|it| matches!(it.by, ReplyBy::Session(_)));
        answers.map(|it| it.words.as_str().chars().count()).sum()
    }

    /// Has `reply` of `before`, which was not sent, say `words`.
    fn reply_says(&mut self, before: Thread, reply: CommentId, words: Words) -> Changed {
        let mut thread = before.clone();
        for it in thread.replies.iter_mut().filter(|it| it.id == reply) {
            it.words = words.clone();
        }
        if let Some(ended) = &mut self.ended
            && thread != before
        {
            ended.comments.remove(&reply);
        }
        self.threads.insert(thread.id, thread.clone());
        self.goes_last(thread.id);
        let held = self.threads.get(&thread.id).cloned();
        Changed {
            thread: held.unwrap_or(thread),
            before: Some(before),
        }
    }

    /// Has the reply of mine in `thread` that was not sent stand after the answers that came since I wrote it, under a
    /// new number: they are no answers to it. What an agent says to it is new then, also in the same words.
    fn goes_last(&mut self, thread: ThreadId) {
        let Some(held) = self.threads.get_mut(&thread) else {
            return;
        };
        let Some(at) = held.replies.iter().position(Reply::waits) else {
            return;
        };
        if at + 1 == held.replies.len() {
            return;
        }
        self.last_comment += 1;
        let mut reply = held.replies.remove(at);
        let was = std::mem::replace(&mut reply.id, CommentId(self.last_comment));
        let now = reply.id;
        held.replies.push(reply);
        self.is_numbered_anew(was, now);
        // Another window may still say that the request which was refused did go out.
        if let Some(ended) = &mut self.ended
            && ended.comments.remove(&was)
        {
            ended.comments.insert(now);
        }
    }

    /// Resolves a thread that was sent. One that is resolved stays as it is.
    ///
    /// A session resolves what was sent to it, or to its workspace. When a reply of mine waits there, my words go out
    /// all the same, and the thread is open again then.
    pub fn resolve(
        &mut self,
        thread: NamedThread,
        by: &Caller,
        now: Timestamp,
    ) -> Result<Thread, CommentError> {
        let held = self.sent_to(thread, by)?;
        let id = held.id;
        let by = match by {
            Caller::Me => {
                if let (Some(reply), None) = (held.waiting_reply(), &held.resolved) {
                    return Err(self.holds_back(reply.id));
                }
                ResolvedBy::Me
            }
            Caller::Session { id: session, .. } => {
                let session = session.clone();
                self.arrived(id, thread);
                ResolvedBy::Session(session)
            }
        };
        // One that is resolved stays as it is.
        self.mark_resolved(id, by, now);
        self.resolve_keeps(now);
        let resolved = self.threads.get(&id).cloned();
        resolved.ok_or(CommentError::NoSuchThread { thread: id })
    }

    /// The thread that is `named`, when `by` may resolve it and reply in it: it was sent, and to them.
    fn sent_to(&self, named: NamedThread, by: &Caller) -> Result<&Thread, CommentError> {
        let thread = self.named(named)?;
        let comment = thread.comment.id;
        let is_on_its_way = thread.comment.sent.is_none() && self.is_on_its_way(comment);
        if thread.comment.sent.is_none() && !is_on_its_way {
            return Err(CommentError::NotSent { comment });
        }
        match by {
            Caller::Me if is_on_its_way => Err(CommentError::OnItsWay { comment }),
            Caller::Me => Ok(thread),
            Caller::Session { address, .. } => {
                let sending = self.sending.iter();
                let sending =
                    sending.filter(|it| thread.numbers().any(|n| it.comments.contains(&n)));
                let mut to = thread
                    .sent()
                    .map(|it| &it.to)
                    .chain(sending.map(|it| &it.to));
                let is_theirs = |address| to.any(|to| reaches(to, address));
                match address.as_ref().is_some_and(is_theirs) {
                    true => Ok(thread),
                    false => Err(CommentError::SentToAnother { comment }),
                }
            }
        }
    }

    /// A session did something with `thread`, which it calls `named`. It knows that number from the message, so what
    /// went under it arrived, also while it is on its way.
    fn arrived(&mut self, thread: ThreadId, named: NamedThread) {
        let Some(held) = self.threads.get(&thread) else {
            return;
        };
        let comment = match named {
            _ if held.comment.sent.is_none() => held.comment.id,
            NamedThread::OfComment(comment) => comment,
            // It may have read no more than what was sent before.
            NamedThread::Thread(_) => return,
        };
        let sending = self.sending.as_mut();
        if let Some(sending) = sending.filter(|it| it.comments.contains(&comment)) {
            sending.comments.remove(&comment);
            let sent = Sent {
                request: sending.request.clone(),
                to: sending.to.clone(),
                message: None,
            };
            self.mark_sent(comment, sent);
        }
    }

    /// Asks again for what a resolved comment asked for: a new one on the same place, which was not sent.
    /// It replaces nothing but what somebody `saw` there.
    pub fn ask_again(
        &mut self,
        thread: ThreadId,
        saw: &OnThePlace,
        places: &mut Places,
        now: Timestamp,
    ) -> Result<Changed, CommentError> {
        let old = self.threads.get(&thread);
        let old = old.ok_or(CommentError::NoSuchThread { thread })?.clone();
        let comment = old.comment.id;
        if old.resolved.is_none() {
            return Err(CommentError::NotResolved { comment });
        }
        if let Some(reply) = old.waiting_reply() {
            return Err(self.holds_back(reply.id));
        }
        let mut threads = self.threads.values();
        let asked = threads.find(|it| it.again == Some(comment) && it.resolved.is_none());
        if let Some(asked) = asked {
            return Ok(Changed {
                thread: asked.clone(),
                before: Some(asked.clone()),
            });
        }
        let sits = places.get(&old.id).cloned();
        let sits = sits.ok_or(CommentError::NotPlaced { comment })?;
        let before = self.not_sent_at(&sits, places, None).cloned();
        if let Some(before) = &before {
            before.is_what_was_seen(saw)?;
            self.take_out(before.id, places);
        }
        let thread = self.write(
            (old.anchor, old.written_on, old.of_head, old.written_in),
            old.comment.says,
            Some(comment),
            now,
        );
        places.insert(thread.id, sits);
        Ok(Changed { thread, before })
    }

    /// How many comments wait to be sent and are not on their way. A Keep asks for nothing, so none waits for it.
    pub fn left_to_send(&self) -> usize {
        let sending = self.sending.as_ref();
        let taken = |comment| sending.is_some_and(|it| it.comments.contains(&comment));
        let waits = self.not_sent_yet();
        waits
            .filter(|(thread, it)| !taken(*it) && !only_keeps(thread))
            .count()
    }

    /// Each thread with something to send, and the number of that. A reply goes out from a thread that is resolved too.
    fn not_sent_yet(&self) -> impl Iterator<Item = (&Thread, CommentId)> {
        self.threads
            .values()
            .filter_map(|it| match it.waiting_reply() {
                Some(reply) => Some((it, reply.id)),
                None => (self.stands(it) == Stands::NotSent).then_some((it, it.comment.id)),
            })
    }

    /// Puts the comments that were not sent on their way, in their order: as many as one message has room for. Nobody can
    /// take off what a finished review says, so what is too much for one message may not hold up all of it. While some are
    /// on their way, it is those again.
    pub fn take_to_send(&mut self, send: ToSend, places: &Places) -> Result<Sending, TakeError> {
        if let Some(sending) = &self.sending {
            return Ok(sending.clone());
        }
        let request = send.request.clone();
        if self.ended.as_ref().is_some_and(|it| it.request == request) {
            return Err(TakeError::RequestUsed { request });
        }
        // Nothing moves when it is not taken.
        let mut next = self.clone();
        for thread in self.threads.keys() {
            next.goes_last(*thread);
        }
        let threads: Vec<(&Thread, CommentId)> = next.not_sent_yet().collect();
        if threads.is_empty() {
            return Err(TakeError::NothingToSend);
        }
        if threads.iter().all(|(it, _)| only_keeps(it)) {
            return Err(TakeError::OnlyKeep);
        }
        let placed = threads.iter().map(|(it, comment)| {
            let comment = *comment;
            let place = match (send.diff, places.get(&it.id)) {
                (DiffAtHead::TooLarge, _) => PlaceNow::NotKnown,
                (DiffAtHead::Read, Some(sits)) => PlaceNow::Known(Cow::Borrowed(sits)),
                // I cannot take it off any more, so it would hold up the change for good.
                (DiffAtHead::Read, None) if self.review_of(comment).is_some() => {
                    PlaceNow::Known(Cow::Owned(Sits {
                        path: it.anchor.parts().path.clone(),
                        placed: Placed::Outdated,
                        line: None,
                        old_lines: OldLines::Stay,
                    }))
                }
                (DiffAtHead::Read, None) => return Err(TakeError::NotPlaced { comment }),
            };
            Ok((*it, place))
        });
        let placed = placed.collect::<Result<Vec<_>, _>>()?;
        // A Keep goes along when there is room, and takes none from what asks for something.
        let mut first: Vec<usize> = (0..placed.len()).collect();
        first.sort_by_key(|at| only_keeps(threads[*at].0));
        let chosen = |count: usize| {
            let mut chosen = first[..count].to_vec();
            chosen.sort_unstable();
            chosen
        };
        let text_of = |count: usize| {
            let chosen = chosen(count).into_iter().map(|at| &placed[at]);
            let chosen: Vec<_> = chosen.map(|(it, place)| (*it, place)).collect();
            for_agent::text(&self.change, &send, &chosen)
        };
        let mut text = text_of(placed.len());
        let mut count = placed.len();
        if text.len() > send.most {
            text = text_of(1);
            if text.len() > send.most {
                return Err(TakeError::TooLong {
                    most: send.most,
                    given: text.len(),
                });
            }
            // So many fit, and `too_many` do not.
            let mut too_many = count;
            count = 1;
            while count + 1 < too_many {
                let more = count.midpoint(too_many);
                let longer = text_of(more);
                if longer.len() > send.most {
                    too_many = more;
                } else {
                    (count, text) = (more, longer);
                }
            }
        }
        let sending = Sending {
            request: send.request,
            to: send.to,
            text,
            comments: chosen(count).into_iter().map(|at| threads[at].1).collect(),
        };
        next.sending = Some(sending.clone());
        *self = next;
        Ok(sending)
    }

    /// The sending of `request` ended. Returns its threads as they stand now, and the same when it is asked again.
    ///
    /// Two windows can send the same, and one may learn that it was refused before the other one sends it. What was sent
    /// once was sent, whoever says so first, and does not go again.
    pub fn end_sending(
        &mut self,
        request: &RequestId,
        how: SendingEnded,
        places: &mut Places,
        placed_at: PlacedAt,
        now: Timestamp,
    ) -> Result<Vec<Thread>, EndError> {
        if let Some(sending) = self.sending.take_if(|it| it.request == *request) {
            for comment in &sending.comments {
                match &how {
                    SendingEnded::Sent { message } => {
                        let sent = Sent {
                            request: request.clone(),
                            to: sending.to.clone(),
                            message: message.clone(),
                        };
                        self.mark_sent(*comment, sent);
                    }
                    SendingEnded::Refused => self.give_way(*comment, places),
                }
            }
            self.ended = Some(Ended {
                request: sending.request,
                to: sending.to,
                comments: sending.comments,
            });
            self.settle(places, placed_at, now);
        } else {
            self.ended_again(request, how, places, placed_at, now)?;
        }
        let ended = self.ended.as_ref().filter(|it| it.request == *request);
        let ended = ended.ok_or_else(|| EndError::NoSuchRequest {
            request: request.clone(),
        })?;
        let threads = self.threads.values();
        Ok(threads
            .filter(|it| it.numbers().any(|number| ended.comments.contains(&number)))
            .cloned()
            .collect())
    }

    /// Somebody says how `request` ended, which is not on its way any more.
    fn ended_again(
        &mut self,
        request: &RequestId,
        how: SendingEnded,
        places: &mut Places,
        placed_at: PlacedAt,
        now: Timestamp,
    ) -> Result<(), EndError> {
        let ended = self.ended.as_ref().filter(|it| it.request == *request);
        let ended = ended.ok_or_else(|| EndError::NoSuchRequest {
            request: request.clone(),
        })?;
        let was_sent = self
            .threads
            .values()
            .flat_map(Thread::sent)
            .any(|sent| sent.request == *request);
        let not_sent = ended.comments.iter().copied();
        let not_sent = not_sent.filter(|it| self.waits(*it));
        let not_sent: Vec<CommentId> = not_sent.collect();
        let to = ended.to.clone();
        let otherwise = || EndError::EndedOtherwise {
            request: request.clone(),
        };
        match how {
            SendingEnded::Refused if was_sent => Err(otherwise()),
            SendingEnded::Refused => Ok(()),
            SendingEnded::Sent { .. } if !was_sent && not_sent.is_empty() => Err(otherwise()),
            SendingEnded::Sent { message } => {
                for comment in not_sent {
                    let sent = Sent {
                        request: request.clone(),
                        to: to.clone(),
                        message: message.clone(),
                    };
                    self.mark_sent(comment, sent);
                }
                self.settle(places, placed_at, now);
                Ok(())
            }
        }
    }

    /// The files moved on, and `places` says where the threads are now: resolves those with nothing left to do. One that
    /// was not sent goes, and is not sent. One with a reply in it is a conversation, which nothing ends by itself.
    ///
    /// A thread is resolved in the files of the head that it was written at alone. A line that only a local commit has
    /// is not in what was pushed, and nobody did anything about it.
    pub fn settle(&mut self, places: &mut Places, placed_at: PlacedAt, now: Timestamp) {
        let is_done = |thread: &Thread| {
            let sits = places.get(&thread.id);
            sits.is_some_and(|sits| match thread.comment.says.kind() {
                Some(StampKind::Delete) => sits.placed == Placed::Gone,
                Some(StampKind::PutBack) => {
                    matches!(sits.placed, Placed::At(_)) && sits.old_lines == OldLines::Stay
                }
                // A new name can be a bad one too.
                Some(
                    StampKind::Move
                    | StampKind::Bad
                    | StampKind::Overdone
                    | StampKind::Rename
                    | StampKind::Test
                    | StampKind::Why
                    | StampKind::ProveIt
                    | StampKind::Keep,
                )
                | None => false,
            })
        };
        let done = self.threads.values();
        let done = done.filter(|it| placed_at.decides(it) && it.replies.is_empty() && is_done(it));
        let done: Vec<(ThreadId, Stands)> = done.map(|it| (it.id, self.stands(it))).collect();
        for (thread, stands) in done {
            match stands {
                Stands::NotSent if self.is_of_a_review(thread) => {}
                Stands::NotSent => self.take_out(thread, places),
                Stands::Sent => self.mark_resolved(thread, ResolvedBy::Itself, now),
                // It settles once it is known whether it was sent.
                Stands::OnItsWay | Stands::Resolved => {}
            }
        }
        self.resolve_keeps(now);
    }

    /// Resolves each Keep once all that it was sent with is resolved.
    fn resolve_keeps(&mut self, now: Timestamp) {
        let open = |keep: bool| {
            let open = self.threads.values().filter(|it| it.resolved.is_none());
            let of_kind =
                open.filter(move |it| (it.comment.says.kind() == Some(StampKind::Keep)) == keep);
            of_kind.filter_map(|it| Some((it.id, it.comment.sent.as_ref()?.request.clone())))
        };
        let waited_for: BTreeSet<RequestId> = open(false)
            .map(|(_, request)| request)
            // The rest of its message is not marked as sent yet.
            .chain(self.sending.iter().map(|it| it.request.clone()))
            .collect();
        let is_alone = |keep: &ThreadId| {
            let keep = self.threads.get(keep);
            keep.is_some_and(|it| it.replies.is_empty())
        };
        let done = open(true);
        let done = done.filter(|(keep, request)| is_alone(keep) && !waited_for.contains(request));
        for (keep, _) in done.collect::<Vec<_>>() {
            self.mark_resolved(keep, ResolvedBy::Itself, now);
        }
    }

    /// The mail refused `comment`. When its place got another one meanwhile, the two become one, unless something
    /// would be lost by that, or a suggestion does not fit there: then both stay.
    fn give_way(&mut self, comment: CommentId, places: &mut Places) {
        let refused = self.thread_of(comment);
        // A reply has no place that another one could take.
        let refused = refused.filter(|it| it.comment.id == comment && !self.is_of_a_review(it.id));
        let Some(refused) = refused else {
            return;
        };
        let Some(sits) = places.get(&refused.id) else {
            return;
        };
        let Some(other) = self.not_sent_at(sits, places, Some(refused.id)) else {
            return;
        };
        let Some(says) = both(&refused.comment.says, &other.comment.says) else {
            return;
        };
        let says = on_these_lines(says, sits);
        // The other one was written on lines of both sides, and only its new ones are left.
        if !says.fits(other.anchor.place()) {
            return;
        }
        let (refused, other) = (refused.id, other.id);
        if let Some(other) = self.threads.get_mut(&other) {
            other.comment.says = says;
        }
        self.take_out(refused, places);
    }

    fn write(
        &mut self,
        (anchor, written_on, of_head, written_in): (
            Anchor,
            CommitRange,
            ChangeHead,
            FileSides<FileHash>,
        ),
        says: Says,
        again: Option<CommentId>,
        now: Timestamp,
    ) -> Thread {
        self.last_thread += 1;
        self.last_comment += 1;
        let thread = Thread {
            id: ThreadId(self.last_thread),
            anchor,
            written_on,
            of_head,
            written_in,
            comment: Comment {
                id: CommentId(self.last_comment),
                says,
                written_at: now,
                sent: None,
            },
            replies: Vec::new(),
            again,
            resolved: None,
        };
        self.threads.insert(thread.id, thread.clone());
        thread
    }

    /// A comment that was not sent is about to say something else: what the last sending had of it is not what it says.
    fn says_now(&mut self, before: &Thread, now: &Thread) {
        if let Some(ended) = &mut self.ended
            && before.comment.says != now.comment.says
        {
            ended.comments.remove(&before.comment.id);
        }
    }

    fn take_out(&mut self, thread: ThreadId, places: &mut Places) {
        self.threads.remove(&thread);
        places.remove(&thread);
    }

    /// A thread that was resolved while a reply of mine waited in it is open again once that is sent: whoever resolved it
    /// had not read it.
    fn mark_sent(&mut self, comment: CommentId, sent: Sent) {
        for thread in self.threads.values_mut() {
            if thread.comment.id == comment {
                thread.comment.sent = Some(sent);
                return;
            }
            if let Some(reply) = thread.replies.iter_mut().find(|it| it.id == comment) {
                reply.by = ReplyBy::Me { sent: Some(sent) };
                thread.resolved = None;
                return;
            }
        }
    }

    fn mark_resolved(&mut self, thread: ThreadId, by: ResolvedBy, at: Timestamp) {
        if let Some(thread) = self.threads.get_mut(&thread) {
            thread.resolved.get_or_insert(Resolved { by, at });
        }
    }

    /// The thread of `comment`, which I may change: it was not sent, and is of the draft.
    fn not_sent(&self, comment: CommentId) -> Result<&Thread, CommentError> {
        let thread = self.thread_of(comment);
        let thread = thread.ok_or(CommentError::NoSuchComment { comment })?;
        match (thread.waits(comment), self.is_on_its_way(comment)) {
            (false, _) => Err(CommentError::WasSent { comment }),
            (true, true) => Err(CommentError::OnItsWay { comment }),
            (true, false) if self.review_of(comment).is_some() => {
                Err(CommentError::IsFinished { comment })
            }
            (true, false) => Ok(thread),
        }
    }

    /// Whether `comment` was not sent, and is not on its way.
    fn waits(&self, comment: CommentId) -> bool {
        let thread = self.thread_of(comment);
        thread.is_some_and(|it| it.waits(comment)) && !self.is_on_its_way(comment)
    }

    /// Whether the comment of `thread` is of a finished review.
    fn is_of_a_review(&self, thread: ThreadId) -> bool {
        let thread = self.threads.get(&thread);
        thread.is_some_and(|it| self.review_of(it.comment.id).is_some())
    }

    /// The thread of the draft that was not sent on the place of `sits`, but `except`. One that has no place now is on
    /// none.
    fn not_sent_at(
        &self,
        sits: &Sits,
        places: &Places,
        except: Option<ThreadId>,
    ) -> Option<&Thread> {
        let Placed::At(place) = sits.placed else {
            return None;
        };
        let mut threads = self.threads.values();
        threads.find(|it| {
            Some(it.id) != except
                && self.stands(it) == Stands::NotSent
                && !self.is_of_a_review(it.id)
                && places.get(&it.id).is_some_and(|there| {
                    there.placed == Placed::At(place) && there.path == sits.path
                })
        })
    }
}

/// What `one` and `other` say together, or none when they have two stamps, two texts, or a stamp and a suggestion.
fn both(one: &Says, other: &Says) -> Option<Says> {
    let stamp = either(one.stamp(), other.stamp())?.cloned();
    let words = either(one.words(), other.words())?.cloned();
    let suggestion = either(one.suggestion(), other.suggestion())?.cloned();
    Says::of(stamp, words, suggestion).ok()
}

/// The one that is there, or none when there are two that differ.
fn either<'a, T: PartialEq>(one: Option<&'a T>, other: Option<&'a T>) -> Option<Option<&'a T>> {
    match (one, other) {
        (Some(one), Some(other)) if one != other => None,
        (one, other) => Some(one.or(other)),
    }
}

/// Whether both were written on the same text: the same lines, and the same part of them.
fn is_same_text(one: &Anchor, other: &Anchor) -> bool {
    let text = |anchor: &Anchor| match &anchor.parts().on {
        Sided::Old(on) => (Some((on.text.clone(), on.columns)), None),
        Sided::New(on) => (None, Some((on.text.clone(), on.columns))),
        Sided::Both { old, new } => (
            Some((old.text.clone(), old.columns)),
            Some((new.text.clone(), new.columns)),
        ),
    };
    text(one) == text(other)
}

/// `says` on the lines of `sits`: on lines that the change took out, Delete is Put back.
fn on_these_lines(says: Says, sits: &Sits) -> Says {
    let is_out =
        matches!(sits.placed, Placed::At(Sided::Old(_))) && sits.old_lines == OldLines::TakenOut;
    let kind = match (says.kind(), is_out) {
        (Some(StampKind::Delete), true) => StampKind::PutBack,
        (Some(StampKind::PutBack), false) => StampKind::Delete,
        _ => return says,
    };
    let stamp = Stamp::from(kind);
    match says {
        Says::Both { words, .. } => Says::Both { stamp, words },
        Says::Stamp(_) | Says::Words(_) | Says::Suggests { .. } => Says::Stamp(stamp),
    }
}
